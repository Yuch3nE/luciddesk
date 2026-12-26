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

mod compose;
mod extensions;
mod host;
mod icons;
mod packages;
mod query;
mod registry;
use extensions::{CommandStore, build_packaged_extensions};
pub use host::MenuHost;
use icons::extract_hbitmap_bgra;
use packages::PackageScan;
use query::{SelectionCommands, ShellMenu};

use crate::file_command::{command_completed, open_location, shell_items};
use crate::native_menu::{
    commands::{
        ItemMenuAction, LAST_SHELL_MENU_COMMAND_ID, canonical_verb, invoke_item,
        normalize_menu_label,
    },
    site::PendingShareTargets,
};
use luciddesk_core::ShellIdentity;
use std::{
    collections::HashSet,
    ffi::c_void,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, HGLOBAL, HWND, POINT},
        System::Memory::{GlobalLock, GlobalUnlock},
        UI::{
            Shell::{IContextMenu, IShellItemArray},
            WindowsAndMessaging::{
                GetMenuItemCount, GetMenuItemInfoW, HMENU, MENU_ITEM_MASK, MENUITEMINFOW,
                MFS_CHECKED, MFS_DEFAULT, MFS_DISABLED, MFS_GRAYED, MFT_SEPARATOR, MIIM_FTYPE,
                MIIM_ID, MIIM_STATE, MIIM_SUBMENU,
            },
        },
    },
    core::{BOOL, GUID, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Result},
};

const MIIM_STRING_FLAG: MENU_ITEM_MASK = MENU_ITEM_MASK(0x0000_0040);
const MIIM_BITMAP_FLAG: MENU_ITEM_MASK = MENU_ITEM_MASK(0x0000_0080);

const MAX_SUBMENU_DEPTH: usize = 3;
const MAX_SUBMENU_ITEMS: usize = 48;

#[windows_core::interface("a08ce4d0-fa25-44ab-b57c-c7b1c323e0b9")]
unsafe trait IExplorerCommand: windows_core::IUnknown {
    fn GetTitle(&self, psi_item_array: *mut c_void, ppsz_name: *mut PWSTR) -> HRESULT;
    fn GetIcon(&self, psi_item_array: *mut c_void, ppsz_icon: *mut PWSTR) -> HRESULT;
    fn GetToolTip(&self, psi_item_array: *mut c_void, ppsz_infotip: *mut PWSTR) -> HRESULT;
    fn GetCanonicalName(&self, pguid_command_name: *mut GUID) -> HRESULT;
    fn GetState(
        &self,
        psi_item_array: *mut c_void,
        f_ok_to_be_slow: BOOL,
        p_cmd_state: *mut u32,
    ) -> HRESULT;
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

/// Presentation data transferable to the pane without its STA-bound commands.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ModernMenuContents {
    pub actions: Vec<QuickAction>,
    pub rows: Vec<ModernMenuItem>,
    pub more: u32,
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

impl ModernMenuOptions<'_> {
    /// Path-only check for the local document route. Do not wait for a
    /// speculative host when the local STA can start a query immediately.
    #[must_use]
    pub fn may_build_locally(self, selected: &[ShellIdentity]) -> bool {
        query::document_candidates(selected, self.include_copy_as_path)
    }
}

// Each IContextMenu assigns its own offsets starting at zero.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum MenuOffset {
    Selection(usize),
    FileOperation(usize),
    Handler { menu: usize, offset: usize },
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

/// Apartment-local resources for consecutive flyouts. Drop before OLE shutdown.
pub struct ModernMenuSession {
    store: CommandStore,
    office_command: Option<(String, IExplorerCommand)>,
    pending_share: Option<PendingShareTargets>,
    folder_factories_started: bool,
}

impl Default for ModernMenuSession {
    fn default() -> Self {
        Self {
            store: CommandStore::take_warm(),
            office_command: None,
            pending_share: None,
            folder_factories_started: false,
        }
    }
}

impl ModernMenuSession {
    // Both menus can request these local servers. Only the first needs to
    // start them, and neither menu depends on this optional request succeeding.
    fn claim_folder_factories(&mut self, eligible: impl FnOnce() -> bool) -> bool {
        if self.folder_factories_started || !eligible() {
            return false;
        }
        self.folder_factories_started = true;
        true
    }

    fn build(
        &mut self,
        selected: &[ShellIdentity],
        options: ModernMenuOptions<'_>,
    ) -> Result<ModernContextMenu> {
        ModernContextMenu::build_in(self, selected, options, Query::Host)?
            .ok_or_else(|| windows::core::Error::from_hresult(E_INVALIDARG))
    }

    /// Only run validated default-handler queries on the pane's STA. Even a
    /// verbs-only query without DEFAULTONLY can retain Work Folders threads.
    ///
    /// # Errors
    /// Returns a Shell error if the selection cannot be resolved.
    pub fn try_build_fast(
        &mut self,
        selected: &[ShellIdentity],
        options: ModernMenuOptions<'_>,
    ) -> Result<Option<ModernContextMenu>> {
        ModernContextMenu::build_in(self, selected, options, Query::Documents)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Query {
    Documents,
    Host,
}

/// Live in-process Windows 11 context menu backed by `IContextMenu` and packaged `IExplorerCommand`s.
pub struct ModernContextMenu {
    selected: Vec<ShellIdentity>,
    items: IShellItemArray,
    selection_menu: ShellMenu,
    file_menu: Option<ShellMenu>,
    handlers: Vec<ShellMenu>,
    contents: ModernMenuContents,
    bindings: CommandTable,
}

impl ModernContextMenu {
    fn build_in(
        session: &mut ModernMenuSession,
        selected: &[ShellIdentity],
        options: ModernMenuOptions<'_>,
        route: Query,
    ) -> Result<Option<Self>> {
        if selected.is_empty() {
            return Err(windows::core::Error::from_hresult(E_INVALIDARG));
        }
        // Route obvious host-only requests before doing filesystem I/O on the local STA.
        if route == Query::Documents && !options.may_build_locally(selected) {
            return Ok(None);
        }
        let kinds = selected
            .iter()
            .map(SelectionItemKind::from_identity)
            .collect::<Vec<_>>();
        // Only the host may load non-default providers. Reuse one selection and
        // one package scan even if the split query needs the full Shell menu.
        let split = query::can_split_selection(selected, &kinds, options.include_copy_as_path);
        if route == Query::Documents && (!split || !query::document_kinds(&kinds)) {
            return Ok(None);
        }
        let items = shell_items(selected)?;
        let image = query::image_extension(&kinds)
            .filter(|_| options.include_copy_as_path)
            .map(str::to_owned);
        let folder = route == Query::Host
            && split
            && session
                .claim_folder_factories(|| kinds.iter().all(SelectionItemKind::is_plain_folder));
        let discovery = PackageScan::start(folder, image);
        let commands = match route {
            Query::Documents => {
                let Some(commands) = query::document_commands(&items, &kinds) else {
                    return Ok(None);
                };
                commands
            }
            Query::Host => query::host_commands(&items, &kinds, split)?,
        };
        let SelectionCommands {
            selection_menu,
            file_menu,
            handlers,
            mut raw_items,
        } = commands;
        let mut bindings = CommandTable::default();
        let mut seen_labels = HashSet::new();
        let quick_actions = compose::quick_actions(
            &mut session.store,
            selected,
            &items,
            &raw_items,
            options,
            &mut bindings,
        );
        let primary =
            compose::PrimaryMenu::new(&selection_menu.context, &mut bindings, &mut seen_labels)
                .build(session, selected, &items, &mut raw_items, options);
        let mut entries = primary;
        drop(raw_items);

        let (packages, sync_roots) = discovery.finish();
        let extensions = build_packaged_extensions(
            session,
            &packages,
            &kinds,
            selection_is_in_sync_root(selected, &sync_roots),
            &items,
            &mut bindings,
            &mut seen_labels,
        );
        entries.push(ModernMenuItem::Separator);
        entries.extend(extensions);

        // Shift+F10 uses the same command ID as the footer.
        let show_more_id = bindings.add(Some(CommandBinding::ShowMoreOptions));
        entries.push(ModernMenuItem::Separator);
        entries.push(ModernMenuItem::Command {
            id: show_more_id,
            label: options.show_more_options_label.to_owned(),
            enabled: true,
            is_default: false,
            checked: false,
            icon: None,
            canonical_verb: Some("showmoreoptions".to_owned()),
            trailing: String::new(),
            children: Vec::new(),
        });

        Ok(Some(Self {
            selected: selected.to_vec(),
            items,
            selection_menu,
            file_menu,
            handlers,
            contents: ModernMenuContents {
                actions: quick_actions,
                rows: clean_separators(entries),
                more: show_more_id,
            },
            bindings,
        }))
    }

    /// Transfer the flyout once. The command owners stay on the building STA.
    #[must_use]
    pub fn take_contents(&mut self) -> ModernMenuContents {
        std::mem::take(&mut self.contents)
    }

    fn command_owner(&self, offset: MenuOffset) -> Result<(&IContextMenu, usize)> {
        match offset {
            MenuOffset::Selection(i) => Ok((&self.selection_menu.context, i)),
            MenuOffset::Handler { menu, offset } => {
                let handler = self.handlers.get(menu).ok_or(E_INVALIDARG)?;
                Ok((&handler.context, offset))
            }
            MenuOffset::FileOperation(i) => {
                let file = self.file_menu.as_ref().ok_or(E_INVALIDARG)?;
                Ok((&file.context, i))
            }
        }
    }

    /// Invokes a selected menu or quick-action command ID.
    ///
    /// # Errors
    /// Returns a Shell or clipboard error if the invoked command fails.
    pub fn invoke(self, owner: HWND, command_id: u32, point: POINT) -> Result<ItemMenuAction> {
        let Some(binding) = self.bindings.get(command_id) else {
            return Ok(ItemMenuAction::None);
        };
        match binding {
            CommandBinding::ShowMoreOptions => Ok(ItemMenuAction::ShowMoreOptions),
            CommandBinding::Rename => Ok(ItemMenuAction::Rename),
            CommandBinding::OpenLocation => {
                if let Some(first) = self.selected.first() {
                    open_location(first)?;
                }
                Ok(ItemMenuAction::Invoked)
            }
            CommandBinding::CopyAsPath => {
                copy_paths_to_clipboard(owner, &self.selected)?;
                Ok(ItemMenuAction::Invoked)
            }
            CommandBinding::ExplorerCommand(command) => {
                let hr = unsafe { command.Invoke(self.items.as_raw(), std::ptr::null_mut()) };
                let completed = command_completed(hr.ok())?;
                Ok(if completed {
                    ItemMenuAction::Invoked
                } else {
                    ItemMenuAction::None
                })
            }
            CommandBinding::ContextMenu { offset, verb } => {
                let (context, index) = self.command_owner(*offset)?;
                invoke_item(
                    owner,
                    context,
                    index,
                    verb.as_deref(),
                    point,
                    self.selected.len() == 1,
                )
            }
        }
    }
}

/// Menu IDs are dense and one-based. Zero cancels the flyout, and disabled
/// buttons and submenu headers occupy an ID without granting an invocation.
#[derive(Default)]
struct CommandTable(Vec<Option<CommandBinding>>);

impl CommandTable {
    fn add(&mut self, binding: Option<CommandBinding>) -> u32 {
        self.0.push(binding);
        u32::try_from(self.0.len()).expect("menu command ID overflow")
    }

    fn get(&self, id: u32) -> Option<&CommandBinding> {
        self.0.get(id.checked_sub(1)? as usize)?.as_ref()
    }
}

// Empty providers can leave leading or consecutive separators. Compact the
// completed list in place, including child lists returned by Shell handlers.
fn clean_separators(mut items: Vec<ModernMenuItem>) -> Vec<ModernMenuItem> {
    let mut previous_separator = true;
    items.retain(|item| {
        let separator = matches!(item, ModernMenuItem::Separator);
        let keep = !separator || !previous_separator;
        previous_separator = separator;
        keep
    });
    if previous_separator {
        items.pop();
    }
    items
}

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
        // The submenu and position were read from this live context.
        unsafe { luciddesk_menu::initialize_submenu(context, raw.submenu, raw.position) };
    }
    raw.children = inspect_hmenu(context, raw.submenu, 1);
}

/// Cleans Win32 menu mnemonics (`&`, `(&X)`, `\tShortcut`) while preserving original case.
fn split_and_clean_label(raw: &str) -> (String, String) {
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

fn matches_verb(item: &RawMenuItem, verbs: &[&str]) -> bool {
    item.verb
        .as_deref()
        .is_some_and(|v| verbs.iter().any(|name| v.eq_ignore_ascii_case(name)))
}

fn find_raw_by_verb<'a>(raw_items: &'a [RawMenuItem], verbs: &[&str]) -> Option<&'a RawMenuItem> {
    raw_items.iter().find(|item| matches_verb(item, verbs))
}

fn find_share_with_index(raw_items: &[RawMenuItem]) -> Option<usize> {
    raw_items.iter().position(|r| {
        !r.submenu.0.is_null()
            && (r.verb.as_deref().is_some_and(|v| {
                v.eq_ignore_ascii_case("Windows.Share")
                    || v.eq_ignore_ascii_case("sharing")
                    || v.eq_ignore_ascii_case("share")
                    || v.eq_ignore_ascii_case("giveaccessto")
            }) || matches!(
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
                        "open with"
                            | "打开方式"
                            | "開啟檔案"
                            | "プログラムから開く"
                            | "연결 프로그램"
                            | "öffnen mit"
                            | "открыть с помощью"
                    )
            })
        })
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

enum SelectionItemKind {
    Namespace,
    Drive,
    Folder,
    File(Option<String>),
    // An inaccessible path can still match an extension registration. Its
    // metadata cannot justify taking a reduced file or folder query.
    UnknownPath(Option<String>),
}

impl SelectionItemKind {
    fn from_identity(identity: &ShellIdentity) -> Self {
        let Some(path) = identity.file_system_path() else {
            return Self::Namespace;
        };
        let metadata = path.metadata().ok();
        if metadata.as_ref().is_some_and(std::fs::Metadata::is_dir) {
            return if path.parent().is_none() {
                Self::Drive
            } else {
                Self::Folder
            };
        }
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{}", e.to_ascii_lowercase()));
        if metadata.as_ref().is_some_and(std::fs::Metadata::is_file) {
            Self::File(extension)
        } else {
            Self::UnknownPath(extension)
        }
    }

    fn is_plain_folder(&self) -> bool {
        matches!(self, Self::Folder)
    }

    fn is_directory(&self) -> bool {
        matches!(self, Self::Folder | Self::Drive)
    }

    fn extension(&self) -> Option<&str> {
        match self {
            Self::File(ext) | Self::UnknownPath(ext) => ext.as_deref(),
            _ => None,
        }
    }

    fn file_extension(&self) -> Option<&str> {
        match self {
            Self::File(ext) => ext.as_deref(),
            _ => None,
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
            return !matches!(self, Self::Namespace);
        }
        if ty == "*" {
            return matches!(self, Self::File(_) | Self::UnknownPath(_));
        }
        if ty.eq_ignore_ascii_case("Directory") || ty.eq_ignore_ascii_case("Folder") {
            return self.is_directory();
        }
        if ty.eq_ignore_ascii_case("Drive") {
            return matches!(self, Self::Drive);
        }
        if let Some(ext) = self.extension() {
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
        System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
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
