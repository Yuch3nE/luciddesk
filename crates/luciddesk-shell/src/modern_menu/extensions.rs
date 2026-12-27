//! Bind packaged and `CommandStore` verbs on the menu STA. Only command metadata
//! survives a request, except for the explicitly scoped Office handler.
use super::{
    CommandBinding, CommandTable, IEnumExplorerCommand, IExplorerCommand, MAX_SUBMENU_DEPTH,
    MAX_SUBMENU_ITEMS, MenuBitmap, ModernMenuItem, ModernMenuSession, SelectionItemKind,
    clean_separators, icons::load_icon_location_bgra, packages::PackagedVerbGroup, parse_guid,
    registry::Key, resolve_indirect_string, split_and_clean_label,
};
use crate::native_menu::{commands::normalize_menu_label, site::PendingShareTargets};
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, E_NOINTERFACE},
        System::Com::{CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{IObjectWithSelection, IShellItemArray},
    },
    core::{BOOL, GUID, HRESULT, HSTRING, Interface, PCWSTR, PWSTR},
};

// EXPCMDSTATE flags from shobjidl_core.h
const ECS_DISABLED: u32 = 0x1;
const ECS_HIDDEN: u32 = 0x2;
const ECS_CHECKED: u32 = 0x8;

// EXPCMDFLAGS flags from shobjidl_core.h
const ECF_HASSUBCOMMANDS: u32 = 0x001;
const ECF_ISSEPARATOR: u32 = 0x020;

// On affected OfficeHub builds the first interface query on *each* new
// Ask Copilot instance retains an ALPC port, even after releasing the object.
// Only reuse this specific stateless command within one short-lived apartment.
const CLSID_OFFICE_HUB_ASK: GUID = GUID::from_u128(0xdb6bacb1_fc31_4b28_9c53_7240a4f98404);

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

// The share verbs use the command name to choose between the toolbar button
// and the target flyout. Never call GetState on an uninitialized share verb.
pub(super) fn initialized_share_command(
    store: &mut CommandStore,
    name: &'static str,
) -> Option<IExplorerCommand> {
    let clsid = store.handler(name)?.clsid;
    let command: IExplorerCommand = unsafe {
        CoCreateInstance(
            &raw const clsid,
            None,
            CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
        )
        .ok()?
    };
    let init = command.cast::<IInitializeCommand>().ok()?;
    let bag: IPropertyBag = ShareProperties.into();
    let name = HSTRING::from(name);
    unsafe { init.Initialize(PCWSTR(name.as_ptr()), bag.as_raw()) }
        .ok()
        .ok()?;
    Some(command)
}

pub(super) fn subcommands(command: &IExplorerCommand) -> Option<IEnumExplorerCommand> {
    let mut raw = std::ptr::null_mut();
    unsafe { command.EnumSubCommands(&raw mut raw) }.ok().ok()?;
    (!raw.is_null()).then(|| unsafe { IEnumExplorerCommand::from_raw(raw) })
}

pub(super) fn try_bind_modern_share(
    store: &mut CommandStore,
    items: &IShellItemArray,
) -> Option<(IExplorerCommand, Option<String>, bool)> {
    let command = initialized_share_command(store, "Windows.ModernShare")?;
    if let Ok(with_sel) = command.cast::<IObjectWithSelection>() {
        let _ = unsafe { with_sel.SetSelection(items) };
    }
    let (state, prefetched_title) = visible_command_state(&command, items)?;
    let enabled = (state & ECS_DISABLED) == 0;
    let title = prefetched_title
        .or_else(|| read_explorer_command_title(&command, items))
        .map(|title| split_and_clean_label(&title).0);
    Some((command, title, enabled))
}

pub(super) fn query_command_store_command(
    store: &mut CommandStore,
    store_name: &'static str,
    items: &IShellItemArray,
    bindings: &mut CommandTable,
    seen_labels: &mut HashSet<String>,
) -> Option<ModernMenuItem> {
    let entry = store.handler(store_name)?;
    let command: IExplorerCommand = unsafe {
        CoCreateInstance(
            &raw const entry.clsid,
            None,
            CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
        )
        .ok()?
    };
    query_live_explorer_command(
        command,
        ExplorerSource::Store {
            verb: store_name,
            fallback: entry.mui_verb.as_deref(),
        },
        items,
        bindings,
        seen_labels,
        0,
    )
}

// ============================================================================
// Packaged Windows 11 commands
// ============================================================================

pub(super) fn build_packaged_extensions(
    session: &mut ModernMenuSession,
    packages: &[PackagedVerbGroup],
    selection_kinds: &[SelectionItemKind],
    in_sync_root: bool,
    items: &IShellItemArray,
    bindings: &mut CommandTable,
    seen_labels: &mut HashSet<String>,
) -> (Vec<ModernMenuItem>, HashSet<GUID>) {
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
                && pkg
                    .package_full_name
                    .starts_with("Microsoft.MicrosoftOfficeHub_");
            if office
                && let Some((package, command)) = session.office_command.take()
                && package == pkg.package_full_name
                && let Some(item) = query_live_explorer_command(
                    command.clone(),
                    ExplorerSource::Extension(Some(icon_root)),
                    items,
                    bindings,
                    &mut pkg_seen,
                    0,
                )
            {
                session.office_command = Some((package, command));
                pkg_items.push(item);
                continue;
            }
            if let Some(menu_item) =
                query_explorer_command(clsid, Some(icon_root), items, bindings, &mut pkg_seen)
            {
                // Never keep an extension with mutable selection state across menus.
                if office
                    && let ModernMenuItem::Command { id, .. } = &menu_item
                    && let Some(CommandBinding::ExplorerCommand(command)) = bindings.get(*id)
                    && command
                        .cast::<IObjectWithSelection>()
                        .is_err_and(|e| e.code() == E_NOINTERFACE)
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
                if let Some(menu_item) =
                    query_explorer_command(clsid, Some(icon_root), items, bindings, &mut pkg_seen)
                {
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
                let id = bindings.add(None);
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
    (group, visited_clsids)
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
    bindings: &mut CommandTable,
    seen_labels: &mut HashSet<String>,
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
        ExplorerSource::Extension(package_root),
        items,
        bindings,
        seen_labels,
        0,
    )
}

/// The variants separate packaged icon roots, localized `CommandStore` labels
/// and the optional wait needed only by the Windows share flyout.
#[derive(Clone, Copy)]
pub(super) enum ExplorerSource<'a> {
    Extension(Option<&'a Path>),
    Store {
        verb: &'static str,
        fallback: Option<&'a str>,
    },
    Share(Option<&'a PendingShareTargets>),
}

pub(super) fn query_live_explorer_command(
    command: IExplorerCommand,
    source: ExplorerSource<'_>,
    items: &IShellItemArray,
    bindings: &mut CommandTable,
    seen_labels: &mut HashSet<String>,
    depth: usize,
) -> Option<ModernMenuItem> {
    let (package_root, canonical_verb, mui_verb_fallback) = match source {
        ExplorerSource::Extension(root) => (root, None, None),
        ExplorerSource::Store { verb, fallback } => (None, Some(verb), fallback),
        ExplorerSource::Share(_) => (None, Some("Windows.Share"), None),
    };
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

    let (state, prefetched_title) = visible_command_state(&command, items)?;
    let enabled = (state & ECS_DISABLED) == 0;
    let checked = (state & ECS_CHECKED) != 0;

    // The share handler advertises its cascade only after evaluating the
    // selection. Older Windows builds may expose just a second Share button.
    if let ExplorerSource::Share(pending_share) = source {
        unsafe { command.GetFlags(&raw mut flags) }.ok().ok()?;
        if flags & ECF_HASSUBCOMMANDS == 0 {
            return None;
        }
        // Folder permissions and a hidden share flyout do not need the
        // catalog. Only await it before reading actual share targets.
        if let Some(catalog) = pending_share {
            catalog.finish();
        }
    }

    let raw_title = prefetched_title
        .or_else(|| read_explorer_command_title(&command, items))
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
                    ExplorerSource::Extension(package_root),
                    items,
                    bindings,
                    seen_labels,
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

    // CommandStore verbs use the pane's Fluent glyphs.
    let icon = if canonical_verb.is_some() {
        None
    } else {
        read_explorer_command_icon(&command, items)
            .and_then(|spec| load_icon_location_bgra(&spec, package_root))
    };

    let id = bindings
        .add((enabled && children.is_empty()).then_some(CommandBinding::ExplorerCommand(command)));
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

/// Some handlers return `E_FAIL` from `GetState` until `GetTitle` is called.
/// Retry once on the same selection, discard failed state bits and return
/// the title for reuse. Hidden commands never need a title on the fast path.
pub(super) fn visible_command_state(
    command: &IExplorerCommand,
    items: &IShellItemArray,
) -> Option<(u32, Option<String>)> {
    let query = || {
        let mut state = 0;
        let hr = unsafe { command.GetState(items.as_raw(), BOOL(1), &raw mut state) };
        if hr.is_ok() { Ok(state) } else { Err(hr) }
    };
    let (state, title) = match query() {
        Ok(state) => (state, None),
        Err(E_FAIL) => {
            let title = read_explorer_command_title(command, items)?;
            (query().ok()?, Some(title))
        }
        Err(_) => return None,
    };
    (state & ECS_HIDDEN == 0).then_some((state, title))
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

pub(super) fn command_store_key(name: &str) -> Option<Key> {
    let path =
        format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\{name}");
    Key::machine(&path)
}

pub(super) struct CommandStoreEntry {
    clsid: GUID,
    mui_verb: Option<String>,
}

// Only one startup snapshot. The first session adopts the same expiry times.
static WARM_COMMANDS: Mutex<Option<CommandStore>> = Mutex::new(None);

// Only static command names enter the session cache. Rebuild COM objects,
// selection state and submenus on every open. Never cache failed lookups.
#[derive(Default)]
pub(super) struct CommandStore {
    handlers: HashMap<&'static str, (Instant, CommandStoreEntry)>,
}

impl CommandStore {
    pub(super) fn take_warm() -> Self {
        WARM_COMMANDS
            .lock()
            .ok()
            .and_then(|mut cache| cache.take())
            .unwrap_or_default()
    }

    pub(super) fn offer(self) {
        if let Ok(mut cache) = WARM_COMMANDS.lock() {
            *cache = Some(self);
        }
    }

    pub(super) fn handler(&mut self, name: &'static str) -> Option<&CommandStoreEntry> {
        use std::collections::hash_map::Entry;
        let value = match self.handlers.entry(name) {
            Entry::Occupied(slot) if slot.get().0.elapsed() < Duration::from_secs(5) => {
                slot.into_mut()
            }
            slot => {
                let key = command_store_key(name)?;
                let clsid = parse_guid(&key.string("ExplorerCommandHandler")?)?;
                let mui_verb = key.string("MUIVerb");
                let entry = CommandStoreEntry { clsid, mui_verb };
                slot.insert_entry((Instant::now(), entry)).into_mut()
            }
        };
        Some(&value.1)
    }
}
