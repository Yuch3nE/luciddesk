//! In-process Windows 11-style context menu built exclusively on public Shell APIs:
//! `IContextMenu` (`BHID_SFUIObject`), `IContextMenu2`/`IContextMenu3` lazy submenu
//! population, and packaged MSIX / Sparse `IExplorerCommand` extensions.
#![allow(
    non_snake_case,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]

use crate::file_command::{
    FileCommand, LAST_SHELL_MENU_COMMAND_ID, Menu, canonical_verb, command_completed,
    file_command_completed, invoke_file_commands, menu_invocation, normalize_menu_label,
    open_location, shell_item, shell_items,
};
use luciddesk_core::ShellIdentity;
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    hash::{Hash, Hasher},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_NOINTERFACE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::{
            Gdi::{BITMAP, CreateCompatibleDC, DeleteDC, GetObjectW, HBITMAP, HGDIOBJ},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
                IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
                WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
            },
        },
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree,
            },
            Memory::{GlobalLock, GlobalUnlock},
            SystemServices::SFGAO_LINK,
        },
        UI::{
            Controls::IImageList,
            Shell::{
                BHID_SFUIObject, CMF_CANRENAME, CMF_DEFAULTONLY, CMF_NORMAL, CMF_NOVERBS,
                CMF_OPTIMIZEFORINVOKE, CMF_VERBSONLY,
                IContextMenu, IContextMenu2,
                IContextMenu3, IObjectWithSelection, IShellItemArray, SHDefExtractIconW,
                SHFILEINFOW, SHGFI_FLAGS, SHGFI_ICON, SHGFI_PIDL, SHGFI_SMALLICON,
                SHGFI_SYSICONINDEX, SHGSI_FLAGS, SHGetFileInfoW, SHGetIDListFromObject,
                SHGetImageList, SHGetStockIconInfo, SHIL_LARGE, SHSTOCKICONID, SHSTOCKICONINFO,
            },
            WindowsAndMessaging::{
                DestroyIcon, GetMenuItemCount, GetMenuItemInfoW, HICON, HMENU, MENU_ITEM_MASK,
                MENUITEMINFOW, MFS_CHECKED, MFS_DEFAULT, MFS_DISABLED, MFS_GRAYED, MFT_SEPARATOR,
                MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_SUBMENU, WM_INITMENUPOPUP,
            },
        },
    },
    core::{BOOL, GUID, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Result},
};

const MIIM_STRING_FLAG: MENU_ITEM_MASK = MENU_ITEM_MASK(0x0000_0040);
const MIIM_BITMAP_FLAG: MENU_ITEM_MASK = MENU_ITEM_MASK(0x0000_0080);

// EXPCMDSTATE flags from shobjidl_core.h
const ECS_DISABLED: u32 = 0x1;
const ECS_HIDDEN: u32 = 0x2;
const ECS_CHECKED: u32 = 0x8;

// EXPCMDFLAGS flags from shobjidl_core.h
const ECF_HASSUBCOMMANDS: u32 = 0x001;
const ECF_ISSEPARATOR: u32 = 0x020;

// SHSTOCKICONID / SHGSI flags from shellapi.h
const SIID_SHIELD: SHSTOCKICONID = SHSTOCKICONID(77);
const SHGSI_ICON_FLAG: SHGSI_FLAGS = SHGSI_FLAGS(0x0000_0100);
const SHGSI_SMALLICON_FLAG: SHGSI_FLAGS = SHGSI_FLAGS(0x0000_0001);

const MAX_SUBMENU_DEPTH: usize = 3;
const MAX_SUBMENU_ITEMS: usize = 48;

#[windows_core::interface("a08ce4d0-fa25-44ab-b57c-c7b1c323e0b9")]
unsafe trait IExplorerCommand: windows_core::IUnknown {
    fn GetTitle(&self, psi_item_array: *mut c_void, ppsz_name: *mut PWSTR) -> HRESULT;
    fn GetIcon(&self, psi_item_array: *mut c_void, ppsz_icon: *mut PWSTR) -> HRESULT;
    fn GetToolTip(&self, psi_item_array: *mut c_void, ppsz_infotip: *mut PWSTR) -> HRESULT;
    fn GetCanonicalName(&self, pguid_command_name: *mut GUID) -> HRESULT;
    fn GetState(&self, psi_item_array: *mut c_void, f_ok_to_be_slow: BOOL, p_cmd_state: *mut u32) -> HRESULT;
    fn Invoke(&self, psi_item_array: *mut c_void, pbc: *mut c_void) -> HRESULT;
    fn GetFlags(&self, p_flags: *mut u32) -> HRESULT;
    fn EnumSubCommands(&self, pp_enum: *mut *mut c_void) -> HRESULT;
}

#[windows_core::interface("a88826f8-186f-4987-aade-ea0cef8fbfe8")]
unsafe trait IEnumExplorerCommand: windows_core::IUnknown {
    fn Next(&self, celt: u32, pui_item: *mut *mut c_void, pcelt_fetched: *mut u32) -> HRESULT;
    fn Skip(&self, celt: u32) -> HRESULT;
    fn Reset(&self) -> HRESULT;
    fn Clone(&self, pp_enum: *mut *mut c_void) -> HRESULT;
}

/// Premultiplied BGRA32 icon pixels ready for Direct2D rendering.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MenuBitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Standard Windows 11 top action bar quick commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum QuickActionKind {
    Cut,
    Copy,
    Rename,
    Share,
    Delete,
}

/// One horizontal icon button in the Windows 11 quick-action bar.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct QuickAction {
    pub kind: QuickActionKind,
    pub id: u32,
    pub enabled: bool,
    pub label: String,
}

impl QuickAction {
    #[must_use]
    pub const fn shortcut(&self) -> &'static str {
        match self.kind {
            QuickActionKind::Cut => "Ctrl+X",
            QuickActionKind::Copy => "Ctrl+C",
            QuickActionKind::Rename => "F2",
            QuickActionKind::Share => "",
            QuickActionKind::Delete => "Del",
        }
    }
}

/// A row or separator in the curated Windows 11 menu list.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum ModernMenuItem {
    Separator,
    Command {
        id: u32,
        label: String,
        enabled: bool,
        is_default: bool,
        checked: bool,
        icon: Option<MenuBitmap>,
        canonical_verb: Option<String>,
        trailing: String,
        children: Vec<ModernMenuItem>,
    },
}

/// Outcome of executing a command from [`ModernContextMenu`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ModernMenuAction {
    None,
    Invoked,
    Deleted,
    Rename,
    ShowMoreOptions,
}

/// Localized labels and feature flags supplied by the UI caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModernMenuOptions<'a> {
    pub cut_label: &'a str,
    pub copy_label: &'a str,
    pub rename_label: &'a str,
    pub share_label: &'a str,
    pub delete_label: &'a str,
    pub open_location_label: &'a str,
    pub copy_as_path_label: &'a str,
    pub show_more_options_label: &'a str,
    pub allow_rename: bool,
    pub include_open_location: bool,
    pub include_copy_as_path: bool,
}

// Each IContextMenu assigns its own offsets starting at zero.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum MenuOffset {
    Selection(usize),
    FileOperation(usize),
    Permissions(usize),
}

enum CommandBinding {
    ContextMenu {
        offset: MenuOffset,
        verb: Option<String>,
    },
    ExplorerCommand(IExplorerCommand),
    OpenLocation,
    CopyAsPath,
    Rename,
    ShowMoreOptions,
}

// On affected OfficeHub builds the first interface query on *each* new
// Ask Copilot instance retains an ALPC port, even after releasing the object.
// Only reuse this specific stateless command within one short-lived apartment.
const CLSID_OFFICE_HUB_ASK: GUID = GUID::from_u128(0xdb6bacb1_fc31_4b28_9c53_7240a4f98404);

/// Apartment-local resources for consecutive flyouts. Drop before OLE shutdown.
pub struct ModernMenuSession {
    store: CommandStore,
    office_command: Option<(String, IExplorerCommand)>,
}

impl Default for ModernMenuSession {
    fn default() -> Self {
        Self {
            store: WARM_COMMANDS.lock().ok().and_then(|mut cache| cache.take()).unwrap_or_default(),
            office_command: None,
        }
    }
}

impl ModernMenuSession {
    /// Build fresh selection bindings on the session's STA.
    ///
    /// # Errors
    /// Returns a Shell error for invalid selections or failed context menus.
    pub fn build(&mut self, selected: &[ShellIdentity], options: ModernMenuOptions<'_>) -> Result<ModernContextMenu> {
        match ModernContextMenu::build_in(self, selected, options, Query::Split)? {
            Some(menu) => Ok(menu),
            None => self.build_full(selected, options),
        }
    }

    /// Only run validated default-handler queries on the pane's STA. Even a
    /// verbs-only query without DEFAULTONLY can retain Work Folders threads.
    ///
    /// # Errors
    /// Returns a Shell error if the selection cannot be resolved.
    pub fn try_build_fast(
        &mut self, selected: &[ShellIdentity], options: ModernMenuOptions<'_>,
    ) -> Result<Option<ModernContextMenu>> {
        ModernContextMenu::build_in(self, selected, options, Query::Documents)
    }

    /// Build the complete fallback once, without retrying the split queries.
    ///
    /// # Errors
    /// Returns a Shell error for invalid selections or failed context menus.
    pub fn build_full(
        &mut self, selected: &[ShellIdentity], options: ModernMenuOptions<'_>,
    ) -> Result<ModernContextMenu> {
        ModernContextMenu::build_in(self, selected, options, Query::Full)?
            .ok_or_else(|| windows::core::Error::from_hresult(E_INVALIDARG))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Query {
    Documents,
    Split,
    Full,
}

/// Live in-process Windows 11 context menu backed by `IContextMenu` and packaged `IExplorerCommand`s.
pub struct ModernContextMenu {
    selected: Vec<ShellIdentity>,
    items: IShellItemArray,
    selection_menu: ShellMenu,
    file_menu: Option<ShellMenu>,
    permissions_menu: Option<ShellMenu>,
    quick_actions: Vec<QuickAction>,
    entries: Vec<ModernMenuItem>,
    bindings: HashMap<u32, CommandBinding>,
    show_more_id: u32,
}

fn warm_metadata() -> Result<(CommandStore, PathBuf)> {
    let mut store = CommandStore::default();
    for name in [
        "Windows.ModernShare", "Windows.ModernShareFlyout", "Windows.SendToMyPhone",
        "Windows.PinToHomeFile", "Windows.CompressTo",
    ] {
        let _ = store.handler(name);
    }
    discover_packaged_groups();
    let path = std::env::current_exe().map_err(|_| windows::core::Error::from_hresult(E_INVALIDARG))?;
    Ok((store, path))
}

impl ModernContextMenu {
    /// Warm non-default verb handlers only inside the disposable menu host.
    ///
    /// # Errors
    /// Returns a Shell error if the installation directory cannot be bound or queried.
    pub fn prewarm_host() -> Result<()> {
        let (store, path) = warm_metadata()?;
        store.offer();
        // Prime the two halves of the split query without inspecting pane
        // contents. A second full verb probe loads unrelated EXE handlers.
        let probe = |path: PathBuf, flags| {
            let items = shell_items(&[ShellIdentity::FileSystem { path, volume_id: None, file_id: None }])?;
            ShellMenu::query(&items, flags).map(drop)
        };
        if let Some(dir) = path.parent().filter(|p| p.parent().is_some()) {
            probe(dir.to_owned(), CMF_VERBSONLY)?;
            probe(path, CMF_NOVERBS)
        } else {
            probe(path, CMF_VERBSONLY)
        }
    }

    /// Prime immutable menu metadata and default handlers on an idle STA.
    /// Never pass a live selection or COM object to the interactive thread.
    ///
    /// # Errors
    /// Returns a Shell error if the executable cannot be bound or queried.
    pub fn prewarm() -> Result<()> {
        let (mut store, path) = warm_metadata()?;
        let items = shell_items(&[ShellIdentity::FileSystem { path, volume_id: None, file_id: None }])?;
        // On a cold process Windows initializes its share targets on the first
        // enumeration, not on GetState. Do not cache a target or invoke it.
        let share = initialized_share_command(&mut store, "Windows.ModernShareFlyout");
        store.offer();
        if let Some(command) = share {
            if let Ok(with_selection) = command.cast::<IObjectWithSelection>() {
                let _ = unsafe { with_selection.SetSelection(&items) };
            }
            let mut state = 0;
            if unsafe { command.GetState(items.as_raw(), BOOL(1), &raw mut state) }.is_ok()
                && state & ECS_HIDDEN == 0
            {
                drop(subcommands(&command));
            }
        }
        ShellMenu::query(&items, CMF_DEFAULTONLY | CMF_VERBSONLY).map(drop)
    }

    /// Builds a curated Windows 11-style context menu for `selected` on the current STA.
    ///
    /// # Errors
    /// Returns a Shell error if `selected` is empty or binding `IContextMenu` fails.
    pub fn build(selected: &[ShellIdentity], options: ModernMenuOptions<'_>) -> Result<Self> {
        ModernMenuSession::default().build(selected, options)
    }

    fn build_in(
        session: &mut ModernMenuSession,
        selected: &[ShellIdentity],
        options: ModernMenuOptions<'_>,
        query: Query,
    ) -> Result<Option<Self>> {
        if selected.is_empty() {
            return Err(windows::core::Error::from_hresult(E_INVALIDARG));
        }
        // Route obvious host-only requests before doing filesystem I/O on the local STA.
        if query == Query::Documents && !document_candidates(selected, options.include_copy_as_path) {
            return Ok(None);
        }
        let kinds = selected.iter().map(SelectionItemKind::from_identity).collect::<Vec<_>>();
        // Only a document can lead the default query. Also validate every
        // extensionless companion and reject drives and cross-folder mixes.
        if query == Query::Documents && !document_kinds(&kinds) {
            return Ok(None);
        }
        if query != Query::Full && !can_split_selection(selected, &kinds, options.include_copy_as_path) {
            return Ok(None);
        }
        let items = shell_items(selected)?;
        let image = image_extension(&kinds)
            .filter(|_| options.include_copy_as_path)
            .map(str::to_owned);
        let discover = || (discover_packaged_groups(), enumerate_sync_roots());
        let (send, discovery) = std::sync::mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("menu-packages".into())
            .spawn(move || {
                let (packages, roots) = discover();
                let classes = image.as_deref()
                    .map(|ext| image_factories(&packages, ext))
                    .unwrap_or_default();
                // Deliver metadata first. The UI must not join a speculative COM call.
                if send.send((packages, roots)).is_ok() && classes.len() >= 2 {
                    prime_image_factories(&classes);
                }
            });
        let commands = match query {
            Query::Documents => {
                let Some((selection_menu, file, raw_items)) = document_commands(&items, &kinds) else {
                    return Ok(None);
                };
                SelectionCommands { selection_menu, file_menu: Some(file), permissions_menu: None, raw_items }
            }
            Query::Split => {
                let Some(commands) = split_selection_commands(&items, &kinds) else { return Ok(None) };
                commands
            }
            Query::Full => full_selection_commands(&items)?,
        };
        let SelectionCommands { selection_menu, file_menu, permissions_menu, mut raw_items } = commands;
        let mut next_id: u32 = 1;
        let mut bindings = HashMap::new();

        // 1. Build curated Win11 top action bar (Cut, Copy, Rename, Share, Delete)
        let quick_actions = build_quick_actions(
            &mut session.store,
            selected,
            &items,
            &raw_items,
            options,
            &mut next_id,
            &mut bindings,
        );

        // 2. Build Section 1 (Primary + File Utilities + native Win11 CommandStore commands)
        let mut entries = Vec::new();
        let mut seen_labels = HashSet::new();
        let mut used_offsets = HashSet::new();

        let section1 = build_primary_and_utility_section(
            &mut session.store,
            selected,
            &items,
            &selection_menu.context,
            &mut raw_items,
            options,
            &mut next_id,
            &mut bindings,
            &mut seen_labels,
            &mut used_offsets,
        );
        append_group(&mut entries, section1);
        drop(raw_items);

        // 3. Build Section 2 (Packaged Win11 Modern IExplorerCommand Extensions)
        let (packages, sync_roots) = discovery.recv().unwrap_or_else(|_| discover());
        let section2 = build_packaged_extensions(
            session,
            &packages,
            &kinds,
            selection_is_in_sync_root(selected, &sync_roots),
            &items,
            &mut next_id,
            &mut bindings,
            &mut seen_labels,
        );
        append_group(&mut entries, section2);

        // 4. Section 3 Footer: "Show more options" (no right-side shortcut text like native Win11;
        // Shift+F10 keyboard shortcut is still wired in the flyout).
        let show_more_id = alloc_id(&mut next_id);
        bindings.insert(show_more_id, CommandBinding::ShowMoreOptions);
        append_group(
            &mut entries,
            vec![ModernMenuItem::Command {
                id: show_more_id,
                label: options.show_more_options_label.to_owned(),
                enabled: true,
                is_default: false,
                checked: false,
                icon: None,
                canonical_verb: Some("showmoreoptions".to_owned()),
                trailing: String::new(),
                children: Vec::new(),
            }],
        );

        Ok(Some(Self {
            selected: selected.to_vec(),
            items,
            selection_menu,
            file_menu,
            permissions_menu,
            quick_actions,
            entries,
            bindings,
            show_more_id,
        }))
    }

    #[must_use]
    pub fn quick_actions(&self) -> &[QuickAction] {
        &self.quick_actions
    }

    /// Transfer action labels to the view without changing the command bindings.
    #[must_use]
    pub fn take_quick_actions(&mut self) -> Vec<QuickAction> {
        std::mem::take(&mut self.quick_actions)
    }

    #[must_use]
    pub fn items(&self) -> &[ModernMenuItem] {
        &self.entries
    }

    /// Transfer presentation data to the UI while retaining the live command
    /// bindings on this apartment. Subsequent calls to `items` return an empty slice.
    #[must_use]
    pub fn take_items(&mut self) -> Vec<ModernMenuItem> {
        std::mem::take(&mut self.entries)
    }

    #[must_use]
    pub const fn show_more_options_id(&self) -> u32 {
        self.show_more_id
    }

    fn command_owner(&self, offset: MenuOffset) -> Result<(&IContextMenu, usize)> {
        match offset {
            MenuOffset::Selection(i) => Ok((&self.selection_menu.context, i)),
            MenuOffset::Permissions(i) => {
                let sharing = self.permissions_menu.as_ref().ok_or(E_INVALIDARG)?;
                Ok((&sharing.context, i))
            }
            MenuOffset::FileOperation(i) => {
                let file = self.file_menu.as_ref().ok_or(E_INVALIDARG)?;
                Ok((&file.context, i))
            }
        }
    }

    /// Clipboard operations can be handed back to the long-lived UI STA
    /// so its tracked OLE data object survives dismissal of the menu.
    #[must_use]
    pub fn clipboard_command(&self, command_id: u32) -> Option<FileCommand> {
        let CommandBinding::ContextMenu { verb: Some(verb), .. } = self.bindings.get(&command_id)? else {
            return None;
        };
        crate::file_command::clipboard_verb(Some(verb))
    }

    /// Invokes a selected menu or quick-action command ID.
    ///
    /// # Errors
    /// Returns a Shell or clipboard error if the invoked command fails.
    pub fn invoke(
        &self,
        owner: HWND,
        command_id: u32,
        point: Option<POINT>,
    ) -> Result<ModernMenuAction> {
        let Some(binding) = self.bindings.get(&command_id) else {
            return Ok(ModernMenuAction::None);
        };
        match binding {
            CommandBinding::ShowMoreOptions => Ok(ModernMenuAction::ShowMoreOptions),
            CommandBinding::Rename => Ok(ModernMenuAction::Rename),
            CommandBinding::OpenLocation => {
                if let Some(first) = self.selected.first() {
                    open_location(first)?;
                }
                Ok(ModernMenuAction::Invoked)
            }
            CommandBinding::CopyAsPath => {
                copy_paths_to_clipboard(owner, &self.selected)?;
                Ok(ModernMenuAction::Invoked)
            }
            CommandBinding::ExplorerCommand(command) => {
                let hr = unsafe { command.Invoke(self.items.as_raw(), std::ptr::null_mut()) };
                let completed = command_completed(hr.ok())?;
                Ok(if completed {
                    ModernMenuAction::Invoked
                } else {
                    ModernMenuAction::None
                })
            }
            CommandBinding::ContextMenu { offset, verb } => {
                let verb_lower = verb.as_deref().map(str::to_ascii_lowercase);
                if self.selected.len() == 1 && verb_lower.as_deref() == Some("rename") {
                    return Ok(ModernMenuAction::Rename);
                }
                if let Some(cmd) = self.clipboard_command(command_id) {
                    let completed = invoke_file_commands(owner, &self.selected, cmd)?;
                    return Ok(if completed {
                        ModernMenuAction::Invoked
                    } else {
                        ModernMenuAction::None
                    });
                }
                let (context, index) = self.command_owner(*offset)?;
                let info = menu_invocation(owner, index, point);
                let result = unsafe { context.InvokeCommand((&raw const info).cast()) };
                if verb_lower.as_deref() == Some("delete") {
                    let completed = file_command_completed(FileCommand::Delete, result)?;
                    Ok(if completed {
                        ModernMenuAction::Deleted
                    } else {
                        ModernMenuAction::None
                    })
                } else {
                    let completed = command_completed(result)?;
                    Ok(if completed {
                        ModernMenuAction::Invoked
                    } else {
                        ModernMenuAction::None
                    })
                }
            }
        }
    }
}

fn alloc_id(next: &mut u32) -> u32 {
    let id = *next;
    *next = next.saturating_add(1);
    id
}

fn append_group(out: &mut Vec<ModernMenuItem>, group: Vec<ModernMenuItem>) {
    let cleaned = clean_separators(group);
    if cleaned.is_empty() {
        return;
    }
    if !out.is_empty() && !matches!(out.last(), Some(ModernMenuItem::Separator)) {
        out.push(ModernMenuItem::Separator);
    }
    out.extend(cleaned);
}

fn clean_separators(items: Vec<ModernMenuItem>) -> Vec<ModernMenuItem> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if matches!(item, ModernMenuItem::Separator) {
            if out.is_empty() || matches!(out.last(), Some(ModernMenuItem::Separator)) {
                continue;
            }
        }
        out.push(item);
    }
    while matches!(out.last(), Some(ModernMenuItem::Separator)) {
        out.pop();
    }
    out
}

// ============================================================================
// Raw IContextMenu HMENU Inspection
// ============================================================================

struct RawMenuItem {
    position: u32,
    offset: Option<MenuOffset>,
    label: String,
    shortcut: String,
    verb: Option<String>,
    enabled: bool,
    is_default: bool,
    checked: bool,
    bitmap: Option<MenuBitmap>,
    submenu: HMENU,
    children: Vec<RawMenuItem>,
}

struct ShellMenu {
    context: IContextMenu,
    menu: Menu,
}

impl ShellMenu {
    fn query(items: &IShellItemArray, flags: u32) -> Result<Self> {
        // Keep each queried menu alive with its owner until invocation on this STA.
        unsafe {
            let context: IContextMenu = items.BindToHandler(None, &BHID_SFUIObject)?;
            let menu = Menu(windows::checked::create_popup_menu()?);
            context.QueryContextMenu(
                menu.0, 0, 1, LAST_SHELL_MENU_COMMAND_ID, flags | CMF_CANRENAME,
            ).ok()?;
            Ok(Self { context, menu })
        }
    }

    // CMF_VERBSONLY omits the folder permissions cascade. Query the registered
    // Windows handler separately instead of loading every classic handler twice.
    fn folder_permissions(items: &IShellItemArray) -> Option<(Self, RawMenuItem)> {
        use windows::Win32::{System::Com::IDataObject, UI::Shell::{BHID_DataObject, IShellExtInit}};
        const SHARING: GUID = GUID::from_u128(0xf81e9010_6ea4_11ce_a7ff_00aa003ca9f6);
        let key = reg_open(HKEY_CLASSES_ROOT, r"Directory\shellex\ContextMenuHandlers\Sharing")?;
        if parse_guid(&reg_read_string(&key, "")?)? != SHARING {
            return None;
        }
        let sharing = unsafe {
            let data: IDataObject = items.BindToHandler(None, &BHID_DataObject).ok()?;
            let init: IShellExtInit = CoCreateInstance(&SHARING, None, CLSCTX_INPROC_SERVER).ok()?;
            init.Initialize(None, &data, None).ok()?;
            let context = init.cast::<IContextMenu>().ok()?;
            let menu = Menu(windows::checked::create_popup_menu().ok()?);
            context.QueryContextMenu(menu.0, 0, 1, LAST_SHELL_MENU_COMMAND_ID, CMF_NORMAL).ok().ok()?;
            Self { context, menu }
        };
        let mut rows = sharing.rows();
        let mut row = rows.swap_remove(find_share_with_index(&rows)?);
        populate_lazy_submenu(&sharing.context, &mut row);
        if row.children.is_empty() { return None; }
        fn assign_owner(row: &mut RawMenuItem) {
            if let Some(MenuOffset::Selection(id)) = row.offset {
                row.offset = Some(MenuOffset::Permissions(id));
            }
            row.children.iter_mut().for_each(assign_owner);
        }
        assign_owner(&mut row);
        Some((sharing, row))
    }

    fn rows(&self) -> Vec<RawMenuItem> {
        inspect_hmenu(&self.context, self.menu.0, 0)
    }
}

const LOCATION_VERBS: &[&str] = &["opencontaining", "openlocation", "findtarget", "openfilelocation"];

struct SelectionCommands {
    selection_menu: ShellMenu,
    file_menu: Option<ShellMenu>,
    permissions_menu: Option<ShellMenu>,
    raw_items: Vec<RawMenuItem>,
}

fn can_split_selection(
    selected: &[ShellIdentity],
    kinds: &[SelectionItemKind],
    include_copy_as_path: bool,
) -> bool {
    if !include_copy_as_path || kinds.is_empty() {
        return false;
    }
    let folder = |k: &SelectionItemKind| k.is_dir && !k.is_drive;
    if kinds.iter().all(|k| k.is_file) || kinds.iter().all(folder) {
        return true;
    }
    // A mixed selection can also use separate verb and file-operation menus.
    // Keep unknown providers, drives and special file types on the full query.
    let Some(parent) = selected.first().and_then(ShellIdentity::file_system_path).and_then(Path::parent) else {
        return false;
    };
    selected.iter().all(|s| s.file_system_path().and_then(Path::parent) == Some(parent))
        && kinds.iter().all(|k| {
            folder(k) || supports_document_query(k)
                || (k.is_file && k.extension.as_deref() == Some(".lnk"))
        })
}

fn split_selection_commands(items: &IShellItemArray, kinds: &[SelectionItemKind]) -> Option<SelectionCommands> {
    let (selection_menu, file, mut raw_items) = file_commands(items, kinds)?;
    let mut permissions_menu = None;
    if kinds.iter().all(|k| k.is_dir) && find_share_with_index(&raw_items).is_none() {
        let (permissions, row) = ShellMenu::folder_permissions(items)?;
        raw_items.push(row);
        permissions_menu = Some(permissions);
    }
    Some(SelectionCommands { selection_menu, file_menu: Some(file), permissions_menu, raw_items })
}

fn full_selection_commands(items: &IShellItemArray) -> Result<SelectionCommands> {
    let selection_menu = ShellMenu::query(items, CMF_NORMAL)?;
    let raw_items = selection_menu.rows();
    Ok(SelectionCommands { selection_menu, file_menu: None, permissions_menu: None, raw_items })
}

fn image_extension(kinds: &[SelectionItemKind]) -> Option<&str> {
    let [kind] = kinds else { return None };
    let ext = kind.extension.as_deref()?;
    (kind.is_file && is_image_type(ext)).then_some(ext)
}

fn is_image_type(ext: &str) -> bool {
    matches!(ext, ".png" | ".jpg" | ".jpeg" | ".bmp" | ".gif" | ".webp" | ".tif" | ".tiff")
}

fn text_extension(ext: &str) -> bool {
    ["txt", "md", "csv", "log", "json", "xml", "ini", "yaml", "yml"]
        .iter().any(|name| ext.eq_ignore_ascii_case(name))
}

fn supports_document_query(kind: &SelectionItemKind) -> bool {
    // Default handlers can omit special verbs such as Extract All and Mount.
    // Keep unknown types on the complete verb path.
    kind.is_file && kind.extension.as_deref().is_some_and(|ext| {
        is_image_type(ext) || ext.strip_prefix('.').is_some_and(text_extension)
    })
}

// A document-led selection can also contain ordinary folders. Leave images
// (Print), shortcuts (Open file location) and folder-led menus (Pin to Start)
// entirely in the host, including their extension discovery.
fn document_candidates(selected: &[ShellIdentity], include_copy_as_path: bool) -> bool {
    include_copy_as_path && !selected.is_empty() && selected.iter().enumerate().all(|(index, id)| {
        let Some(path) = id.file_system_path() else { return false };
        match path.extension() {
            Some(ext) => ext.to_str().is_some_and(text_extension),
            None => index != 0,
        }
    })
}

fn document_kinds(kinds: &[SelectionItemKind]) -> bool {
    kinds.first().is_some_and(supports_document_query)
        && kinds.iter().all(|k| (k.is_dir && !k.is_drive) || supports_document_query(k))
}

fn file_commands(
    items: &IShellItemArray,
    kinds: &[SelectionItemKind],
) -> Option<(ShellMenu, ShellMenu, Vec<RawMenuItem>)> {
    if kinds.iter().all(supports_document_query)
        && let Some(menu) = document_commands(items, kinds)
    {
        return Some(menu);
    }
    let shortcut = matches!(kinds, [kind] if kind.extension.as_deref() == Some(".lnk"));
    if shortcut {
        let attributes = unsafe { items.GetItemAt(0).ok()?.GetAttributes(SFGAO_LINK) }.ok()?;
        if attributes.0 & SFGAO_LINK.0 == 0 {
            return None;
        }
    }
    // Ask for the whole selection once per context. Retain the first context
    // for lazy Open With children and the second for filesystem operations.
    let verbs = ShellMenu::query(items, CMF_VERBSONLY).ok()?;
    let rows = verbs.rows();
    if shortcut {
        find_raw_by_verb(&rows, &["open"])?.offset?;
        find_raw_by_verb(&rows, LOCATION_VERBS)?.offset?;
    } else if !rows.iter().any(|r| r.offset.is_some() && r.is_default)
        && find_raw_by_verb(&rows, &["open", "openas"]).is_none()
    {
        return None;
    }
    let file = ShellMenu::query(items, CMF_NOVERBS).ok()?;
    if file.context == verbs.context {
        return None;
    }
    let rows = merge_file_operations(rows, file.rows(), kinds.len() == 1)?;
    Some((verbs, file, rows))
}

// Display localized association verbs from the default handler. The second
// context supplies file operations and lets us check for missing special verbs.
fn document_commands(
    items: &IShellItemArray,
    kinds: &[SelectionItemKind],
) -> Option<(ShellMenu, ShellMenu, Vec<RawMenuItem>)> {
    let single = kinds.len() == 1;
    let image = image_extension(kinds).is_some();
    let verbs = ShellMenu::query(items, CMF_DEFAULTONLY | CMF_VERBSONLY).ok()?;
    let mut rows = verbs.rows();
    let open = find_raw_by_verb(&rows, &["open"])?;
    if !open.is_default || open.offset.is_none() || open.label.is_empty() {
        return None;
    }
    let open_with = find_open_with_index(&rows);
    if single && open_with.is_none() { return None; }
    // A full invoke-optimized query still loads unrelated handlers and can
    // retain a USER object per menu. Ask for the default handlers only, then
    // validate the operations before using their offsets with this context.
    let operations = ShellMenu::query(items, CMF_DEFAULTONLY | CMF_OPTIMIZEFORINVOKE).ok()?;
    if operations.context == verbs.context {
        return None;
    }
    let mut file_rows = operations.rows();
    if !document_verbs_complete(&rows, &file_rows, image) {
        return None;
    }
    if open_with.is_none() && find_open_with_index(&file_rows).is_some() {
        return None;
    }
    if image && find_raw_by_verb(&rows, &["print"]).is_none() {
        let mut print = take_file_operation(&rows, &mut file_rows, "print")?;
        if print.label.eq_ignore_ascii_case("print") || print.label.is_empty() {
            let mui = reg_read_string(&command_store_key("Windows.print")?, "MUIVerb")?;
            let label = resolve_indirect_string(&mui)?;
            print.label = split_and_clean_label(label.trim_matches('\u{200b}')).0;
            if print.label.is_empty() {
                return None;
            }
        }
        rows.push(print);
    }
    // Check Print and all file operations before asking Shell to populate
    // Open With. A fallback has its own context and would populate it again.
    // The merge only appends rows, so the original index is still valid.
    let mut rows = merge_file_operations(rows, file_rows, single)?;
    if let Some(index) = open_with {
        populate_lazy_submenu(&verbs.context, &mut rows[index]);
        if rows[index].label.is_empty()
            || !rows[index].children.iter().any(|child| child.offset.is_some() && !child.label.is_empty())
        {
            return None;
        }
    }
    Some((verbs, operations, rows))
}

fn document_verbs_complete(rows: &[RawMenuItem], operations: &[RawMenuItem], image: bool) -> bool {
    // Invoke-optimized providers may return untranslated canonical names.
    // Fall back if the localized menu would lose a verb or its enabled state.
    if find_raw_by_verb(operations, &[
        "runas", "opennewwindow", "pintostartscreen", "unpinfromstartscreen",
        "pintohome", "unpinfromhome", "extract", "mount", "Windows.Play", "empty", "manage", "eject",
    ]).is_some() || find_raw_by_verb(operations, LOCATION_VERBS).is_some() {
        return false;
    }
    ["edit", "print"].iter().all(|&name| {
        let Some(op) = find_raw_by_verb(operations, &[name]) else { return true };
        match find_raw_by_verb(rows, &[name]) {
            Some(row) => row.offset.is_some() && !row.label.is_empty() && row.enabled == op.enabled,
            None => image && name == "print",
        }
    })
}

fn take_file_operation(
    rows: &[RawMenuItem],
    operations: &mut Vec<RawMenuItem>,
    name: &str,
) -> Option<RawMenuItem> {
    if find_raw_by_verb(rows, &[name]).is_some() {
        return None;
    }
    let idx = operations.iter().position(|r| {
        r.verb.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(name))
    })?;
    let mut row = operations.swap_remove(idx);
    let MenuOffset::Selection(index) = row.offset? else { return None };
    row.offset = Some(MenuOffset::FileOperation(index));
    Some(row)
}

fn merge_file_operations(
    mut rows: Vec<RawMenuItem>,
    mut operations: Vec<RawMenuItem>,
    single: bool,
) -> Option<Vec<RawMenuItem>> {
    for name in ["cut", "copy", "rename", "delete", "properties"] {
        // Some providers omit Rename for multiple files. The pane only
        // offers its inline editor when exactly one item is selected.
        if name == "rename" && !single {
            continue;
        }
        rows.push(take_file_operation(&rows, &mut operations, name)?);
    }
    Some(rows)
}

fn inspect_hmenu(context: &IContextMenu, menu: HMENU, depth: usize) -> Vec<RawMenuItem> {
    if depth > MAX_SUBMENU_DEPTH {
        return Vec::new();
    }
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if count <= 0 {
        return Vec::new();
    }
    let mut items = Vec::with_capacity(count as usize);
    for position in 0..count as u32 {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE
                | MIIM_ID
                | MIIM_STATE
                | MIIM_SUBMENU
                | MIIM_STRING_FLAG
                | MIIM_BITMAP_FLAG,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(menu, position, true, &raw mut info) }.is_err() {
            continue;
        }
        if (info.fType & MFT_SEPARATOR).0 != 0 {
            continue;
        }
        let raw_text = if info.cch > 0 {
            let mut buf = vec![0u16; info.cch as usize + 1];
            let mut text_info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_STRING_FLAG,
                dwTypeData: PWSTR(buf.as_mut_ptr()),
                cch: info.cch + 1,
                ..Default::default()
            };
            if unsafe { GetMenuItemInfoW(menu, position, true, &raw mut text_info) }.is_ok() {
                String::from_utf16_lossy(&buf[..text_info.cch as usize])
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let (label, shortcut) = split_and_clean_label(&raw_text);
        let offset = (1..=LAST_SHELL_MENU_COMMAND_ID)
            .contains(&info.wID)
            .then(|| info.wID as usize - 1);
        let verb = offset.and_then(|off| canonical_verb(context, off));
        let enabled = (info.fState & (MFS_DISABLED | MFS_GRAYED)).0 == 0;
        let is_default = (info.fState & MFS_DEFAULT).0 != 0;
        let checked = (info.fState & MFS_CHECKED).0 != 0;
        let bitmap = extract_hbitmap_bgra(info.hbmpItem);
        let children = if !info.hSubMenu.0.is_null() && depth > 0 {
            // Inside an already-expanded submenu, recurse cleanly.
            inspect_hmenu(context, info.hSubMenu, depth + 1)
        } else {
            Vec::new()
        };
        items.push(RawMenuItem {
            position,
            offset: offset.map(MenuOffset::Selection),
            label,
            shortcut,
            verb,
            enabled,
            is_default,
            checked,
            bitmap,
            submenu: info.hSubMenu,
            children,
        });
    }
    items
}

fn populate_lazy_submenu(context: &IContextMenu, raw: &mut RawMenuItem) {
    if raw.submenu.0.is_null() || !raw.children.is_empty() {
        return;
    }
    let count_before = unsafe { GetMenuItemCount(Some(raw.submenu)) };
    if count_before <= 1 {
        let wp = WPARAM(raw.submenu.0 as usize);
        let lp = LPARAM(raw.position as isize);
        unsafe {
            if let Ok(cm3) = context.cast::<IContextMenu3>() {
                let mut result = LRESULT::default();
                let _ = cm3.HandleMenuMsg2(WM_INITMENUPOPUP, wp, lp, Some(&raw mut result));
            } else if let Ok(cm2) = context.cast::<IContextMenu2>() {
                let _ = cm2.HandleMenuMsg(WM_INITMENUPOPUP, wp, lp);
            }
        }
    }
    raw.children = inspect_hmenu(context, raw.submenu, 1);
}

/// Cleans Win32 menu mnemonics (`&`, `(&X)`, `\tShortcut`) while preserving original case.
pub(crate) fn split_and_clean_label(raw: &str) -> (String, String) {
    let (label_part, shortcut_part) = match raw.split_once('\t') {
        Some((l, s)) => (l, s.trim().to_owned()),
        None => (raw, String::new()),
    };
    let mut cleaned = String::with_capacity(label_part.len());
    let mut chars = label_part.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                cleaned.push('&');
                chars.next();
            }
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim();
    let without_cjk_mnemonic = trimmed
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .filter(|(_, key)| key.len() == 1 && key.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map_or(trimmed, |(prefix, _)| prefix.trim_end());
    (without_cjk_mnemonic.to_owned(), shortcut_part)
}

// ============================================================================
// Top Action Bar & Curated Primary / Utility Groups
// ============================================================================

fn matches_verb(item: &RawMenuItem, verbs: &[&str]) -> bool {
    item.verb.as_deref().is_some_and(|v| verbs.iter().any(|name| v.eq_ignore_ascii_case(name)))
}

fn find_raw_by_verb<'a>(raw_items: &'a [RawMenuItem], verbs: &[&str]) -> Option<&'a RawMenuItem> {
    raw_items.iter().find(|item| matches_verb(item, verbs))
}

fn build_quick_actions(
    store: &mut CommandStore,
    selected: &[ShellIdentity],
    items: &IShellItemArray,
    raw_items: &[RawMenuItem],
    options: ModernMenuOptions<'_>,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
) -> Vec<QuickAction> {
    let mut actions = Vec::with_capacity(5);

    // Cut
    let cut_raw = find_raw_by_verb(raw_items, &["cut"]);
    let cut_id = alloc_id(next_id);
    if let Some(raw) = cut_raw.filter(|r| r.enabled)
        && let Some(offset) = raw.offset
    {
        bindings.insert(
            cut_id,
            CommandBinding::ContextMenu {
                offset,
                verb: raw.verb.clone(),
            },
        );
    }
    actions.push(QuickAction {
        kind: QuickActionKind::Cut,
        id: cut_id,
        enabled: cut_raw.is_some_and(|r| r.enabled && r.offset.is_some()),
        label: cut_raw
            .filter(|r| !r.label.is_empty())
            .map_or_else(|| options.cut_label.to_owned(), |r| r.label.clone()),
    });

    // Copy
    let copy_raw = find_raw_by_verb(raw_items, &["copy"]);
    let copy_id = alloc_id(next_id);
    if let Some(raw) = copy_raw.filter(|r| r.enabled)
        && let Some(offset) = raw.offset
    {
        bindings.insert(
            copy_id,
            CommandBinding::ContextMenu {
                offset,
                verb: raw.verb.clone(),
            },
        );
    }
    actions.push(QuickAction {
        kind: QuickActionKind::Copy,
        id: copy_id,
        enabled: copy_raw.is_some_and(|r| r.enabled && r.offset.is_some()),
        label: copy_raw
            .filter(|r| !r.label.is_empty())
            .map_or_else(|| options.copy_label.to_owned(), |r| r.label.clone()),
    });

    // Rename (single selection only, triggers LucidPane's native inline rename editor)
    let rename_raw = find_raw_by_verb(raw_items, &["rename"]);
    let rename_enabled =
        options.allow_rename && selected.len() == 1 && rename_raw.is_some_and(|r| r.enabled);
    let rename_id = alloc_id(next_id);
    if rename_enabled {
        bindings.insert(rename_id, CommandBinding::Rename);
    }
    actions.push(QuickAction {
        kind: QuickActionKind::Rename,
        id: rename_id,
        enabled: rename_enabled,
        label: rename_raw
            .filter(|r| !r.label.is_empty())
            .map_or_else(|| options.rename_label.to_owned(), |r| r.label.clone()),
    });

    // Share (from IContextMenu verb or native Windows.ModernShare IExplorerCommand)
    let share_id = alloc_id(next_id);
    let share_raw = find_raw_by_verb(raw_items, &["Windows.ModernShare", "ModernShare", "share"]);
    let (share_enabled, share_label) = if let Some(raw) =
        share_raw.filter(|r| r.enabled && r.offset.is_some())
    {
        bindings.insert(
            share_id,
            CommandBinding::ContextMenu {
                offset: raw.offset.unwrap(),
                verb: raw.verb.clone(),
            },
        );
        (
            true,
            if raw.label.is_empty() {
                options.share_label.to_owned()
            } else {
                raw.label.clone()
            },
        )
    } else if let Some((cmd, title, enabled)) = try_bind_modern_share(store, items) {
        if enabled {
            bindings.insert(share_id, CommandBinding::ExplorerCommand(cmd));
        }
        (
            enabled,
            title.filter(|t| !t.is_empty()).unwrap_or_else(|| options.share_label.to_owned()),
        )
    } else {
        (false, options.share_label.to_owned())
    };
    actions.push(QuickAction {
        kind: QuickActionKind::Share,
        id: share_id,
        enabled: share_enabled,
        label: share_label,
    });

    // Delete
    let delete_raw = find_raw_by_verb(raw_items, &["delete"]);
    let delete_id = alloc_id(next_id);
    if let Some(raw) = delete_raw.filter(|r| r.enabled)
        && let Some(offset) = raw.offset
    {
        bindings.insert(
            delete_id,
            CommandBinding::ContextMenu {
                offset,
                verb: raw.verb.clone(),
            },
        );
    }
    actions.push(QuickAction {
        kind: QuickActionKind::Delete,
        id: delete_id,
        enabled: delete_raw.is_some_and(|r| r.enabled && r.offset.is_some()),
        label: delete_raw
            .filter(|r| !r.label.is_empty())
            .map_or_else(|| options.delete_label.to_owned(), |r| r.label.clone()),
    });

    actions
}

// The share verbs use the command name to choose between the toolbar button
// and the target flyout. Never call GetState on an uninitialized share verb.
#[windows_core::interface("85075acf-231f-40ea-9610-d26b7b58f638")]
unsafe trait IInitializeCommand: windows_core::IUnknown {
    fn Initialize(&self, name: PCWSTR, bag: *mut c_void) -> HRESULT;
}

#[windows_core::interface("55272a00-42cb-11ce-8135-00aa004bb851")]
unsafe trait IPropertyBag: windows_core::IUnknown {
    fn Read(&self, name: PCWSTR, value: *mut c_void, error_log: *mut c_void) -> HRESULT;
    fn Write(&self, name: PCWSTR, value: *mut c_void) -> HRESULT;
}

// No per-selection property overrides. IPropertyBag reports missing properties
// as E_INVALIDARG and must not modify the caller's VARIANT on failure.
#[windows_core::implement(IPropertyBag, Agile = false)]
struct ShareProperties;
impl IPropertyBag_Impl for ShareProperties_Impl {
    unsafe fn Read(&self, _: PCWSTR, _: *mut c_void, _: *mut c_void) -> HRESULT {
        E_INVALIDARG
    }
    unsafe fn Write(&self, _: PCWSTR, _: *mut c_void) -> HRESULT {
        windows::Win32::Foundation::E_ACCESSDENIED
    }
}

fn initialized_share_command(store: &mut CommandStore, name: &'static str) -> Option<IExplorerCommand> {
    let clsid = store.handler(name)?.clsid;
    let command: IExplorerCommand = unsafe {
        CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER).ok()?
    };
    let init = command.cast::<IInitializeCommand>().ok()?;
    let bag: IPropertyBag = ShareProperties.into();
    let name = HSTRING::from(name);
    unsafe { init.Initialize(PCWSTR(name.as_ptr()), bag.as_raw()) }.ok().ok()?;
    Some(command)
}

fn subcommands(command: &IExplorerCommand) -> Option<IEnumExplorerCommand> {
    let mut raw = std::ptr::null_mut();
    unsafe { command.EnumSubCommands(&raw mut raw) }.ok().ok()?;
    (!raw.is_null()).then(|| unsafe { IEnumExplorerCommand::from_raw(raw) })
}

fn try_bind_modern_share(
    store: &mut CommandStore,
    items: &IShellItemArray,
) -> Option<(IExplorerCommand, Option<String>, bool)> {
    let command = initialized_share_command(store, "Windows.ModernShare")?;
    if let Ok(with_sel) = command.cast::<IObjectWithSelection>() {
        let _ = unsafe { with_sel.SetSelection(items) };
    }
    let mut state = 0u32;
    let hr = unsafe { command.GetState(items.as_raw(), BOOL(1), &raw mut state) };
    if hr.is_err() || (state & ECS_HIDDEN) != 0 {
        return None;
    }
    let enabled = (state & ECS_DISABLED) == 0;
    let title = read_explorer_command_title(&command, items)
        .map(|title| split_and_clean_label(&title).0);
    Some((command, title, enabled))
}

fn raw_to_modern_item(
    raw: &RawMenuItem,
    is_default: bool,
    trailing_override: Option<&str>,
    icon_override: Option<MenuBitmap>,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
) -> Option<ModernMenuItem> {
    if raw.label.is_empty() {
        return None;
    }
    let mut children = Vec::new();
    for child in &raw.children {
        if let Some(item) = raw_to_modern_item(child, false, None, None, next_id, bindings) {
            children.push(item);
        }
    }
    let id = alloc_id(next_id);
    if children.is_empty() {
        let offset = raw.offset?;
        bindings.insert(
            id,
            CommandBinding::ContextMenu {
                offset,
                verb: raw.verb.clone(),
            },
        );
    }
    let trailing = if !raw.shortcut.is_empty() {
        raw.shortcut.clone()
    } else if let Some(hint) = trailing_override {
        hint.to_owned()
    } else {
        String::new()
    };
    Some(ModernMenuItem::Command {
        id,
        label: raw.label.clone(),
        enabled: raw.enabled,
        is_default,
        checked: raw.checked,
        icon: raw.bitmap.clone().or(icon_override),
        canonical_verb: raw.verb.clone(),
        trailing,
        children,
    })
}

#[allow(clippy::too_many_arguments)]
fn push_raw_item(
    group: &mut Vec<ModernMenuItem>,
    context: &IContextMenu,
    raw: &mut RawMenuItem,
    is_default: bool,
    expand_sub: bool,
    trailing_override: Option<&str>,
    icon_override: Option<MenuBitmap>,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
    seen_labels: &mut HashSet<String>,
    used_offsets: &mut HashSet<MenuOffset>,
) -> bool {
    if let Some(off) = raw.offset
        && used_offsets.contains(&off)
    {
        return false;
    }
    if expand_sub && !raw.submenu.0.is_null() {
        populate_lazy_submenu(context, raw);
        if raw.children.is_empty() && raw.offset.is_none() {
            return false;
        }
    }
    let norm = normalize_menu_label(&raw.label);
    if norm.is_empty() || !seen_labels.insert(norm) {
        return false;
    }
    if let Some(item) =
        raw_to_modern_item(raw, is_default, trailing_override, icon_override, next_id, bindings)
    {
        if let Some(off) = raw.offset {
            used_offsets.insert(off);
        }
        group.push(item);
        true
    } else {
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn build_primary_and_utility_section(
    store: &mut CommandStore,
    selected: &[ShellIdentity],
    items: &IShellItemArray,
    context: &IContextMenu,
    raw_items: &mut [RawMenuItem],
    options: ModernMenuOptions<'_>,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
    seen_labels: &mut HashSet<String>,
    used_offsets: &mut HashSet<MenuOffset>,
) -> Vec<ModernMenuItem> {
    let mut group = Vec::new();

    // 1. Default Open action — regular weight (NOT bold, matching native Win11),
    // with the item's real colored app/file icon and trailing "Enter".
    if let Some(idx) = raw_items
        .iter()
        .position(|r| r.is_default && !r.label.is_empty() && r.offset.is_some())
        .or_else(|| {
            raw_items.iter().position(|r| {
                r.verb
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case("open") || v.eq_ignore_ascii_case("explore"))
                    && r.offset.is_some()
            })
        })
    {
        let open_icon = if raw_items[idx].bitmap.is_none() {
            selected.first().and_then(extract_item_icon)
        } else {
            None
        };
        push_raw_item(
            &mut group, context, &mut raw_items[idx], false, false, Some("Enter"), open_icon,
            next_id, bindings, seen_labels, used_offsets,
        );
    }

    // 2. Native Win11 CommandStore: "Send to my phone" (if visible for this selection)
    if let Some(item) = query_command_store_command(
        store,
        "Windows.SendToMyPhone",
        items,
        next_id,
        bindings,
        seen_labels,
    ) {
        group.push(item);
    }

    // Sharing to apps is distinct from the legacy permissions submenu.
    let flyout = initialized_share_command(store, "Windows.ModernShareFlyout")
        .and_then(|command| query_live_explorer_command(
            command, None, None, Some("Windows.Share"), true, items,
            next_id, bindings, seen_labels, 0,
        ));
    if let Some(item) = flyout {
        group.push(item);
    } else if let Some(idx) = find_share_with_index(raw_items) {
        if push_raw_item(
            &mut group, context, &mut raw_items[idx], false, true, None, None,
            next_id, bindings, seen_labels, used_offsets,
        ) && let Some(ModernMenuItem::Command { canonical_verb, .. }) = group.last_mut()
            && canonical_verb.is_none()
        {
            *canonical_verb = Some("Windows.Share".to_owned());
        }
    }

    // 4. Run as administrator (`runas`, with real Windows UAC shield icon)
    if let Some(idx) = raw_items
        .iter()
        .position(|r| r.verb.as_deref().is_some_and(|v| v.eq_ignore_ascii_case("runas")))
    {
        let shield_icon = if raw_items[idx].bitmap.is_none() {
            extract_uac_shield_icon()
        } else {
            None
        };
        push_raw_item(
            &mut group, context, &mut raw_items[idx], false, false, None, shield_icon,
            next_id, bindings, seen_labels, used_offsets,
        );
    }

    // 5. Open with (`openas` — populate lazy submenu!)
    if let Some(idx) = find_open_with_index(raw_items) {
        push_raw_item(
            &mut group, context, &mut raw_items[idx], false, true, None, None,
            next_id, bindings, seen_labels, used_offsets,
        );
    }

    // 6. Open file location (native Shell verb `"opencontaining"` for `.lnk`, or built-in for non-`.lnk` files/folders)
    let has_native_location = if let Some(idx) = raw_items.iter().position(|r| {
        r.verb.as_deref().is_some_and(|v| {
            LOCATION_VERBS.iter().any(|name| v.eq_ignore_ascii_case(name))
        }) || (!options.open_location_label.is_empty()
            && normalize_menu_label(&r.label) == normalize_menu_label(options.open_location_label))
    }) {
        push_raw_item(
            &mut group, context, &mut raw_items[idx], false, false, None, None,
            next_id, bindings, seen_labels, used_offsets,
        )
    } else {
        false
    };

    if !has_native_location
        && options.include_open_location
        && selected.len() == 1
        && let Some(path) = selected[0]
            .file_system_path()
            .filter(|p| p.parent().is_some())
        && !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
    {
        let norm = normalize_menu_label(options.open_location_label);
        if !norm.is_empty() && seen_labels.insert(norm) {
            let id = alloc_id(next_id);
            bindings.insert(id, CommandBinding::OpenLocation);
            group.push(ModernMenuItem::Command {
                id,
                label: options.open_location_label.to_owned(),
                enabled: true,
                is_default: false,
                checked: false,
                icon: None,
                canonical_verb: Some("openlocation".to_owned()),
                trailing: String::new(),
                children: Vec::new(),
            });
        }
    }

    // 7. Open in new window (for folders)
    if let Some(idx) = raw_items.iter().position(|r| {
        r.verb
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("opennewwindow"))
    }) {
        push_raw_item(
            &mut group, context, &mut raw_items[idx], false, false, None, None,
            next_id, bindings, seen_labels, used_offsets,
        );
    }

    // 8. Pin / Unpin from Start (`pintostartscreen` / `unpinfromstartscreen`)
    if let Some(idx) = raw_items.iter().position(|r| {
        r.verb.as_deref().is_some_and(|v| {
            v.eq_ignore_ascii_case("pintostartscreen")
                || v.eq_ignore_ascii_case("unpinfromstartscreen")
        })
    }) {
        push_raw_item(
            &mut group, context, &mut raw_items[idx], false, false, None, None,
            next_id, bindings, seen_labels, used_offsets,
        );
    }

    // Quick access and file favorites are distinct verbs. Keep the Shell's
    // offset, localized label and state when the optimized query supplied them.
    if !push_verb_item(
        &mut group, raw_items, HOME_VERBS, None,
        next_id, bindings, seen_labels, used_offsets,
    ) && let Some(item) = query_command_store_command(
        store, "Windows.PinToHomeFile", items, next_id, bindings, seen_labels,
    ) {
        group.push(item);
    }

    // 10. Contextual Shell verbs (Edit, Print, Empty Recycle Bin, Manage, Mount, Eject, Play)
    for verb in ["edit", "print", "empty", "manage", "mount", "eject", "Windows.Play"] {
        if let Some(idx) = raw_items
            .iter()
            .position(|r| r.verb.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(verb)))
        {
            push_raw_item(
                &mut group, context, &mut raw_items[idx], false, false, None, None,
                next_id, bindings, seen_labels, used_offsets,
            );
        }
    }

    // 11. Extract all (archives)
    push_verb_item(
        &mut group, raw_items, &["extract", "Windows.CompressedFolder.ExtractAll"], None,
        next_id, bindings, seen_labels, used_offsets,
    );

    // 12. Native Win11 "Compress to... >" (ZIP / 7z / TAR / Wizard submenu)
    if let Some(item) = query_command_store_command(
        store,
        "Windows.CompressTo",
        items,
        next_id,
        bindings,
        seen_labels,
    ) {
        group.push(item);
    } else if let Some(raw) = raw_items.iter_mut().find(|row| matches_verb(row, COMPRESSION_VERBS)) {
        push_raw_item(
            &mut group, context, raw, false, true, None, None,
            next_id, bindings, seen_labels, used_offsets,
        );
    }

    // 13. Copy as path (Shell verb or built-in fallback for filesystem selections)
    let added_copy_path = push_verb_item(
        &mut group, raw_items, &["copyaspath", "Windows.CopyAsPath"], Some("Ctrl+Shift+C"),
        next_id, bindings, seen_labels, used_offsets,
    );
    if !added_copy_path
        && options.include_copy_as_path
        && !selected.is_empty()
        && selected.iter().all(|s| s.file_system_path().is_some())
    {
        let norm = normalize_menu_label(options.copy_as_path_label);
        if !norm.is_empty() && seen_labels.insert(norm) {
            let id = alloc_id(next_id);
            bindings.insert(id, CommandBinding::CopyAsPath);
            group.push(ModernMenuItem::Command {
                id,
                label: options.copy_as_path_label.to_owned(),
                enabled: true,
                is_default: false,
                checked: false,
                icon: None,
                canonical_verb: Some("copyaspath".to_owned()),
                trailing: "Ctrl+Shift+C".to_owned(),
                children: Vec::new(),
            });
        }
    }

    // 14. Properties (`Alt+Enter`)
    push_verb_item(
        &mut group, raw_items, &["properties"], Some("Alt+Enter"),
        next_id, bindings, seen_labels, used_offsets,
    );

    group
}

fn find_share_with_index(raw_items: &[RawMenuItem]) -> Option<usize> {
    raw_items.iter().position(|r| {
        !r.submenu.0.is_null()
            && (r
                .verb
                .as_deref()
                .is_some_and(|v| {
                    v.eq_ignore_ascii_case("Windows.Share")
                        || v.eq_ignore_ascii_case("sharing")
                        || v.eq_ignore_ascii_case("share")
                        || v.eq_ignore_ascii_case("giveaccessto")
                })
                || matches!(
                    normalize_menu_label(&r.label).as_str(),
                    "give access to"
                        | "share with"
                        | "共享对象"
                        | "授予访问权限"
                        | "授與存取權給"
                        | "アクセスを許可する"
                        | "액세스 권한 부여"
                        | "zugriff gewähren auf"
                        | "предоставить доступ к"
                ))
    })
}

fn find_open_with_index(raw_items: &[RawMenuItem]) -> Option<usize> {
    raw_items
        .iter()
        .position(|r| {
            r.verb
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case("openas"))
        })
        .or_else(|| {
            // Some Windows builds attach the "Open with" submenu with no canonical verb on the
            // parent popup row (verb lives only on its lazy children or label matches).
            raw_items.iter().position(|r| {
                !r.submenu.0.is_null()
                    && matches!(
                        normalize_menu_label(&r.label).as_str(),
                        "open with" | "打开方式" | "開啟檔案" | "プログラムから開く" | "연결 프로그램" | "öffnen mit" | "открыть с помощью"
                    )
            })
        })
}

#[allow(clippy::too_many_arguments)]
fn push_verb_item(
    group: &mut Vec<ModernMenuItem>,
    raw_items: &[RawMenuItem],
    verbs: &[&str],
    trailing_hint: Option<&str>,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
    seen_labels: &mut HashSet<String>,
    used_offsets: &mut HashSet<MenuOffset>,
) -> bool {
    let Some(raw) = find_raw_by_verb(raw_items, verbs) else {
        return false;
    };
    if let Some(off) = raw.offset
        && used_offsets.contains(&off)
    {
        return false;
    }
    let norm = normalize_menu_label(&raw.label);
    if norm.is_empty() || !seen_labels.insert(norm) {
        return false;
    }
    if let Some(item) = raw_to_modern_item(raw, false, trailing_hint, None, next_id, bindings) {
        if let Some(off) = raw.offset {
            used_offsets.insert(off);
        }
        group.push(item);
        true
    } else {
        false
    }
}

const HOME_VERBS: &[&str] = &[
    "pintohome", "unpinfromhome", "pintohomefile", "unpinfromhomefile", "Windows.PinToHomeFile",
];
const COMPRESSION_VERBS: &[&str] = &[
    "Windows.CompressTo", "Windows.CompressedFolder.CompressTo", "compress",
];

fn query_command_store_command(
    store: &mut CommandStore,
    store_name: &'static str,
    items: &IShellItemArray,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
    seen_labels: &mut HashSet<String>,
) -> Option<ModernMenuItem> {
    let entry = store.handler(store_name)?;
    let command: IExplorerCommand = unsafe {
        CoCreateInstance(&entry.clsid, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER).ok()?
    };
    query_live_explorer_command(
        command,
        None,
        entry.mui_verb.as_deref(),
        Some(store_name),
        true,
        items,
        next_id,
        bindings,
        seen_labels,
        0,
    )
}

// ============================================================================
// Packaged Win11 Modern `IExplorerCommand` Extension Discovery & Invocation
// ============================================================================

#[derive(Clone, Debug)]
struct PackagedVerbGroup {
    package_full_name: String,
    display_name: Option<String>,
    logo_rel: Option<String>,
    package_root: PathBuf,
    external_location: Option<PathBuf>,
    explorer_verbs: Vec<(GUID, Vec<String>)>,
    cloud_verbs: Vec<GUID>,
}

struct ExtensionCache {
    fingerprint: u64,
    groups: Arc<[PackagedVerbGroup]>,
}

static EXTENSION_CACHE: Mutex<Option<ExtensionCache>> = Mutex::new(None);

// Only request factories for explicitly matched out-of-process image verbs.
// The caller still binds commands and queries their state on its original STA.
fn image_factories(packages: &[PackagedVerbGroup], extension: &str) -> Vec<GUID> {
    let mut seen = HashSet::new();
    packages.iter()
        .flat_map(|pkg| &pkg.explorer_verbs)
        .filter(|(id, types)| {
            types.iter().any(|ty| ty.eq_ignore_ascii_case(extension)) && seen.insert(*id)
        })
        .map(|(id, _)| *id)
        .take(8)
        .collect()
}

fn request_factories(classes: &[GUID]) {
    windows_core::link!("ole32.dll" "system" fn CoGetClassObject(
        clsid: *const GUID, context: u32, server: *mut c_void, iid: *const GUID,
        factory: *mut *mut c_void,
    ) -> HRESULT);
    let Ok(_sta) = crate::ShellApartment::initialize_sta() else { return };
    for id in classes {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: No remote server info is supplied. A successful call transfers
        // one IUnknown reference, released here before the apartment goes away.
        unsafe {
            let result = CoGetClassObject(
                id, CLSCTX_LOCAL_SERVER.0, std::ptr::null_mut(),
                &windows_core::IUnknown::IID, &raw mut ptr,
            );
            if result.is_ok() && !ptr.is_null() {
                drop(windows_core::IUnknown::from_raw(ptr));
            }
        }
    }
}

fn prime_image_factories(classes: &[GUID]) {
    // Spend at most one extra short-lived worker on the first image menu.
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    std::thread::scope(|scope| {
        let (a, b) = classes.split_at(classes.len() / 2);
        let other = std::thread::Builder::new()
            .name("menu-image".into())
            .spawn_scoped(scope, || request_factories(a));
        request_factories(b);
        if let Ok(job) = other {
            let _ = job.join();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn build_packaged_extensions(
    session: &mut ModernMenuSession,
    packages: &[PackagedVerbGroup],
    selection_kinds: &[SelectionItemKind],
    in_sync_root: bool,
    items: &IShellItemArray,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
    seen_labels: &mut HashSet<String>,
) -> Vec<ModernMenuItem> {
    let mut group = Vec::new();
    let mut visited_clsids = HashSet::new();

    for pkg in packages {
        let mut pkg_items = Vec::new();
        let mut pkg_seen = HashSet::new();
        let icon_root = pkg
            .external_location
            .as_deref()
            .unwrap_or(pkg.package_root.as_path());

        // 1. Query FileExplorerContextMenus verbs in manifest declaration order
        //    (so initializer placeholders like OneDrive's Command0 always run first!).
        for (clsid, item_types) in &pkg.explorer_verbs {
            if !verb_matches_selection(item_types, selection_kinds) {
                continue;
            }
            if !visited_clsids.insert(*clsid) {
                continue;
            }
            let office = *clsid == CLSID_OFFICE_HUB_ASK
                && pkg.package_full_name.starts_with("Microsoft.MicrosoftOfficeHub_");
            if office && let Some((package, command)) = session.office_command.take()
                && package == pkg.package_full_name
                && let Some(item) = query_live_explorer_command(
                    command.clone(), Some(icon_root), None, None, false, items,
                    next_id, bindings, &mut pkg_seen, 0,
                )
            {
                session.office_command = Some((package, command));
                pkg_items.push(item);
                continue;
            }
            if let Some(menu_item) = query_explorer_command(
                clsid,
                Some(icon_root),
                items,
                next_id,
                bindings,
                &mut pkg_seen,
                0,
            ) {
                // Never keep an extension with mutable selection state across menus.
                if office && let ModernMenuItem::Command { id, .. } = &menu_item
                    && let Some(CommandBinding::ExplorerCommand(command)) = bindings.get(id)
                    && command.cast::<IObjectWithSelection>().is_err_and(|e| e.code() == E_NOINTERFACE)
                {
                    session.office_command = Some((pkg.package_full_name.clone(), command.clone()));
                }
                pkg_items.push(menu_item);
            }
        }

        // 2. Query CloudFilesContextMenus verbs when the selection is inside a registered sync root.
        if in_sync_root && !pkg.cloud_verbs.is_empty() {
            for clsid in &pkg.cloud_verbs {
                if !visited_clsids.insert(*clsid) {
                    continue;
                }
                if let Some(menu_item) = query_explorer_command(
                    clsid,
                    Some(icon_root),
                    items,
                    next_id,
                    bindings,
                    &mut pkg_seen,
                    0,
                ) {
                    pkg_items.push(menu_item);
                }
            }
        }

        if pkg_items.is_empty() {
            continue;
        }

        // 3. Windows 11 `LoadAppGroupMenu` grouping:
        //    Group into `<DisplayName> >` with `<Logo>` when a package yields >= 2 visible
        //    commands, OR when a CloudFiles provider (like OneDrive) returns >= 1 command.
        //    Never double-wrap a single item that is already a cascading submenu.
        let single_already_submenu = pkg_items.len() == 1
            && matches!(
                &pkg_items[0],
                ModernMenuItem::Command { children, .. } if !children.is_empty()
            );
        let should_group = !single_already_submenu
            && (pkg_items.len() >= 2 || !pkg.cloud_verbs.is_empty())
            && pkg.display_name.as_deref().is_some_and(|n| !n.is_empty());

        if should_group && let Some(display_name) = &pkg.display_name {
            let norm = normalize_menu_label(display_name);
            if !norm.is_empty() && seen_labels.insert(norm) {
                let logo_icon = load_package_logo(pkg).or_else(|| {
                    pkg_items.iter().find_map(|item| match item {
                        ModernMenuItem::Command { icon, .. } => icon.clone(),
                        ModernMenuItem::Separator => None,
                    })
                });
                let id = alloc_id(next_id);
                group.push(ModernMenuItem::Command {
                    id,
                    label: display_name.clone(),
                    enabled: true,
                    is_default: false,
                    checked: false,
                    icon: logo_icon,
                    canonical_verb: None,
                    trailing: String::new(),
                    children: pkg_items,
                });
            }
        } else {
            for item in pkg_items {
                if let ModernMenuItem::Command { ref label, .. } = item {
                    let norm = normalize_menu_label(label);
                    if norm.is_empty() || !seen_labels.insert(norm) {
                        continue;
                    }
                }
                group.push(item);
            }
        }
    }
    // Preserve the Win11 `LoadAppGroupMenu` package display-name ordering established in
    // `discover_packaged_groups()` (e.g. Bandizip -> NanaZip -> OneDrive -> PowerToys ->
    // QQ -> Thunder -> VS Code -> Windows Notepad).
    group
}

fn load_package_logo(pkg: &PackagedVerbGroup) -> Option<MenuBitmap> {
    let logo_rel = pkg.logo_rel.as_deref()?;
    let normalized = logo_rel.replace('/', "\\");
    for base in [
        pkg.external_location.as_deref(),
        Some(pkg.package_root.as_path()),
    ]
    .into_iter()
    .flatten()
    {
        let candidate = base.join(&normalized);
        if candidate.is_file()
            && let Some(bmp) = load_icon_location_bgra(&candidate.to_string_lossy(), Some(base))
        {
            return Some(bmp);
        }
    }
    None
}

fn selection_is_in_sync_root(selected: &[ShellIdentity], sync_roots: &[PathBuf]) -> bool {
    if selected.is_empty() || sync_roots.is_empty() {
        return false;
    }
    selected.iter().all(|id| {
        let Some(path) = id.file_system_path() else {
            return false;
        };
        path_is_under_any_root(path, sync_roots)
    })
}

fn path_is_under_any_root(path: &Path, roots: &[PathBuf]) -> bool {
    let norm_path = path.to_string_lossy().to_ascii_lowercase();
    roots.iter().any(|root| {
        let norm_root = root
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        if norm_root.is_empty() {
            return false;
        }
        norm_path == norm_root
            || (norm_path.starts_with(&norm_root)
                && norm_path.as_bytes().get(norm_root.len()) == Some(&b'\\'))
    })
}

#[derive(Clone, Debug)]
struct SelectionItemKind {
    is_filesystem: bool,
    is_file: bool,
    is_dir: bool,
    is_drive: bool,
    extension: Option<String>,
}

impl SelectionItemKind {
    fn from_identity(identity: &ShellIdentity) -> Self {
        match identity {
            ShellIdentity::FileSystem { path, .. } => {
                let metadata = path.metadata().ok();
                let is_dir = metadata.as_ref().is_some_and(std::fs::Metadata::is_dir);
                let is_drive = is_dir && path.parent().is_none();
                let extension = if is_dir {
                    None
                } else {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| format!(".{}", e.to_ascii_lowercase()))
                };
                Self {
                    is_filesystem: true,
                    is_file: metadata.as_ref().is_some_and(std::fs::Metadata::is_file),
                    is_dir,
                    is_drive,
                    extension,
                }
            }
            ShellIdentity::Namespace { .. } => Self {
                is_filesystem: false,
                is_file: false,
                is_dir: false,
                is_drive: false,
                extension: None,
            },
        }
    }

    fn matches_item_type(&self, item_type: &str) -> bool {
        let ty = item_type.trim();
        if ty.eq_ignore_ascii_case("Directory\\Background")
            || ty.eq_ignore_ascii_case("DesktopBackground")
        {
            return false;
        }
        if ty.eq_ignore_ascii_case("AllFilesystemObjects") {
            return self.is_filesystem;
        }
        if ty == "*" {
            return self.is_filesystem && !self.is_dir;
        }
        if ty.eq_ignore_ascii_case("Directory") || ty.eq_ignore_ascii_case("Folder") {
            return self.is_dir;
        }
        if ty.eq_ignore_ascii_case("Drive") {
            return self.is_drive;
        }
        if let Some(ext) = &self.extension {
            if ty.starts_with('.') {
                return ty.eq_ignore_ascii_case(ext);
            }
            if let Some(assoc) = ty
                .strip_prefix("SystemFileAssociations\\")
                .or_else(|| ty.strip_prefix("systemfileassociations\\"))
            {
                return assoc.eq_ignore_ascii_case(ext);
            }
        }
        false
    }
}

fn verb_matches_selection(item_types: &[String], selection: &[SelectionItemKind]) -> bool {
    !selection.is_empty()
        && selection
            .iter()
            .all(|item| item_types.iter().any(|ty| item.matches_item_type(ty)))
}

fn query_explorer_command(
    clsid: &GUID,
    package_root: Option<&Path>,
    items: &IShellItemArray,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
    seen_labels: &mut HashSet<String>,
    depth: usize,
) -> Option<ModernMenuItem> {
    let command: IExplorerCommand = unsafe {
        match CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER) {
            Ok(cmd) => cmd,
            Err(error) => {
                luciddesk_diagnostics::emit!(
                    luciddesk_diagnostics::Level::Debug,
                    "shell.modern-menu",
                    "CoCreateInstance failed for {:?}: {error}",
                    clsid
                );
                return None;
            }
        }
    };
    query_live_explorer_command(
        command,
        package_root,
        None,
        None,
        false,
        items,
        next_id,
        bindings,
        seen_labels,
        depth,
    )
}

#[allow(clippy::too_many_arguments)]
fn query_live_explorer_command(
    command: IExplorerCommand,
    package_root: Option<&Path>,
    mui_verb_fallback: Option<&str>,
    canonical_verb: Option<&str>,
    prefer_fluent_glyph: bool,
    items: &IShellItemArray,
    next_id: &mut u32,
    bindings: &mut HashMap<u32, CommandBinding>,
    seen_labels: &mut HashSet<String>,
    depth: usize,
) -> Option<ModernMenuItem> {
    if depth > MAX_SUBMENU_DEPTH {
        return None;
    }
    if let Ok(with_selection) = command.cast::<IObjectWithSelection>() {
        let _ = unsafe { with_selection.SetSelection(items) };
    }
    let mut flags = 0u32;
    let _ = unsafe { command.GetFlags(&raw mut flags) };
    if (flags & ECF_ISSEPARATOR) != 0 {
        return Some(ModernMenuItem::Separator);
    }

    let mut state = 0u32;
    let hr = unsafe { command.GetState(items.as_raw(), BOOL(1), &raw mut state) };
    if hr.is_err() || (state & ECS_HIDDEN) != 0 {
        return None;
    }
    let enabled = (state & ECS_DISABLED) == 0;
    let checked = (state & ECS_CHECKED) != 0;

    // The share handler advertises its cascade only after evaluating the
    // selection. Older Windows builds may expose just a second Share button.
    if canonical_verb == Some("Windows.Share") {
        unsafe { command.GetFlags(&raw mut flags) }.ok().ok()?;
        if flags & ECF_HASSUBCOMMANDS == 0 {
            return None;
        }
    }

    let raw_title = read_explorer_command_title(&command, items)
        .filter(|t| !t.trim().is_empty())
        .or_else(|| mui_verb_fallback.and_then(resolve_indirect_string))?;
    let resolved_title = resolve_indirect_string(&raw_title).unwrap_or(raw_title);
    let (label, trailing) = split_and_clean_label(&resolved_title);
    if label.is_empty() {
        return None;
    }

    let mut children = Vec::new();
    let has_subcommands = (flags & ECF_HASSUBCOMMANDS) != 0;
    if has_subcommands && depth < MAX_SUBMENU_DEPTH {
        if let Some(enumerator) = subcommands(&command) {
            let mut child_seen = HashSet::new();
            for _ in 0..MAX_SUBMENU_ITEMS {
                let mut child_raw: *mut c_void = std::ptr::null_mut();
                let mut fetched = 0u32;
                let next_hr = unsafe { enumerator.Next(1, &raw mut child_raw, &raw mut fetched) };
                if next_hr.is_err() || fetched == 0 || child_raw.is_null() {
                    break;
                }
                let child_cmd = unsafe { IExplorerCommand::from_raw(child_raw) };
                if let Some(child_item) = query_live_explorer_command(
                    child_cmd,
                    package_root,
                    None,
                    None,
                    false,
                    items,
                    next_id,
                    bindings,
                    &mut child_seen,
                    depth + 1,
                ) {
                    children.push(child_item);
                }
            }
            children = clean_separators(children);
        }
        // Skip submenu-only commands whose subcommand enumerator yielded zero visible items.
        if children.is_empty() {
            return None;
        }
    }

    if depth == 0 {
        let norm = normalize_menu_label(&label);
        if norm.is_empty() || !seen_labels.insert(norm) {
            return None;
        }
    }

    let icon = if prefer_fluent_glyph {
        None
    } else {
        read_explorer_command_icon(&command, items)
            .and_then(|spec| load_icon_location_bgra(&spec, package_root))
    };

    let id = alloc_id(next_id);
    if children.is_empty() {
        bindings.insert(id, CommandBinding::ExplorerCommand(command));
    }
    Some(ModernMenuItem::Command {
        id,
        label,
        enabled,
        is_default: false,
        checked,
        icon,
        canonical_verb: canonical_verb.map(str::to_owned),
        trailing,
        children,
    })
}

fn read_explorer_command_title(
    command: &IExplorerCommand,
    items: &IShellItemArray,
) -> Option<String> {
    let mut ptr = PWSTR::null();
    if unsafe { command.GetTitle(items.as_raw(), &raw mut ptr) }.is_err() || ptr.is_null() {
        return None;
    }
    let text = unsafe { ptr.to_string().ok() };
    unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
    text
}

fn read_explorer_command_icon(
    command: &IExplorerCommand,
    items: &IShellItemArray,
) -> Option<String> {
    let mut ptr = PWSTR::null();
    if unsafe { command.GetIcon(items.as_raw(), &raw mut ptr) }.is_err() || ptr.is_null() {
        return None;
    }
    let text = unsafe { ptr.to_string().ok() };
    unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
    text
}

fn discover_packaged_groups() -> Arc<[PackagedVerbGroup]> {
    let packages = enumerate_installed_packages();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (name, root, ext) in &packages {
        name.hash(&mut hasher);
        root.hash(&mut hasher);
        ext.hash(&mut hasher);
    }
    let fingerprint = hasher.finish();

    if let Ok(guard) = EXTENSION_CACHE.lock()
        && let Some(cache) = guard.as_ref()
        && cache.fingerprint == fingerprint
    {
        return Arc::clone(&cache.groups);
    }

    let mut groups = Vec::new();
    for (pkg_name, root, external_location) in packages {
        let manifest_path = root.join("AppxManifest.xml");
        let Ok(xml) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let has_explorer = xml.contains("FileExplorerContextMenus")
            || xml.contains("fileExplorerContextMenus");
        let has_cloud = xml.contains("CloudFilesContextMenus")
            || xml.contains("cloudFilesContextMenus");
        if !has_explorer && !has_cloud {
            continue;
        }

        let cleaned_xml = strip_xml_comments(&xml);
        let explorer_parsed = if has_explorer {
            parse_file_explorer_context_menus(&cleaned_xml)
        } else {
            Vec::new()
        };
        let mut by_clsid: HashMap<GUID, Vec<String>> = HashMap::new();
        let mut order = Vec::new();
        for (item_type, clsid) in explorer_parsed {
            if !is_clsid_registered(&pkg_name, &clsid) {
                continue;
            }
            if !by_clsid.contains_key(&clsid) {
                order.push(clsid);
            }
            let types = by_clsid.entry(clsid).or_default();
            if !types.iter().any(|t| t.eq_ignore_ascii_case(&item_type)) {
                types.push(item_type);
            }
        }
        let explorer_verbs: Vec<(GUID, Vec<String>)> = order
            .into_iter()
            .filter_map(|clsid| by_clsid.remove(&clsid).map(|types| (clsid, types)))
            .collect();

        let mut cloud_verbs = Vec::new();
        if has_cloud {
            for clsid in parse_cloud_files_context_menus(&cleaned_xml) {
                if is_clsid_registered(&pkg_name, &clsid) && !cloud_verbs.contains(&clsid) {
                    cloud_verbs.push(clsid);
                }
            }
        }

        if explorer_verbs.is_empty() && cloud_verbs.is_empty() {
            continue;
        }

        let (display_name, logo_rel) = parse_package_properties(&cleaned_xml);
        groups.push(PackagedVerbGroup {
            package_full_name: pkg_name,
            display_name,
            logo_rel,
            package_root: root,
            external_location,
            explorer_verbs,
            cloud_verbs,
        });
    }

    // Sort by Package DisplayName (falling back to vendor-stripped package name when
    // DisplayName is an unresolved ms-resource: URI), matching Windows 11 `LoadAppGroupMenu`.
    groups.sort_by(|a, b| {
        package_sort_key(a)
            .cmp(&package_sort_key(b))
            .then_with(|| {
                a.package_full_name
                    .to_ascii_lowercase()
                    .cmp(&b.package_full_name.to_ascii_lowercase())
            })
    });

    let groups: Arc<[_]> = groups.into();
    if let Ok(mut guard) = EXTENSION_CACHE.lock() {
        *guard = Some(ExtensionCache {
            fingerprint,
            groups: Arc::clone(&groups),
        });
    }
    groups
}

/// Sort key matching Windows 11 `LoadAppGroupMenu` ordering: prefer the package's resolved
/// `DisplayName`; when absent (e.g. unresolved `ms-resource:`), strip any vendor prefix from
/// the package name (`Microsoft.WindowsNotepad_...` -> `windowsnotepad`).
fn package_sort_key(pkg: &PackagedVerbGroup) -> String {
    if let Some(name) = pkg.display_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_ascii_lowercase();
    }
    let base = pkg
        .package_full_name
        .split('_')
        .next()
        .unwrap_or(pkg.package_full_name.as_str());
    let tail = base.rsplit('.').next().unwrap_or(base);
    tail.to_ascii_lowercase()
}

/// Parses `<*:CloudFilesContextMenus>` verb CLSIDs in manifest declaration order.
fn parse_cloud_files_context_menus(xml: &str) -> Vec<GUID> {
    const TAG_CLOUD: &str = "cloudfilescontextmenus";

    let cleaned = strip_xml_comments(xml);
    let xml = cleaned.as_str();
    let lower = xml.to_ascii_lowercase();
    let mut results = Vec::new();
    let mut cursor = 0;

    while let Some((block_start, block_end, next_cursor)) =
        find_xml_element_body(&lower, TAG_CLOUD, cursor)
    {
        let block = &xml[block_start..block_end];
        for clsid_str in extract_all_xml_attrs(block, "Clsid") {
            if let Some(guid) = parse_guid(&clsid_str) {
                results.push(guid);
            }
        }
        cursor = next_cursor;
    }
    results
}

/// Parses `<Properties><DisplayName>` and `<Properties><Logo>` from an `AppxManifest.xml`.
fn parse_package_properties(xml: &str) -> (Option<String>, Option<String>) {
    let lower = xml.to_ascii_lowercase();
    let mut display_name = None;
    let mut has_package_name = false;
    let mut logo = None;
    if let Some((props_start, props_end, _)) = find_xml_element_body(&lower, "properties", 0) {
        let props = &xml[props_start..props_end];
        let props_lower = &lower[props_start..props_end];
        if let Some((s, e, _)) = find_xml_element_body(props_lower, "displayname", 0) {
            let val = props[s..e].trim();
            has_package_name = !val.is_empty();
            if !val.is_empty() && !val.to_ascii_lowercase().starts_with("ms-resource:") {
                display_name = Some(val.to_owned());
            }
        }
        if let Some((s, e, _)) = find_xml_element_body(props_lower, "logo", 0) {
            let val = props[s..e].trim();
            if !val.is_empty() {
                logo = Some(val.to_owned());
            }
        }
    }
    // For unresolved package resources keep the package identity as the
    // sort key. A later DisplayName attribute may describe a helper app.
    if !has_package_name
        && let Some(val) = extract_all_xml_attrs(xml, "DisplayName")
            .into_iter()
            .find(|v| !v.trim().is_empty() && !v.to_ascii_lowercase().starts_with("ms-resource:"))
    {
        display_name = Some(val.trim().to_owned());
    }
    (display_name, logo)
}

/// Parses `<*:FileExplorerContextMenus>` blocks inside an `AppxManifest.xml` without external XML crates.
fn parse_file_explorer_context_menus(xml: &str) -> Vec<(String, GUID)> {
    const TAG_MENUS: &str = "fileexplorercontextmenus";
    const TAG_ITEM_TYPE: &str = "itemtype";

    let cleaned = strip_xml_comments(xml);
    let xml = cleaned.as_str();
    let mut results = Vec::new();
    let lower = xml.to_ascii_lowercase();
    let mut cursor = 0;

    while let Some((block_start, block_end, next_cursor)) =
        find_xml_element_body(&lower, TAG_MENUS, cursor)
    {
        let block = &xml[block_start..block_end];
        let block_lower = &lower[block_start..block_end];
        let mut icur = 0;

        while let Some((tag_open, body_start, body_end, next_icur)) =
            find_xml_element_with_tag(block_lower, TAG_ITEM_TYPE, icur)
        {
            let it_tag = &block[tag_open..body_start];
            let it_body = &block[body_start..body_end];
            if let Some(item_type) = extract_xml_attr(it_tag, "Type") {
                for clsid_str in extract_all_xml_attrs(it_body, "Clsid") {
                    if let Some(guid) = parse_guid(&clsid_str) {
                        results.push((item_type.clone(), guid));
                    }
                }
            }
            icur = next_icur;
        }

        cursor = next_cursor;
    }

    results
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn find_xml_element_body(lower: &str, local_name: &str, from: usize) -> Option<(usize, usize, usize)> {
    let (_, body_start, body_end, next) = find_xml_element_with_tag(lower, local_name, from)?;
    Some((body_start, body_end, next))
}

/// Finds the next `<[prefix:]local_name ...>body</[prefix:]local_name>` in lowercase XML.
/// Returns `(open_tag_start, body_start, body_end, after_close_tag)`.
fn find_xml_element_with_tag(
    lower: &str,
    local_name: &str,
    mut from: usize,
) -> Option<(usize, usize, usize, usize)> {
    let bytes = lower.as_bytes();
    while let Some(rel) = lower[from..].find(local_name) {
        let name_start = from + rel;
        let name_end = name_start + local_name.len();
        from = name_end;

        // Character right after the element name must be '>' or whitespace (not '"' or attribute text).
        let Some(&after) = bytes.get(name_end) else {
            break;
        };
        if after != b'>' && !after.is_ascii_whitespace() {
            continue;
        }
        // Preceding character must be '<' or ':' (optional XML namespace prefix).
        let Some(&before) = name_start.checked_sub(1).and_then(|i| bytes.get(i)) else {
            continue;
        };
        if before != b'<' && before != b':' {
            continue;
        }
        let Some(tag_open) = lower[..name_start].rfind('<') else {
            continue;
        };
        // Reject closing tags `</...>` or text containing `"`/`=`/`>` between `<` and element name.
        if bytes.get(tag_open + 1) == Some(&b'/') {
            continue;
        }
        let prefix = &lower[tag_open + 1..name_start];
        if !prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'-')
        {
            continue;
        }
        let Some(open_end_rel) = lower[name_end..].find('>') else {
            break;
        };
        let open_end = name_end + open_end_rel;
        // Skip self-closing tags `<.../>`.
        if bytes.get(open_end.saturating_sub(1)) == Some(&b'/') {
            from = open_end + 1;
            continue;
        }
        let body_start = open_end + 1;

        // Find matching closing tag `</[prefix:]local_name>`.
        let mut close_search = body_start;
        while let Some(c_rel) = lower[close_search..].find(local_name) {
            let c_start = close_search + c_rel;
            let c_end = c_start + local_name.len();
            close_search = c_end;
            let Some(c_open) = lower[..c_start].rfind("</") else {
                continue;
            };
            let c_prefix = &lower[c_open + 2..c_start];
            if !c_prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'-')
            {
                continue;
            }
            if let Some(c_gt_rel) = lower[c_end..].find('>') {
                let tail = &lower[c_end..c_end + c_gt_rel];
                if tail.bytes().all(|b| b.is_ascii_whitespace()) {
                    return Some((tag_open, body_start, c_open, c_end + c_gt_rel + 1));
                }
            }
        }
    }
    None
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    extract_all_xml_attrs(tag, attr).into_iter().next()
}

fn extract_all_xml_attrs(fragment: &str, attr: &str) -> Vec<String> {
    let mut values = Vec::new();
    let lower = fragment.to_ascii_lowercase();
    let needle = format!("{}=", attr.to_ascii_lowercase());
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&needle) {
        let start = pos + rel;
        // Ensure word boundary before attribute name
        if start > 0 {
            let prev = fragment.as_bytes()[start - 1];
            if !prev.is_ascii_whitespace() && prev != b'<' {
                pos = start + needle.len();
                continue;
            }
        }
        let after_eq = start + needle.len();
        let bytes = fragment.as_bytes();
        let Some(&quote) = bytes.get(after_eq) else {
            break;
        };
        if quote != b'"' && quote != b'\'' {
            pos = after_eq;
            continue;
        }
        let val_start = after_eq + 1;
        let Some(end_rel) = fragment[val_start..].find(quote as char) else {
            break;
        };
        values.push(fragment[val_start..val_start + end_rel].to_owned());
        pos = val_start + end_rel + 1;
    }
    values
}

fn parse_guid(text: &str) -> Option<GUID> {
    let trimmed = text.trim().trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5 {
        return None;
    }
    let d1 = u32::from_str_radix(parts[0], 16).ok()?;
    let d2 = u16::from_str_radix(parts[1], 16).ok()?;
    let d3 = u16::from_str_radix(parts[2], 16).ok()?;
    if parts[3].len() != 4 || parts[4].len() != 12 {
        return None;
    }
    let mut d4 = [0u8; 8];
    d4[0] = u8::from_str_radix(&parts[3][0..2], 16).ok()?;
    d4[1] = u8::from_str_radix(&parts[3][2..4], 16).ok()?;
    for i in 0..6 {
        d4[2 + i] = u8::from_str_radix(&parts[4][i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(GUID::from_values(d1, d2, d3, d4))
}

fn format_guid_braced(guid: &GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7],
    )
}

// ============================================================================
// Lightweight Win32 Registry Helpers (Zero extra Cargo dependencies)
// ============================================================================

type HKEY = *mut c_void;

const HKEY_CLASSES_ROOT: HKEY = 0x8000_0000usize as HKEY;
const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002usize as HKEY;
const KEY_READ: u32 = 0x0002_0019;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;
const ERROR_SUCCESS: u32 = 0;

windows_core::link!("advapi32.dll" "system" fn RegOpenKeyExW(
    hkey: HKEY,
    subkey: PCWSTR,
    options: u32,
    sam: u32,
    result: *mut HKEY,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegEnumKeyExW(
    hkey: HKEY,
    index: u32,
    name: PWSTR,
    name_len: *mut u32,
    reserved: *mut u32,
    class: PWSTR,
    class_len: *mut u32,
    last_write: *mut c_void,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegEnumValueW(
    hkey: HKEY,
    index: u32,
    value_name: PWSTR,
    value_name_len: *mut u32,
    reserved: *mut u32,
    ty: *mut u32,
    data: *mut u8,
    data_len: *mut u32,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegQueryValueExW(
    hkey: HKEY,
    value_name: PCWSTR,
    reserved: *mut u32,
    ty: *mut u32,
    data: *mut u8,
    data_len: *mut u32,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegCloseKey(hkey: HKEY) -> u32);

struct RegKey(HKEY);
impl Drop for RegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn reg_open(root: HKEY, subkey: &str) -> Option<RegKey> {
    let wide = HSTRING::from(subkey);
    let mut handle = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), 0, KEY_READ, &raw mut handle) };
    (status == ERROR_SUCCESS && !handle.is_null()).then_some(RegKey(handle))
}

fn reg_enum_subkeys(key: &RegKey) -> Vec<String> {
    let mut names = Vec::new();
    let mut index = 0u32;
    let mut buf = [0u16; 512];
    loop {
        let mut len = buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                PWSTR(buf.as_mut_ptr()),
                &raw mut len,
                std::ptr::null_mut(),
                PWSTR::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
        index += 1;
    }
    names
}

fn reg_read_string(key: &RegKey, value_name: &str) -> Option<String> {
    let wide = HSTRING::from(value_name);
    let mut ty = 0u32;
    let mut bytes = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide.as_ptr()),
            std::ptr::null_mut(),
            &raw mut ty,
            std::ptr::null_mut(),
            &raw mut bytes,
        )
    };
    if status != ERROR_SUCCESS || (ty != REG_SZ && ty != REG_EXPAND_SZ) || bytes < 2 {
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide.as_ptr()),
            std::ptr::null_mut(),
            &raw mut ty,
            buf.as_mut_ptr().cast(),
            &raw mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let count = (bytes as usize / 2).min(buf.len());
    let end = buf[..count]
        .iter()
        .position(|&u| u == 0)
        .unwrap_or(count);
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn reg_read_dword(key: &RegKey, value_name: &str) -> Option<u32> {
    let wide = HSTRING::from(value_name);
    let mut ty = 0u32;
    let mut val = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide.as_ptr()),
            std::ptr::null_mut(),
            &raw mut ty,
            (&raw mut val).cast(),
            &raw mut bytes,
        )
    };
    (status == ERROR_SUCCESS && ty == REG_DWORD && bytes == size_of::<u32>() as u32).then_some(val)
}

fn reg_enum_string_values(key: &RegKey) -> Vec<String> {
    let mut values = Vec::new();
    let mut index = 0u32;
    let mut name_buf = [0u16; 256];
    let mut data_buf = [0u16; 512];
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut ty = 0u32;
        let mut data_bytes = (data_buf.len() * size_of::<u16>()) as u32;
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &raw mut name_len,
                std::ptr::null_mut(),
                &raw mut ty,
                data_buf.as_mut_ptr().cast(),
                &raw mut data_bytes,
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        if (ty == REG_SZ || ty == REG_EXPAND_SZ) && data_bytes >= 2 {
            let count = (data_bytes as usize / 2).min(data_buf.len());
            let end = data_buf[..count]
                .iter()
                .position(|&u| u == 0)
                .unwrap_or(count);
            if end > 0 {
                values.push(String::from_utf16_lossy(&data_buf[..end]));
            }
        }
        index += 1;
    }
    values
}

fn enumerate_external_locations() -> HashMap<u32, PathBuf> {
    let mut map = HashMap::new();
    let Some(root) = reg_open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\StateRepository\Cache\PackageExternalLocation\Data",
    ) else {
        return map;
    };
    for sub in reg_enum_subkeys(&root) {
        if let Some(sk) = reg_open(root.0, &sub)
            && let Some(pkg_id) = reg_read_dword(&sk, "Package")
            && let Some(path) = reg_read_string(&sk, "Path")
            && !path.is_empty()
        {
            map.insert(pkg_id, PathBuf::from(path));
        }
    }
    map
}

fn enumerate_sync_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let Some(mgr) = reg_open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager",
    ) else {
        return roots;
    };
    for provider in reg_enum_subkeys(&mgr) {
        let user_roots = format!("{provider}\\UserSyncRoots");
        if let Some(sk) = reg_open(mgr.0, &user_roots) {
            for val in reg_enum_string_values(&sk) {
                let p = PathBuf::from(val);
                if !roots.contains(&p) {
                    roots.push(p);
                }
            }
        }
    }
    roots
}

fn enumerate_installed_packages() -> Vec<(String, PathBuf, Option<PathBuf>)> {
    let external_locations = enumerate_external_locations();
    let mut seen: HashMap<String, (PathBuf, Option<PathBuf>)> = HashMap::new();

    // Primary: StateRepository Package Cache (includes BOTH full MSIX and Sparse packages
    // such as VS Code, PowerToys, Bandizip, OneDrive, Notepad, Terminal, NanaZip, Paint, etc.)
    if let Some(root) = reg_open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\StateRepository\Cache\Package\Data",
    ) {
        for sub in reg_enum_subkeys(&root) {
            if let Some(sk) = reg_open(root.0, &sub)
                && let Some(full_name) = reg_read_string(&sk, "PackageFullName")
                && let Some(location) = reg_read_string(&sk, "InstalledLocation")
                && !location.is_empty()
            {
                let ext = u32::from_str_radix(&sub, 16)
                    .ok()
                    .and_then(|id| external_locations.get(&id).cloned());
                seen.entry(full_name)
                    .or_insert_with(|| (PathBuf::from(location), ext));
            }
        }
    }

    // Secondary: Per-user AppModel Repository (merges any user-only registrations)
    if let Some(root) = reg_open(
        HKEY_CURRENT_USER,
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    ) {
        for pkg_name in reg_enum_subkeys(&root) {
            if let Some(sk) = reg_open(root.0, &pkg_name)
                && let Some(location) = reg_read_string(&sk, "PackageRootFolder")
                && !location.is_empty()
            {
                seen.entry(pkg_name)
                    .or_insert_with(|| (PathBuf::from(location), None));
            }
        }
    }

    let mut list: Vec<_> = seen
        .into_iter()
        .map(|(name, (root, ext))| (name, root, ext))
        .collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

fn is_clsid_registered(package_full_name: &str, clsid: &GUID) -> bool {
    let braced = format_guid_braced(clsid);
    let pkg_class = format!("PackagedCom\\Package\\{package_full_name}\\Class\\{braced}");
    if reg_open(HKEY_CLASSES_ROOT, &pkg_class).is_some() {
        return true;
    }
    let class_index = format!("PackagedCom\\ClassIndex\\{braced}");
    if reg_open(HKEY_CLASSES_ROOT, &class_index).is_some() {
        return true;
    }
    let classic = format!("CLSID\\{braced}");
    reg_open(HKEY_CLASSES_ROOT, &classic).is_some()
}

fn command_store_key(name: &str) -> Option<RegKey> {
    let path = format!(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\{name}"
    );
    reg_open(HKEY_LOCAL_MACHINE, &path)
}

struct CommandStoreEntry {
    clsid: GUID,
    mui_verb: Option<String>,
}

// Only one startup snapshot. The first session adopts the same expiry times.
static WARM_COMMANDS: Mutex<Option<CommandStore>> = Mutex::new(None);

// Only static command names enter the session cache. Rebuild COM objects,
// selection state and submenus on every open. Never cache failed lookups.
#[derive(Default)]
struct CommandStore {
    handlers: HashMap<&'static str, (Instant, CommandStoreEntry)>,
}

impl CommandStore {
    fn offer(self) {
        if let Ok(mut cache) = WARM_COMMANDS.lock() {
            *cache = Some(self);
        }
    }

    fn handler(&mut self, name: &'static str) -> Option<&CommandStoreEntry> {
        use std::collections::hash_map::Entry;
        let value = match self.handlers.entry(name) {
            Entry::Occupied(slot) if slot.get().0.elapsed() < Duration::from_secs(5) => {
                slot.into_mut()
            }
            slot => {
                let key = command_store_key(name)?;
                let clsid = parse_guid(&reg_read_string(&key, "ExplorerCommandHandler")?)?;
                let mui_verb = reg_read_string(&key, "MUIVerb");
                let entry = CommandStoreEntry { clsid, mui_verb };
                slot.insert_entry((Instant::now(), entry)).into_mut()
            }
        };
        Some(&value.1)
    }
}

windows_core::link!("shlwapi.dll" "system" fn SHLoadIndirectString(
    psz_source: PCWSTR,
    psz_out_buf: PWSTR,
    cch_out_buf: u32,
    ppv_reserved: *mut *mut c_void,
) -> HRESULT);

fn resolve_indirect_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.starts_with('@') {
        return Some(trimmed.to_owned());
    }
    let source = HSTRING::from(trimmed);
    let mut buf = [0u16; 256];
    let hr = unsafe {
        SHLoadIndirectString(
            PCWSTR(source.as_ptr()),
            PWSTR(buf.as_mut_ptr()),
            buf.len() as u32,
            std::ptr::null_mut(),
        )
    };
    if hr.is_err() {
        return None;
    }
    let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
    (end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

/// Use a source large enough for a 16 DIP slot on high-DPI monitors.
fn extract_item_icon(identity: &ShellIdentity) -> Option<MenuBitmap> {
    unsafe {
        let item = shell_item(identity).ok()?;
        let pidl = SHGetIDListFromObject(&item).ok()?;
        // Request the item's base system image list index WITHOUT link overlay
        // so `.lnk` shortcuts show the clean app icon without the shortcut arrow.
        let mut sfi = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(pidl.cast()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&raw mut sfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        );
        if !sfi.hIcon.is_invalid() {
            let _ = DestroyIcon(sfi.hIcon);
        }
        if ok != 0
            && let Ok(list) = SHGetImageList::<IImageList>(SHIL_LARGE.cast_signed())
            && let Ok(icon) = list.GetIcon(sfi.iIcon, 0)
        {
            CoTaskMemFree(Some(pidl.cast()));
            let bitmap = hicon_to_bgra(icon);
            let _ = DestroyIcon(icon);
            if bitmap.is_some() {
                return bitmap;
            }
            return None;
        }
        // Fallback when SHGetImageList is unavailable.
        let mut sfi_icon = SHFILEINFOW::default();
        let flags: SHGFI_FLAGS = SHGFI_PIDL | SHGFI_ICON | SHGFI_SMALLICON;
        let ok = SHGetFileInfoW(
            PCWSTR(pidl.cast()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&raw mut sfi_icon),
            size_of::<SHFILEINFOW>() as u32,
            flags,
        );
        CoTaskMemFree(Some(pidl.cast()));
        if ok == 0 || sfi_icon.hIcon.is_invalid() {
            return None;
        }
        let bitmap = hicon_to_bgra(sfi_icon.hIcon);
        let _ = DestroyIcon(sfi_icon.hIcon);
        bitmap
    }
}

/// Extracts Windows' real colored UAC shield icon (`SIID_SHIELD`) for `Run as administrator`.
fn extract_uac_shield_icon() -> Option<MenuBitmap> {
    unsafe {
        let mut info = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        if SHGetStockIconInfo(SIID_SHIELD, SHGSI_ICON_FLAG | SHGSI_SMALLICON_FLAG, &raw mut info)
            .is_err()
            || info.hIcon.is_invalid()
        {
            return None;
        }
        let bitmap = hicon_to_bgra(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        bitmap
    }
}

// ============================================================================
// HBITMAP & Icon Resource Extraction to Premultiplied BGRA32
// ============================================================================

windows_core::link!("gdi32.dll" "system" fn GetDIBits(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    hbm: HBITMAP,
    start: u32,
    lines: u32,
    bits: *mut c_void,
    bmi: *mut windows_sys::Win32::Graphics::Gdi::BITMAPINFO,
    usage: u32,
) -> i32);

const DIB_RGB_COLORS: u32 = 0;

pub(crate) fn extract_hbitmap_bgra(hbmp: HBITMAP) -> Option<MenuBitmap> {
    // Reject NULL and Win32 sentinel handles (HBMMENU_CALLBACK = -1, HBMMENU_SYSTEM = 1, etc.)
    let raw = hbmp.0 as isize;
    if raw <= 12 {
        return None;
    }
    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(hbmp.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bm).cast()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 256 || bm.bmHeight > 256 {
        return None;
    }
    let width = bm.bmWidth as u32;
    let height = bm.bmHeight as u32;
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.0.is_null() {
        return None;
    }
    let mut bmi = windows_sys::Win32::Graphics::Gdi::BITMAPINFO::top_down_rgb32(
        bm.bmWidth,
        bm.bmHeight,
    );
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        GetDIBits(
            hdc,
            hbmp,
            0,
            height,
            bgra.as_mut_ptr().cast(),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    unsafe {
        let _ = DeleteDC(hdc);
    }
    if lines == 0 {
        return None;
    }

    normalize_bgra_alpha(&mut bgra, bm.bmBitsPixel < 32);
    Some(MenuBitmap {
        width,
        height,
        bgra,
    })
}

fn normalize_bgra_alpha(bgra: &mut [u8], force_opaque: bool) {
    let any_alpha = !force_opaque && bgra.chunks_exact(4).any(|p| p[3] != 0);
    if !any_alpha {
        for p in bgra.chunks_exact_mut(4) {
            p[3] = 255;
        }
        return;
    }
    let needs_premultiply = bgra
        .chunks_exact(4)
        .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
    if needs_premultiply {
        for p in bgra.chunks_exact_mut(4) {
            let a = u16::from(p[3]);
            p[0] = ((u16::from(p[0]) * a + 127) / 255) as u8;
            p[1] = ((u16::from(p[1]) * a + 127) / 255) as u8;
            p[2] = ((u16::from(p[2]) * a + 127) / 255) as u8;
        }
    }
}

// Only cache decoded pixels from an extension's own installation. GetIcon
// still runs for each selection. A different path, resource index or file
// stamp misses the cache. The apartment drops the entire cache when it exits.
const PACKAGE_ICON_LIMIT: usize = 32;
type IconKey = (PathBuf, Option<i32>, std::time::SystemTime);
thread_local! {
    static PACKAGE_ICONS: std::cell::RefCell<std::collections::VecDeque<(IconKey, MenuBitmap)>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

fn package_icon(key: IconKey, decode: impl FnOnce() -> Option<MenuBitmap>) -> Option<MenuBitmap> {
    if let Some(hit) = PACKAGE_ICONS.with_borrow(|icons| {
        icons.iter().find(|(old, _)| *old == key).map(|(_, bitmap)| bitmap.clone())
    }) {
        return Some(hit);
    }
    // Never hold the cache borrow across a Shell call. Limit the payload to
    // 128 KiB even if an icon provider ignores the requested size.
    let bitmap = decode()?;
    if bitmap.bgra.len() <= 32 * 32 * 4 {
        PACKAGE_ICONS.with_borrow_mut(|icons| {
            if icons.len() == PACKAGE_ICON_LIMIT {
                icons.pop_front();
            }
            icons.push_back((key, bitmap.clone()));
        });
    }
    Some(bitmap)
}

fn load_icon_location_bgra(spec: &str, package_root: Option<&Path>) -> Option<MenuBitmap> {
    let resource;
    let spec = if spec.trim().starts_with("@{") {
        resource = resolve_indirect_string(spec)?;
        resource.as_str()
    } else {
        spec
    };
    // Unpackaged share providers return file://C:\... or file:///C:/...
    let spec = spec.strip_prefix("file:///").or_else(|| spec.strip_prefix("file://")).unwrap_or(spec);
    let cleaned = spec.trim().trim_start_matches('@').trim();
    if cleaned.is_empty() || cleaned.to_ascii_lowercase().starts_with("ms-resource:") {
        return None;
    }
    let (raw_path, index) = split_icon_spec(cleaned);
    let normalized = raw_path.replace('/', "\\");
    let path_obj = Path::new(&normalized);
    let resolved: PathBuf = if path_obj.is_absolute() {
        path_obj.to_path_buf()
    } else if let Some(root) = package_root {
        let candidate = root.join(path_obj);
        if candidate.exists() {
            candidate
        } else {
            PathBuf::from(&normalized)
        }
    } else {
        PathBuf::from(&normalized)
    };

    if package_root.is_some_and(|root| resolved.starts_with(root))
        && !resolved.components().any(|part| part == std::path::Component::ParentDir)
        && let Ok(modified) = resolved.metadata().and_then(|meta| meta.modified())
    {
        return package_icon((resolved.clone(), index, modified), || decode_icon(&resolved, index));
    }
    decode_icon(&resolved, index)
}

fn decode_icon(resolved: &Path, index: Option<i32>) -> Option<MenuBitmap> {
    // Direct image files (.png, .bmp, .jpg, .jpeg) without resource index -> decode via WIC
    if index.is_none()
        && let Some(ext) = resolved.extension().and_then(|e| e.to_str())
        && matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "bmp" | "jpg" | "jpeg"
        )
        && let Some(bitmap) = load_image_file_bgra(resolved)
    {
        return Some(bitmap);
    }

    let wide: Vec<u16> = resolved
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut hicon = HICON::default();
    let hr = unsafe {
        SHDefExtractIconW(
            PCWSTR(wide.as_ptr()),
            index.unwrap_or(0),
            0,
            Some(&raw mut hicon),
            None,
            32,
        )
    };
    if hr.is_err() || hicon.is_invalid() {
        return None;
    }
    let bitmap = hicon_to_bgra(hicon);
    unsafe {
        let _ = DestroyIcon(hicon);
    }
    bitmap
}

fn split_icon_spec(spec: &str) -> (&str, Option<i32>) {
    if let Some((left, right)) = spec.rsplit_once(',')
        && let Ok(index) = right.trim().parse::<i32>()
    {
        return (left.trim().trim_matches('"'), Some(index));
    }
    (spec.trim().trim_matches('"'), None)
}

fn hicon_to_bgra(icon: HICON) -> Option<MenuBitmap> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bitmap = factory.CreateBitmapFromHICON(icon).ok()?;
        wic_source_to_bgra(&factory, &bitmap.cast().ok()?)
    }
}

fn load_image_file_bgra(path: &Path) -> Option<MenuBitmap> {
    const GENERIC_READ_ACCESS: u32 = 0x8000_0000;
    let wide = HSTRING::from(path.as_os_str());
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS(GENERIC_READ_ACCESS),
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        wic_source_to_bgra(&factory, &frame.cast().ok()?)
    }
}

fn wic_source_to_bgra(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> Option<MenuBitmap> {
    unsafe {
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut width, mut height) = (0u32, 0u32);
        converter.GetSize(&raw mut width, &raw mut height).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let max_dim = 32u32;
        let final_source: IWICBitmapSource = if width > max_dim || height > max_dim {
            let edge = width.max(height);
            width = ((u64::from(width) * u64::from(max_dim) + u64::from(edge) / 2)
                / u64::from(edge))
            .max(1) as u32;
            height = ((u64::from(height) * u64::from(max_dim) + u64::from(edge) / 2)
                / u64::from(edge))
            .max(1) as u32;
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&converter, width, height, WICBitmapInterpolationModeFant)
                .ok()?;
            scaler.cast().ok()?
        } else {
            converter.cast().ok()?
        };
        let stride = width.checked_mul(4)?;
        let size = stride.checked_mul(height)? as usize;
        let mut bgra = vec![0u8; size];
        final_source
            .CopyPixels(std::ptr::null(), stride, &mut bgra)
            .ok()?;
        Some(MenuBitmap {
            width,
            height,
            bgra,
        })
    }
}

// ============================================================================
// Built-in Copy as Path (Win11 Quoted Path Format)
// ============================================================================

fn format_copy_as_path(selected: &[ShellIdentity]) -> String {
    selected
        .iter()
        .filter_map(ShellIdentity::file_system_path)
        .map(|p| format!("\"{}\"", p.to_string_lossy()))
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn copy_paths_to_clipboard(owner: HWND, selected: &[ShellIdentity]) -> Result<()> {
    use windows::Win32::{
        Foundation::HANDLE,
        System::DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
        },
        System::Ole::CF_UNICODETEXT,
    };
    let text = format_copy_as_path(selected);
    if text.is_empty() {
        return Ok(());
    }
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * size_of::<u16>();
    unsafe {
        OpenClipboard(Some(owner))?;
        let copy_result = (|| -> Result<()> {
            EmptyClipboard()?;
            let mem: HGLOBAL = windows::checked::movable_global_alloc(bytes)?;
            let ptr = GlobalLock(mem).cast::<u16>();
            if ptr.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(mem);
            let handle = SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(mem.0)))?;
            if handle.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        copy_result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn test_options() -> ModernMenuOptions<'static> {
        ModernMenuOptions {
            cut_label: "Cut",
            copy_label: "Copy",
            rename_label: "Rename",
            share_label: "Share",
            delete_label: "Delete",
            open_location_label: "Open file location",
            copy_as_path_label: "Copy as path",
            show_more_options_label: "Show more options",
            allow_rename: true,
            include_open_location: true,
            include_copy_as_path: true,
        }
    }

    #[test]
    fn clean_label_strips_mnemonics_and_splits_shortcuts() {
        assert_eq!(
            split_and_clean_label("&Open\tEnter"),
            ("Open".to_owned(), "Enter".to_owned())
        );
        assert_eq!(
            split_and_clean_label("打开(&O)"),
            ("打开".to_owned(), String::new())
        );
        assert_eq!(
            split_and_clean_label("R&&D Tools (&T)"),
            ("R&D Tools".to_owned(), String::new())
        );
        assert_eq!(
            split_and_clean_label("Open (x64)"),
            ("Open (x64)".to_owned(), String::new())
        );
    }

    #[test]
    fn manifest_parser_extracts_item_types_and_clsids() {
        let xml = r#"
        <Package>
          <Applications>
            <Application>
              <Extensions>
                <desktop4:Extension Category="windows.fileExplorerContextMenus">
                  <desktop4:FileExplorerContextMenus>
                    <desktop4:ItemType Type="*">
                      <desktop4:Verb Id="OpenInNotepad" Clsid="CA6CC9F1-867A-481E-951E-A28C5E4F01EA"/>
                    </desktop4:ItemType>
                    <desktop5:ItemType Type="Directory">
                      <desktop5:Verb Id="OpenTerminalHere" Clsid="9f156763-7844-4dc4-b2b1-901f640f5155" />
                    </desktop5:ItemType>
                  </desktop4:FileExplorerContextMenus>
                </desktop4:Extension>
              </Extensions>
            </Application>
          </Applications>
        </Package>
        "#;
        let parsed = parse_file_explorer_context_menus(xml);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "*");
        assert_eq!(
            format_guid_braced(&parsed[0].1),
            "{CA6CC9F1-867A-481E-951E-A28C5E4F01EA}"
        );
        assert_eq!(parsed[1].0, "Directory");
        assert_eq!(
            format_guid_braced(&parsed[1].1),
            "{9F156763-7844-4DC4-B2B1-901F640F5155}"
        );
    }

    #[test]
    fn mixed_fast_query_requires_known_types_and_a_common_parent() {
        let path = |s: &str| ShellIdentity::FileSystem {
            path: s.into(), file_id: None, volume_id: None,
        };
        let folder = SelectionItemKind {
            is_filesystem: true, is_file: false, is_dir: true, is_drive: false, extension: None,
        };
        let file = |ext: &str| SelectionItemKind {
            is_dir: false, is_file: true, extension: Some(ext.to_owned()), ..folder.clone()
        };
        let mut selected = [path(r"C:\one\a.txt"), path(r"C:\one\dir")];
        assert!(document_candidates(&selected, true));
        assert!(document_kinds(&[file(".txt"), folder.clone()]));
        assert!(!document_kinds(&[file(".txt"), file("")]));
        assert!(!document_kinds(&[file(".txt"), file(".lnk")]));
        for ext in [".txt", ".png", ".lnk"] {
            assert!(can_split_selection(&selected, &[file(ext), folder.clone()], true));
        }
        for ext in [".exe", ".zip", ".iso"] {
            assert!(!can_split_selection(&selected, &[file(ext), folder.clone()], true));
        }
        selected.reverse();
        let kinds = [folder.clone(), file(".txt")];
        assert!(can_split_selection(&selected, &kinds, true));
        assert!(!document_candidates(&selected, true));
        assert!(!document_kinds(&kinds));
        assert!(!can_split_selection(&selected, &kinds, false));
        selected[0] = path(r"C:\two\dir");
        assert!(!can_split_selection(&selected, &kinds, true));
        selected[0] = path(r"C:\");
        let drive = SelectionItemKind { is_drive: true, ..folder.clone() };
        assert!(!can_split_selection(&selected, &[drive, file(".txt")], true));
        selected[0] = ShellIdentity::Namespace { parsing_name: "shell:Desktop".into() };
        let namespace = SelectionItemKind::from_identity(&selected[0]);
        assert!(!can_split_selection(&selected, &[namespace, file(".txt")], true));
    }

    #[test]
    fn selection_matching_respects_files_directories_extensions_and_background_exclusion() {
        let file = SelectionItemKind {
            is_filesystem: true,
            is_file: true,
            is_dir: false,
            is_drive: false,
            extension: Some(".png".to_owned()),
        };
        let dir = SelectionItemKind {
            is_filesystem: true,
            is_file: false,
            is_dir: true,
            is_drive: false,
            extension: None,
        };
        assert!(verb_matches_selection(&["*".to_owned()], &[file.clone()]));
        assert!(!verb_matches_selection(&["*".to_owned()], &[dir.clone()]));
        assert!(verb_matches_selection(&["Directory".to_owned()], &[dir.clone()]));
        assert!(!verb_matches_selection(
            &["Directory\\Background".to_owned()],
            &[dir.clone()]
        ));
        assert!(verb_matches_selection(&[".PNG".to_owned()], &[file.clone()]));
        assert!(verb_matches_selection(
            &["*".to_owned(), "Directory".to_owned()],
            &[file, dir]
        ));
    }

    fn command_rows(verbs: &[&str]) -> Vec<RawMenuItem> {
        verbs.iter().enumerate().map(|(index, verb)| RawMenuItem {
            position: index as u32,
            offset: Some(MenuOffset::Selection(index)),
            label: (*verb).into(),
            shortcut: String::new(),
            verb: Some((*verb).into()),
            enabled: true,
            is_default: false,
            checked: false,
            bitmap: None,
            submenu: HMENU::default(),
            children: Vec::new(),
        }).collect()
    }

    #[test]
    fn package_icons_are_bounded_and_revalidate_the_resource() {
        use std::time::SystemTime;
        PACKAGE_ICONS.with_borrow_mut(std::collections::VecDeque::clear);
        let key = |id, age| (PathBuf::from("commands.dll"), Some(id), SystemTime::UNIX_EPOCH + Duration::from_secs(age));
        let icon = MenuBitmap { width: 1, height: 1, bgra: vec![32, 64, 128, 255] };
        assert!(package_icon(key(0, 0), || None).is_none());
        assert_eq!(package_icon(key(0, 0), || Some(icon.clone())), Some(icon.clone()));
        assert_eq!(package_icon(key(0, 0), || panic!("should be cached")), Some(icon.clone()));
        assert!(package_icon(key(0, 1), || None).is_none());
        assert!(package_icon(key(1, 0), || None).is_none());
        for i in 1..=PACKAGE_ICON_LIMIT {
            package_icon(key(i32::try_from(i).unwrap(), 0), || Some(icon.clone())).unwrap();
        }
        assert_eq!(PACKAGE_ICONS.with_borrow(std::collections::VecDeque::len), PACKAGE_ICON_LIMIT);
        assert!(package_icon(key(0, 0), || None).is_none());
        let large = MenuBitmap { width: 64, height: 64, bgra: vec![0; 64 * 64 * 4] };
        assert!(package_icon(key(0, 0), || Some(large)).is_some());
        assert!(package_icon(key(0, 0), || None).is_none());
        PACKAGE_ICONS.with_borrow_mut(std::collections::VecDeque::clear);
    }

    #[test]
    fn command_store_retries_missing_and_expired_registrations() {
        const MISSING: &str = "LucidDesk.Test.MissingCommandStoreEntry";
        let mut store = CommandStore::default();
        assert!(store.handler(MISSING).is_none());
        assert!(store.handlers.is_empty());

        let entry = CommandStoreEntry {
            clsid: GUID::from_u128(1),
            mui_verb: Some("localized".into()),
        };
        store.handlers.insert(MISSING, (Instant::now(), entry));
        assert_eq!(store.handler(MISSING).unwrap().mui_verb.as_deref(), Some("localized"));
        store.handlers.get_mut(MISSING).unwrap().0 -= Duration::from_secs(6);
        assert!(store.handler(MISSING).is_none());
        assert!(initialized_share_command(&mut store, MISSING).is_none());
    }

    #[test]
    fn file_favorite_verbs_keep_the_shell_label_state_and_command_owner() {
        let mut rows = command_rows(&["open", "PinToHomeFile"]);
        rows[1].label = "添加到收藏夹".into();
        rows[1].enabled = false;
        let mut group = Vec::new();
        let mut bindings = HashMap::new();
        let mut next_id = 1;
        let mut seen = HashSet::new();
        let mut offsets = HashSet::new();
        assert!(push_verb_item(
            &mut group, &rows, HOME_VERBS, None, &mut next_id, &mut bindings,
            &mut seen, &mut offsets,
        ));
        let ModernMenuItem::Command { id, label, enabled, .. } = &group[0] else {
            panic!("expected a file favorite command");
        };
        assert_eq!(label, "添加到收藏夹");
        assert!(!*enabled);
        assert!(matches!(
            bindings.get(id),
            Some(CommandBinding::ContextMenu {
                offset: MenuOffset::Selection(1),
                verb: Some(verb),
            }) if verb == "PinToHomeFile"
        ));
        assert!(offsets.contains(&MenuOffset::Selection(1)));
        assert!(find_raw_by_verb(&command_rows(&["UnpinFromHomeFile"]), HOME_VERBS).is_some());
    }

    #[test]
    fn compression_fallback_excludes_extract_commands() {
        let rows = command_rows(&[
            "Windows.CompressedFolder.ExtractAll", "Windows.CompressTo",
            "windows.compressedfolder.compressto", "Compress",
        ]);
        assert!(!matches_verb(&rows[0], COMPRESSION_VERBS));
        assert!(rows[1..].iter().all(|row| matches_verb(row, COMPRESSION_VERBS)));
    }

    #[test]
    fn default_handlers_are_limited_to_document_selections() {
        let file = |ext: &str| SelectionItemKind {
            is_filesystem: true, is_file: true, is_dir: false, is_drive: false,
            extension: Some(ext.into()),
        };
        assert!([file(".txt"), file(".png")].iter().all(supports_document_query));
        let path = |name: &str| ShellIdentity::FileSystem {
            path: name.into(), file_id: None, volume_id: None,
        };
        assert!(document_candidates(&[path("a.TXT"), path("b.md")], true));
        assert!(!document_candidates(&[path("a.txt")], false));
        assert!(!document_candidates(&[path("a.png")], true));
        assert!(!document_candidates(&[path("a.txt"), path("b.jpg")], true));
        assert!(!document_candidates(&[ShellIdentity::Namespace { parsing_name: "a.txt".into() }], true));
        assert!(!document_candidates(&[], true));
        for ext in [".zip", ".7z", ".iso", ".lnk", ".exe", ".unknown"] {
            assert!(![file(".txt"), file(ext)].iter().all(supports_document_query));
            assert!(!document_candidates(&[path(&format!("a{ext}"))], true));
        }
    }

    #[test]
    fn document_query_requires_localized_commands_and_preserves_special_verbs() {
        let mut rows = command_rows(&["open", "edit", "print"]);
        let operations = command_rows(&["open", "edit", "print", "cut", "properties"]);
        assert!(document_verbs_complete(&rows, &operations, false));
        rows[1].enabled = false;
        assert!(!document_verbs_complete(&rows, &operations, false));
        rows[1].enabled = true;
        rows[2].label.clear();
        assert!(!document_verbs_complete(&rows, &operations, false));
        rows.pop();
        assert!(!document_verbs_complete(&rows, &operations, false));
        assert!(document_verbs_complete(&rows, &operations, true));
        for special in ["runas", "extract", "opencontaining", "pintostartscreen", "mount"] {
            assert!(!document_verbs_complete(&rows, &command_rows(&["open", special]), false));
        }
    }

    #[test]
    fn file_menu_keeps_command_owners_and_disabled_state_for_multi_selection() {
        let mut operations = command_rows(&["properties", "delete", "cut", "copy"]);
        operations[1].enabled = false;
        let rows = merge_file_operations(command_rows(&["open"]), operations, false).unwrap();
        assert_eq!(rows[0].offset, Some(MenuOffset::Selection(0)));
        let properties = find_raw_by_verb(&rows, &["properties"]).unwrap();
        assert_eq!(properties.offset, Some(MenuOffset::FileOperation(0)));
        assert!(!find_raw_by_verb(&rows, &["delete"]).unwrap().enabled);
        assert!(find_raw_by_verb(&rows, &["rename"]).is_none());
    }

    #[test]
    fn file_menu_requires_complete_unambiguous_operations() {
        let verbs = || command_rows(&["open", "openas"]);
        let ops = || command_rows(&["cut", "copy", "delete", "properties"]);
        assert!(merge_file_operations(verbs(), ops(), true).is_none());
        assert!(merge_file_operations(command_rows(&["copy"]), ops(), false).is_none());
        let mut missing_offset = ops();
        missing_offset[0].offset = None;
        assert!(merge_file_operations(verbs(), missing_offset, false).is_none());
    }

    fn assert_file_operation_bindings(menu: &ModernContextMenu) {
        let split = menu.file_menu.is_some();
        let mut found = HashSet::new();
        for binding in menu.bindings.values() {
            let CommandBinding::ContextMenu { offset, verb: Some(verb) } = binding else {
                continue;
            };
            let verb = verb.to_ascii_lowercase();
            if matches!(verb.as_str(), "cut" | "copy" | "delete" | "properties") {
                assert_eq!(matches!(offset, MenuOffset::FileOperation(_)), split);
                let (owner, index) = menu.command_owner(*offset).unwrap();
                assert!(canonical_verb(owner, index).unwrap().eq_ignore_ascii_case(&verb));
                found.insert(verb);
            }
        }
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn image_factory_prefetch_is_bounded_and_excludes_generic_verbs() {
        let png = SelectionItemKind {
            is_filesystem: true, is_file: true, is_dir: false, is_drive: false,
            extension: Some(".png".into()),
        };
        assert_eq!(image_extension(std::slice::from_ref(&png)), Some(".png"));
        assert_eq!(image_extension(&[png.clone(), png.clone()]), None);
        let text = SelectionItemKind { extension: Some(".txt".into()), ..png };
        assert_eq!(image_extension(&[text]), None);
        let mut package = PackagedVerbGroup {
            package_full_name: "test".into(),
            display_name: None,
            logo_rel: None,
            package_root: PathBuf::new(),
            external_location: None,
            explorer_verbs: vec![
                (GUID::from_u128(70), vec!["*".into()]),
                (GUID::from_u128(71), vec![".jpg".into()]),
                (GUID::from_u128(1), vec![".PNG".into()]),
            ],
            cloud_verbs: vec![GUID::from_u128(72)],
        };
        package.explorer_verbs.extend((1..12).map(|n| (GUID::from_u128(n), vec![".png".into()])));
        assert_eq!(image_factories(&[package], ".png"), (1..=8).map(GUID::from_u128).collect::<Vec<_>>());
    }

    #[test]
    fn image_menu_preserves_open_with_and_binds_print_to_its_owner() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let path = std::env::temp_dir().join(format!("luciddesk-image-{}.png", std::process::id()));
        // 1 × 1 grayscale PNG. Exercise the Shell association without invoking a printer or editor.
        fs::write(&path, [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82,
            0, 0, 0, 1, 0, 0, 0, 1, 8, 4, 0, 0, 0, 181, 28, 12, 2,
            0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15, 0, 1, 5, 1,
            1, 39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ]).unwrap();
        let id = ShellIdentity::FileSystem { path: path.clone(), volume_id: None, file_id: None };
        let menu = ModernContextMenu::build(&[id], test_options()).unwrap();
        assert_file_operation_bindings(&menu);
        let classic = ShellMenu::query(&menu.items, CMF_VERBSONLY).unwrap();
        let mut rows = classic.rows();
        if let Some(index) = find_open_with_index(&rows) {
            populate_lazy_submenu(&classic.context, &mut rows[index]);
            if !rows[index].children.is_empty() {
                assert!(menu.items().iter().any(|row| matches!(row,
                    ModernMenuItem::Command { label, children, .. }
                        if label == &rows[index].label && !children.is_empty()
                )));
            }
        }
        if let Some(print) = find_raw_by_verb(&rows, &["print"]) {
            let id = menu.items().iter().find_map(|row| match row {
                ModernMenuItem::Command { id, canonical_verb: Some(verb), enabled, label, .. }
                    if verb.eq_ignore_ascii_case("print") && !label.is_empty() && *enabled == print.enabled =>
                    Some(id),
                _ => None,
            }).expect("missing Print command");
            let Some(CommandBinding::ContextMenu { offset, .. }) = menu.bindings.get(id) else {
                panic!("Print must use its originating context menu");
            };
            let (owner, index) = menu.command_owner(*offset).unwrap();
            assert!(canonical_verb(owner, index).unwrap().eq_ignore_ascii_case("print"));
        }
        drop(classic);
        drop(menu);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn modern_menu_builds_for_temp_file_with_action_bar_open_with_and_extensions() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let dir = std::env::temp_dir().join(format!("luciddesk-modern-file-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("sample.txt");
        fs::write(&file, "hello lucidpane").unwrap();

        let id = ShellIdentity::FileSystem {
            path: file.clone(),
            volume_id: None,
            file_id: None,
        };
        let menu = ModernContextMenu::build(&[id], test_options()).unwrap();
        assert_file_operation_bindings(&menu);

        // Top action bar has all 5 standard Win11 actions and enabled Cut/Copy/Rename/Delete
        assert_eq!(menu.quick_actions().len(), 5);
        for kind in [
            QuickActionKind::Cut,
            QuickActionKind::Copy,
            QuickActionKind::Rename,
            QuickActionKind::Delete,
        ] {
            let act = menu.quick_actions().iter().find(|a| a.kind == kind).unwrap();
            assert!(act.enabled, "expected {kind:?} to be enabled for temp file");
        }

        // Rename action resolves directly to ModernMenuAction::Rename
        let rename_id = menu
            .quick_actions()
            .iter()
            .find(|a| a.kind == QuickActionKind::Rename)
            .unwrap()
            .id;
        assert_eq!(
            menu.invoke(HWND::default(), rename_id, None).unwrap(),
            ModernMenuAction::Rename
        );

        // Footer ends with Show more options (no right-side shortcut text, matching native Win11)
        let last = menu.items().last().unwrap();
        match last {
            ModernMenuItem::Command { id, trailing, .. } => {
                assert_eq!(*id, menu.show_more_options_id());
                assert_eq!(trailing, "");
            }
            ModernMenuItem::Separator => panic!("menu must not end with separator"),
        }
        assert_eq!(
            menu.invoke(HWND::default(), menu.show_more_options_id(), None).unwrap(),
            ModernMenuAction::ShowMoreOptions
        );

        // Clean separators (no leading, trailing, or consecutive separators)
        assert!(!matches!(menu.items().first(), Some(ModernMenuItem::Separator)));
        assert!(
            !menu
                .items()
                .windows(2)
                .any(|w| matches!(w, [ModernMenuItem::Separator, ModernMenuItem::Separator]))
        );

        // Primary section includes non-bold Open (with "Enter" + real app/file icon), Copy as path, Properties
        let commands: Vec<_> = menu
            .items()
            .iter()
            .filter_map(|item| match item {
                ModernMenuItem::Command {
                    label,
                    is_default,
                    canonical_verb,
                    trailing,
                    children,
                    icon,
                    ..
                } => Some((
                    label.as_str(),
                    *is_default,
                    canonical_verb.as_deref(),
                    trailing.as_str(),
                    children.len(),
                    icon.is_some(),
                )),
                ModernMenuItem::Separator => None,
            })
            .collect();
        assert!(
            commands
                .iter()
                .any(|(_, is_def, _, trailing, _, has_icon)| !*is_def && *trailing == "Enter" && *has_icon)
        );
        assert!(commands.iter().any(|(_, _, verb, _, _, _)| *verb == Some("properties")));
        assert!(commands.iter().any(|(_, _, verb, _, _, _)| *verb == Some("copyaspath")));

        // Verify "Open with" submenu populated when present
        if let Some((_, _, _, _, child_count, _)) = commands
            .iter()
            .find(|(_, _, verb, _, _, _)| *verb == Some("openas"))
        {
            assert!(*child_count > 0, "Open with submenu should populate via WM_INITMENUPOPUP");
        }

        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn modern_menu_prewarm_releases_its_sta_and_preserves_the_real_selection() {
        std::thread::spawn(|| {
            let _sta = crate::ShellApartment::initialize_sta().unwrap();
            ModernContextMenu::prewarm().unwrap();
        }).join().unwrap();

        // The caller must bind a fresh menu even for a different kind of item.
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let directory = ShellIdentity::FileSystem {
            path: std::env::temp_dir(),
            volume_id: None,
            file_id: None,
        };
        let selected = [directory];
        let menu = ModernContextMenu::build(&selected, test_options()).unwrap();
        assert_eq!(menu.selected, selected);
        assert_eq!(unsafe { menu.items.GetCount() }.unwrap(), 1);
        assert!(!menu.items().is_empty());
    }

    #[test]
    fn modern_menu_builds_for_directory_and_discovers_packaged_extensions() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let dir = std::env::temp_dir().join(format!("luciddesk-modern-dir-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);

        let id = ShellIdentity::FileSystem {
            path: dir.clone(),
            volume_id: None,
            file_id: None,
        };
        let menu = ModernContextMenu::build(&[id], test_options()).unwrap();
        assert_file_operation_bindings(&menu);
        assert_eq!(menu.quick_actions().len(), 5);
        assert!(menu.items().len() >= 4);
        if let Some(permissions) = &menu.permissions_menu {
            let mut rows = permissions.rows();
            let index = find_share_with_index(&rows).expect("folder permissions cascade");
            populate_lazy_submenu(&permissions.context, &mut rows[index]);
            for child in &rows[index].children {
                if let Some(MenuOffset::Selection(id)) = child.offset {
                    let (owner, offset) = menu.command_owner(MenuOffset::Permissions(id)).unwrap();
                    assert_eq!(owner, &permissions.context);
                    assert_eq!(offset, id);
                }
            }
        }

        // Packaged extension discovery runs cleanly without panicking and finds live Win11 packages
        let discovered = discover_packaged_groups();
        assert!(
            !discovered.is_empty(),
            "expected at least one packaged fileExplorerContextMenus extension on Windows 11"
        );

        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn modern_menu_multi_selection_disables_rename_and_includes_copy_as_path() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let dir = std::env::temp_dir().join(format!("luciddesk-modern-multi-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();

        let ids = [
            ShellIdentity::FileSystem { path: a.clone(), volume_id: None, file_id: None },
            ShellIdentity::FileSystem { path: b.clone(), volume_id: None, file_id: None },
        ];
        let mut session = ModernMenuSession::default();
        let menu = session.build(&ids, test_options()).unwrap();
        assert_file_operation_bindings(&menu);
        let rename = menu
            .quick_actions()
            .iter()
            .find(|act| act.kind == QuickActionKind::Rename)
            .unwrap();
        assert!(!rename.enabled, "rename must be disabled for multi-selection");
        assert!(!menu.bindings.contains_key(&rename.id));
        assert_eq!(unsafe { menu.items.GetCount() }.unwrap(), 2);
        assert!(menu.items().iter().any(|item| matches!(
            item,
            ModernMenuItem::Command { canonical_verb: Some(v), .. } if v.eq_ignore_ascii_case("copyaspath")
        )));

        drop(menu);
        let other = dir.join("c.md");
        fs::write(&other, "# Test").unwrap();
        let mixed = [
            ids[0].clone(),
            ShellIdentity::FileSystem { path: other.clone(), volume_id: None, file_id: None },
        ];
        let menu = session.build(&mixed, test_options()).unwrap();
        assert_file_operation_bindings(&menu);
        assert!(menu.quick_actions().iter().any(|a| a.kind == QuickActionKind::Rename && !a.enabled));
        drop(menu);

        // Reusing an apartment must not keep the previous selection or command state.
        let mut single = session.build(&ids[1..], test_options()).unwrap();
        // The UI now owns the rows. The STA must still resolve the selected command.
        assert!(!single.take_items().is_empty());
        assert_eq!(unsafe { single.items.GetCount() }.unwrap(), 1);
        assert_eq!(single.selected.as_slice(), &ids[1..]);
        assert_file_operation_bindings(&single);
        let rename = single.quick_actions().iter().find(|a| a.kind == QuickActionKind::Rename).unwrap();
        assert!(rename.enabled);
        assert_eq!(single.invoke(HWND::default(), rename.id, None).unwrap(), ModernMenuAction::Rename);
        drop(single);
        drop(session);
        let _ = fs::remove_file(&other);
        let _ = fs::remove_file(&a);
        let _ = fs::remove_file(&b);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn modern_menu_builds_for_virtual_recycle_bin_namespace_item() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let recycle = ShellIdentity::Namespace {
            parsing_name: "::{645FF040-5081-101B-9F08-00AA002F954E}".to_owned(),
        };
        let menu = ModernContextMenu::build(&[recycle], test_options()).unwrap();
        assert!(menu.file_menu.is_none());
        assert_eq!(menu.quick_actions().len(), 5);
        assert!(menu.items().len() >= 2);
        assert_eq!(
            menu.invoke(HWND::default(), menu.show_more_options_id(), None).unwrap(),
            ModernMenuAction::ShowMoreOptions
        );
    }

    #[test]
    fn bgra_alpha_normalization_handles_opaque_and_straight_alpha() {
        // Opaque (all alpha=0) becomes alpha=255
        let mut opaque = vec![10, 20, 30, 0, 40, 50, 60, 0];
        normalize_bgra_alpha(&mut opaque, false);
        assert_eq!(opaque, vec![10, 20, 30, 255, 40, 50, 60, 255]);

        // Straight alpha gets premultiplied cleanly
        let mut straight = vec![255, 0, 0, 128];
        normalize_bgra_alpha(&mut straight, false);
        assert_eq!(straight[3], 128);
        assert!((127..=128).contains(&straight[0]));
    }

    #[test]
    fn modern_menu_builds_for_real_lnk_shortcut_with_native_win11_parity() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        // Find a real read-only .lnk shortcut in Start Menu or Public Desktop to verify live parity.
        let mut candidates = Vec::new();
        for dir in [
            PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs"),
            PathBuf::from(r"C:\Users\Public\Desktop"),
        ] {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                        candidates.push(p);
                        break;
                    }
                }
            }
        }
        let Some(lnk) = candidates.into_iter().next() else {
            return;
        };

        let id = ShellIdentity::FileSystem {
            path: lnk.clone(),
            volume_id: None,
            file_id: None,
        };
        let menu = ModernContextMenu::build(&[id], test_options()).unwrap();
        assert_eq!(menu.quick_actions().len(), 5);
        let rename = menu.quick_actions().iter().find(|a| a.kind == QuickActionKind::Rename).unwrap();
        if rename.enabled {
            assert!(matches!(menu.bindings.get(&rename.id), Some(CommandBinding::Rename)));
            assert_eq!(menu.invoke(HWND::default(), rename.id, None).unwrap(), ModernMenuAction::Rename);
        }
        // Read back each bound verb through its own context. Never invoke a
        // real shortcut, its target, or a destructive operation in this test.
        if menu.file_menu.is_some() {
            let mut checked = HashSet::new();
            for binding in menu.bindings.values() {
                let CommandBinding::ContextMenu { offset, verb: Some(verb) } = binding else {
                    continue;
                };
                let (owner, index) = menu.command_owner(*offset).unwrap();
                assert_eq!(canonical_verb(owner, index).as_ref(), Some(verb));
                let name = verb.to_ascii_lowercase();
                if matches!(name.as_str(), "open" | "opencontaining" | "properties") {
                    assert_eq!(matches!(offset, MenuOffset::FileOperation(_)), name == "properties");
                    checked.insert(name);
                }
            }
            assert_eq!(checked.len(), 3);
            if let Some(favorite) = find_raw_by_verb(&menu.selection_menu.rows(), HOME_VERBS)
                && let Some(offset) = favorite.offset
                && !favorite.label.is_empty()
            {
                assert!(menu.bindings.values().any(|binding| matches!(
                    binding, CommandBinding::ContextMenu { offset: bound, verb }
                        if *bound == offset && *verb == favorite.verb
                )));
            }
            assert!(menu.items().iter().any(|item| matches!(
                item, ModernMenuItem::Command { canonical_verb: Some(verb), .. }
                    if verb.eq_ignore_ascii_case("copyaspath")
            )));
            // A caller that cannot supply Copy as Path must get the full Shell query.
            let kind = SelectionItemKind::from_identity(&menu.selected[0]);
            assert!(!can_split_selection(&menu.selected, &[kind], false));
            let fallback = full_selection_commands(&menu.items).unwrap();
            assert!(fallback.file_menu.is_none());
        }
        // On supported systems the cascade must survive conversion and each
        // displayed target must still own a real command for this selection.
        if let Some(cmd) = initialized_share_command(&mut CommandStore::default(), "Windows.ModernShareFlyout")
        {
            let mut state = 0;
            let mut flags = 0;
            if unsafe { cmd.GetState(menu.items.as_raw(), BOOL(1), &raw mut state) }.is_ok()
                && state & ECS_HIDDEN == 0
                && unsafe { cmd.GetFlags(&raw mut flags) }.is_ok()
                && flags & ECF_HASSUBCOMMANDS != 0
            {
                let targets = menu.items().iter().find_map(|item| match item {
                    ModernMenuItem::Command { canonical_verb: Some(verb), children, .. }
                        if verb == "Windows.Share" => Some(children),
                    _ => None,
                }).expect("missing system share targets");
                assert!(!targets.is_empty());
                for target in targets {
                    if let ModernMenuItem::Command { id, enabled: true, children, .. } = target
                        && children.is_empty()
                    {
                        assert!(matches!(menu.bindings.get(id), Some(CommandBinding::ExplorerCommand(_))));
                    }
                }
            }
        }
        // Verify Open has real colored app bitmap icon, non-bold weight, and Enter trailing
        assert!(menu.items().iter().any(|item| matches!(
            item,
            ModernMenuItem::Command {
                trailing,
                icon: Some(_),
                is_default: false,
                ..
            } if trailing == "Enter"
        )));
        // Verify native .lnk "Open file location" (`opencontaining`) is present
        assert!(menu.items().iter().any(|item| matches!(
            item,
            ModernMenuItem::Command {
                canonical_verb: Some(verb),
                ..
            } if verb.eq_ignore_ascii_case("opencontaining")
        )));
        // Verify Show more options has empty trailing text (Shift+F10 stays keyboard-only)
        assert!(matches!(
            menu.items().last(),
            Some(ModernMenuItem::Command { id, trailing, .. })
                if *id == menu.show_more_options_id() && trailing.is_empty()
        ));
        // If OneDrive is installed, verify it renders as a grouped `OneDrive >` submenu with its logo!
        if let Some(ModernMenuItem::Command {
            label,
            icon,
            children,
            ..
        }) = menu.items().iter().find(|item| {
            matches!(item, ModernMenuItem::Command { label, .. } if label.eq_ignore_ascii_case("OneDrive"))
        }) {
            assert!(icon.is_some(), "expected OneDrive submenu to carry AppBlue.png logo");
            assert!(
                !children.is_empty(),
                "expected {label} to be a cascading submenu with child actions"
            );
        }
    }

    #[test]
    fn package_resource_does_not_fall_through_to_helper_app_name() {
        let xml = r#"<Package>
            <Properties><DisplayName>ms-resource:Resources/AppStoreName</DisplayName></Properties>
            <Applications>
                <Application DisplayName="ms-resource:Resources/AppDisplayName_Notepad" />
                <Application DisplayName="Notepad Shell Extensions" />
            </Applications>
        </Package>"#;
        assert_eq!(parse_package_properties(xml).0, None);
    }

    #[test]
    fn cloud_files_manifest_and_properties_parsing() {
        let xml = r#"
        <Package>
          <Properties>
            <DisplayName>OneDrive</DisplayName>
            <Logo>AppBlue.png</Logo>
          </Properties>
          <Applications>
            <Application>
              <Extensions>
                <desktop3:Extension Category="windows.cloudFiles">
                  <desktop3:CloudFiles>
                    <desktop3:CloudFilesContextMenus>
                      <desktop3:Verb Id="OD00" Clsid="5250E46F-BB09-D602-5891-F476DC89B700" />
                      <desktop3:Verb Id="OD01" Clsid="5250E46F-BB09-D602-5891-F476DC89B701" />
                    </desktop3:CloudFilesContextMenus >
                  </desktop3:CloudFiles>
                </desktop3:Extension>
              </Extensions>
            </Application>
          </Applications>
        </Package>
        "#;
        let (display, logo) = parse_package_properties(xml);
        assert_eq!(display.as_deref(), Some("OneDrive"));
        assert_eq!(logo.as_deref(), Some("AppBlue.png"));
        let verbs = parse_cloud_files_context_menus(xml);
        assert_eq!(verbs.len(), 2);
        assert_eq!(
            format_guid_braced(&verbs[0]),
            "{5250E46F-BB09-D602-5891-F476DC89B700}"
        );
        assert_eq!(
            format_guid_braced(&verbs[1]),
            "{5250E46F-BB09-D602-5891-F476DC89B701}"
        );
    }

    #[test]
    fn sync_root_path_matching_respects_boundaries() {
        let roots = vec![PathBuf::from(r"E:\OneDrive")];
        assert!(path_is_under_any_root(Path::new(r"E:\OneDrive\Docs\a.txt"), &roots));
        assert!(path_is_under_any_root(Path::new(r"e:\onedrive\sub"), &roots));
        assert!(!path_is_under_any_root(Path::new(r"E:\OneDriveOther\a.txt"), &roots));
        assert!(!path_is_under_any_root(Path::new(r"C:\Users\Test\a.txt"), &roots));
    }

    #[test]
    fn invalid_clsid_is_safely_isolated() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let file = std::env::current_exe().unwrap();
        let id = ShellIdentity::FileSystem {
            path: file,
            volume_id: None,
            file_id: None,
        };
        let items = shell_items(&[id]).unwrap();
        let bogus = GUID::from_u128(0xDEAD_BEEF_0000_0000_0000_0000_0000_0001);
        let mut next_id = 1;
        let mut bindings = HashMap::new();
        let mut seen = HashSet::new();
        assert!(
            query_explorer_command(&bogus, None, &items, &mut next_id, &mut bindings, &mut seen, 0)
                .is_none()
        );
    }

    #[test]
    fn copy_as_path_formats_quoted_lines() {
        let paths = [
            ShellIdentity::FileSystem {
                path: PathBuf::from(r"C:\Alpha\one.txt"),
                volume_id: None,
                file_id: None,
            },
            ShellIdentity::FileSystem {
                path: PathBuf::from(r"C:\Beta\two.txt"),
                volume_id: None,
                file_id: None,
            },
        ];
        assert_eq!(
            format_copy_as_path(&paths),
            "\"C:\\Alpha\\one.txt\"\r\n\"C:\\Beta\\two.txt\""
        );
    }

    #[test]
    fn package_sort_key_matches_win11_app_group_order() {
        let mk = |pkg: &str, display: Option<&str>| PackagedVerbGroup {
            package_full_name: pkg.to_owned(),
            display_name: display.map(str::to_owned),
            logo_rel: None,
            package_root: PathBuf::new(),
            external_location: None,
            explorer_verbs: Vec::new(),
            cloud_verbs: Vec::new(),
        };
        let mut groups = vec![
            mk("Microsoft.WindowsNotepad_11.0_x64__8wekyb3d8bbwe", None),
            mk("Microsoft.VisualStudioCode_1.0_neutral__8wekyb3d8bbwe", Some("Visual Studio Code")),
            mk("ThunderExt1_1.0_x64__k7m", Some("ThunderExt1")),
            mk("QQExtension_1.0_neutral__fv0", Some("QQExtension")),
            mk("Microsoft.PowerToys.PowerRenameContextMenu_0.1_neutral__8w", Some("PowerToys PowerRename Context Menu")),
            mk("Microsoft.PowerToys.FileLocksmithContextMenu_0.1_neutral__8w", Some("PowerToys FileLocksmith Context Menu")),
            mk("Microsoft.OneDriveSync_26.0_neutral__8w", Some("OneDrive")),
            mk("40174MouriNaruto.NanaZip_7.0_x64__gnj", Some("NanaZip")),
            mk("BandizipShellext3_1.0_x64__k54", Some("Bandizip")),
        ];
        groups.sort_by(|a, b| package_sort_key(a).cmp(&package_sort_key(b)));
        let names: Vec<&str> = groups
            .iter()
            .map(|g| g.package_full_name.split('_').next().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                "BandizipShellext3",
                "40174MouriNaruto.NanaZip",
                "Microsoft.OneDriveSync",
                "Microsoft.PowerToys.FileLocksmithContextMenu",
                "Microsoft.PowerToys.PowerRenameContextMenu",
                "QQExtension",
                "ThunderExt1",
                "Microsoft.VisualStudioCode",
                "Microsoft.WindowsNotepad",
            ]
        );
    }
}
