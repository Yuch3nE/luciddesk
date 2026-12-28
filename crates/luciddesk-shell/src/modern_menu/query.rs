//! Bind Shell verbs for the current selection and retain each offset's owner.
//! A partial or ambiguous split query falls back to one complete context menu.
use super::{
    MenuOffset, RawMenuItem, SelectionItemKind, extensions::command_store_key,
    find_open_with_index, find_raw_by_verb, find_share_with_index, inspect_hmenu, parse_guid,
    populate_lazy_submenu, registry::Key, resolve_indirect_string, split_and_clean_label,
};
use crate::{ShellIdentity, native_menu::commands::LAST_SHELL_MENU_COMMAND_ID};
use std::path::Path;
use windows::{
    Win32::{
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            SystemServices::SFGAO_LINK,
        },
        UI::{
            Shell::{
                BHID_SFUIObject, CMF_CANRENAME, CMF_DEFAULTONLY, CMF_NORMAL, CMF_NOVERBS,
                CMF_OPTIMIZEFORINVOKE, CMF_VERBSONLY, IContextMenu, IShellItemArray,
            },
            WindowsAndMessaging::{GetMenuItemCount, HMENU},
        },
    },
    core::{GUID, Interface, Owned, Result},
};

pub(super) struct ShellMenu {
    pub(super) context: IContextMenu,
    menu: Owned<HMENU>,
}

impl ShellMenu {
    pub(super) fn query(items: &IShellItemArray, flags: u32) -> Result<Self> {
        // Keep each queried menu alive with its owner until invocation on this STA.
        unsafe {
            let context: IContextMenu = items.BindToHandler(None, &BHID_SFUIObject)?;
            let menu = windows::checked::create_popup_menu()?;
            context
                .QueryContextMenu(
                    *menu,
                    0,
                    1,
                    LAST_SHELL_MENU_COMMAND_ID,
                    flags | CMF_CANRENAME,
                )
                .ok()?;
            Ok(Self { context, menu })
        }
    }

    fn handler(items: &IShellItemArray, clsid: &GUID) -> Option<Self> {
        use windows::Win32::{
            System::Com::IDataObject,
            UI::Shell::{BHID_DataObject, IShellExtInit},
        };
        unsafe {
            let data: IDataObject = items.BindToHandler(None, &BHID_DataObject).ok()?;
            let init: IShellExtInit = CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER).ok()?;
            init.Initialize(None, &data, None).ok()?;
            let context = init.cast::<IContextMenu>().ok()?;
            let menu = windows::checked::create_popup_menu().ok()?;
            context
                .QueryContextMenu(*menu, 0, 1, LAST_SHELL_MENU_COMMAND_ID, CMF_NORMAL)
                .ok()
                .ok()?;
            Some(Self { context, menu })
        }
    }

    // Some handlers explicitly offer nothing for a multi-selection. A
    // failed query or an unreadable row must still trigger the fallback.
    fn empty_for_multiple(&self, items: &IShellItemArray) -> bool {
        unsafe { GetMenuItemCount(Some(*self.menu)) == 0 && items.GetCount().is_ok_and(|n| n > 1) }
    }

    fn rows(&self) -> Vec<RawMenuItem> {
        inspect_hmenu(&self.context, *self.menu, 0)
    }
}

pub(super) const LOCATION_VERBS: &[&str] = &[
    "opencontaining",
    "openlocation",
    "findtarget",
    "openfilelocation",
];

pub(super) struct SelectionCommands {
    pub(super) selection_menu: ShellMenu,
    pub(super) file_menu: Option<ShellMenu>,
    pub(super) handlers: Vec<ShellMenu>,
    pub(super) raw_items: Vec<RawMenuItem>,
}

impl SelectionCommands {
    fn split(
        selection_menu: ShellMenu,
        operations: ShellMenu,
        raw_items: Vec<RawMenuItem>,
    ) -> Self {
        Self {
            selection_menu,
            file_menu: Some(operations),
            handlers: Vec::new(),
            raw_items,
        }
    }

    // Every verb offset belongs to the context that returned it. Require a
    // distinct context before merging the filesystem operations into the rows.
    fn with_file_operations(
        items: &IShellItemArray,
        verbs: ShellMenu,
        rows: Vec<RawMenuItem>,
        single: bool,
    ) -> Option<Self> {
        let file = ShellMenu::query(items, CMF_NOVERBS).ok()?;
        if file.context == verbs.context {
            return None;
        }
        let rows = merge_file_operations(rows, file.rows(), single)?;
        Some(Self::split(verbs, file, rows))
    }

    // Every handler numbers its own verbs from zero. Keep the owning context
    // alive and distinguish its offsets, including those in lazy cascades.
    fn add_handler(&mut self, handler: ShellMenu, mut row: RawMenuItem) {
        fn assign(row: &mut RawMenuItem, menu: usize) {
            if let Some(MenuOffset::Selection(offset)) = row.offset {
                row.offset = Some(MenuOffset::Handler { menu, offset });
            }
            for child in &mut row.children {
                assign(child, menu);
            }
        }
        assign(&mut row, self.handlers.len());
        self.handlers.push(handler);
        self.raw_items.push(row);
    }

    fn add_verb(&mut self, items: &IShellItemArray, key: &str, verbs: &[&str]) -> Option<()> {
        if find_raw_by_verb(&self.raw_items, verbs).is_some() {
            return None;
        }
        let handler = ShellMenu::handler(items, &handler_class(key)?)?;
        let mut rows = handler.rows();
        let [row] = rows.as_slice() else { return None };
        if row.offset.is_none()
            || row.label.is_empty()
            || !row.submenu.0.is_null()
            || find_raw_by_verb(&rows, verbs).is_none()
        {
            return None;
        }
        self.add_handler(handler, rows.pop()?);
        Some(())
    }

    // CMF_VERBSONLY omits the permissions cascade. Keep the registered
    // handler alive, including the owner of each lazy submenu offset.
    fn add_folder_permissions(&mut self, items: &IShellItemArray) -> Option<()> {
        const SHARING: GUID = GUID::from_u128(0xf81e9010_6ea4_11ce_a7ff_00aa003ca9f6);
        if handler_class(r"Directory\shellex\ContextMenuHandlers\Sharing")? != SHARING {
            return None;
        }
        let sharing = ShellMenu::handler(items, &SHARING)?;
        if sharing.empty_for_multiple(items) {
            return Some(());
        }
        let mut rows = sharing.rows();
        let mut row = rows.swap_remove(find_share_with_index(&rows)?);
        populate_lazy_submenu(&sharing.context, &mut row);
        if row.children.is_empty() {
            return None;
        }
        self.add_handler(sharing, row);
        Some(())
    }
}

fn handler_class(key: &str) -> Option<GUID> {
    let key = Key::classes(key)?;
    parse_guid(&key.string("")?)
}

// Read the stored path without Resolve, which could search for a missing
// target, access a network share or put up UI during a right-click.
fn links_to_executable(items: &IShellItemArray) -> Option<bool> {
    use windows::Win32::UI::Shell::IShellLinkW;
    const SLGP_RAWPATH: u32 = 4;
    let mut target = [0u16; 260];
    unsafe {
        let item = items.GetItemAt(0).ok()?;
        if item.GetAttributes(SFGAO_LINK).ok()?.0 & SFGAO_LINK.0 == 0 {
            return None;
        }
        let link: IShellLinkW = item.BindToHandler(None, &BHID_SFUIObject).ok()?;
        link.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH)
            .ok()?;
    }
    let end = target.iter().position(|&ch| ch == 0)?;
    let path = String::from_utf16(&target[..end]).ok()?;
    Some(Path::new(&path).extension()?.eq_ignore_ascii_case("exe"))
}

// Both application and folder menus depend on a localized default Open
// and a second, distinct command. Fall back if either binding is ambiguous.
fn default_verbs(
    items: &IShellItemArray,
    required: &[&str],
) -> Option<(ShellMenu, Vec<RawMenuItem>)> {
    let verbs = ShellMenu::query(items, CMF_DEFAULTONLY | CMF_VERBSONLY).ok()?;
    let rows = verbs.rows();
    let open = find_raw_by_verb(&rows, &["open"])?;
    let other = find_raw_by_verb(&rows, required)?;
    if !open.is_default
        || open.offset == other.offset
        || [open, other]
            .iter()
            .any(|row| row.offset.is_none() || row.label.is_empty())
    {
        return None;
    }
    Some((verbs, rows))
}

// Only the compact menu uses this subset. Ask for the native default verbs and
// the two missing Shell handlers instead of enumerating all classic extensions.
// If a provider returns a different menu, keep the normal selection query.
fn application_commands(items: &IShellItemArray, shortcut: bool) -> Option<SelectionCommands> {
    if shortcut && !links_to_executable(items)? {
        return None;
    }
    let (verbs, rows) = default_verbs(items, &["runas"])?;
    if rows.len() != 2 {
        return None;
    }
    let mut commands = SelectionCommands::with_file_operations(items, verbs, rows, true)?;
    if shortcut {
        commands.add_verb(
            items,
            r"lnkfile\shellex\ContextMenuHandlers\OpenContainingFolderMenu",
            LOCATION_VERBS,
        )?;
    }
    commands.add_verb(
        items,
        r"exefile\shellex\ContextMenuHandlers\PinToStartScreen",
        &["pintostartscreen", "unpinfromstartscreen"],
    )?;
    Some(commands)
}

pub(super) fn can_split_selection(
    selected: &[ShellIdentity],
    kinds: &[SelectionItemKind],
    include_copy_as_path: bool,
) -> bool {
    if !include_copy_as_path || kinds.is_empty() {
        return false;
    }
    if kinds
        .iter()
        .all(|k| matches!(k, SelectionItemKind::File(_)))
        || kinds.iter().all(SelectionItemKind::is_plain_folder)
    {
        return true;
    }
    // A mixed selection can also use separate verb and file-operation menus.
    // Keep unknown providers, drives and special file types on the full query.
    let Some(parent) = selected
        .first()
        .and_then(ShellIdentity::file_system_path)
        .and_then(Path::parent)
    else {
        return false;
    };
    selected
        .iter()
        .all(|s| s.file_system_path().and_then(Path::parent) == Some(parent))
        && kinds.iter().all(|k| {
            k.is_plain_folder() || supports_document_query(k) || k.file_extension() == Some(".lnk")
        })
}

// The compact menu binds packaged commands itself. On a folder-led
// selection avoid loading the same extensions through the classic menu.
// If the default provider cannot supply the native verbs, use the normal
// selection query, preserving localized titles, enabled state and offsets.
fn folder_commands(items: &IShellItemArray, single: bool) -> Option<SelectionCommands> {
    const PIN_KEY: &str = r"Folder\shellex\ContextMenuHandlers\PinToStartScreen";
    let (verbs, rows) = default_verbs(items, &["pintohome", "unpinfromhome"])?;
    let mut commands = SelectionCommands::with_file_operations(items, verbs, rows, single)?;
    if single {
        commands.add_verb(
            items,
            PIN_KEY,
            &["pintostartscreen", "unpinfromstartscreen"],
        )?;
    } else {
        // Windows' Start handler rejects multi-selection. Only skip it
        // for that known registration. Other providers need their own query.
        const PIN_TO_START: GUID = GUID::from_u128(0x470c0ebd_5d73_4d58_9ced_e91e22e23282);
        if handler_class(PIN_KEY)? != PIN_TO_START {
            return None;
        }
    }
    Some(commands)
}

fn default_selection_commands(
    items: &IShellItemArray,
    kinds: &[SelectionItemKind],
) -> Option<SelectionCommands> {
    if let [kind] = kinds
        && let Some(ext @ (".lnk" | ".exe")) = kind.file_extension()
        && let Some(commands) = application_commands(items, ext == ".lnk")
    {
        return Some(commands);
    }
    if kinds
        .first()
        .is_some_and(SelectionItemKind::is_plain_folder)
        && let Some(folder) = folder_commands(items, kinds.len() == 1)
    {
        return Some(folder);
    }
    if kinds.iter().all(supports_document_query)
        && let Some(menu) = document_commands(items, kinds)
    {
        return Some(menu);
    }
    association_commands(items, kinds)
}

fn split_selection_commands(
    items: &IShellItemArray,
    kinds: &[SelectionItemKind],
    named_extensions: bool,
) -> Option<SelectionCommands> {
    // CMF_DEFAULTONLY skips ExplorerCommandHandler verbs. Let Shell evaluate
    // the registered verbs on the selection without activating them by hand.
    let mut commands = if named_extensions {
        association_commands(items, kinds)?
    } else {
        default_selection_commands(items, kinds)?
    };
    if kinds.iter().all(SelectionItemKind::is_directory)
        && find_share_with_index(&commands.raw_items).is_none()
    {
        commands.add_folder_permissions(items)?;
    }
    Some(commands)
}

pub(super) fn host_commands(
    items: &IShellItemArray,
    kinds: &[SelectionItemKind],
    split: bool,
    named_extensions: bool,
) -> Result<SelectionCommands> {
    if split && let Some(commands) = split_selection_commands(items, kinds, named_extensions) {
        return Ok(commands);
    }
    let selection_menu = ShellMenu::query(items, CMF_NORMAL)?;
    let raw_items = selection_menu.rows();
    Ok(SelectionCommands {
        selection_menu,
        file_menu: None,
        handlers: Vec::new(),
        raw_items,
    })
}

pub(super) fn image_extension(kinds: &[SelectionItemKind]) -> Option<&str> {
    let [kind] = kinds else { return None };
    kind.file_extension().filter(|ext| is_image_type(ext))
}

fn is_image_type(ext: &str) -> bool {
    matches!(
        ext,
        ".png" | ".jpg" | ".jpeg" | ".bmp" | ".gif" | ".webp" | ".tif" | ".tiff"
    )
}

fn text_extension(ext: &str) -> bool {
    [
        "txt", "md", "csv", "log", "json", "xml", "ini", "yaml", "yml",
    ]
    .iter()
    .any(|name| ext.eq_ignore_ascii_case(name))
}

fn supports_document_query(kind: &SelectionItemKind) -> bool {
    // Default handlers can omit special verbs such as Extract All and Mount.
    // Keep unknown types on the complete verb path.
    kind.file_extension()
        .is_some_and(|ext| is_image_type(ext) || ext.strip_prefix('.').is_some_and(text_extension))
}

// A document-led selection can also contain ordinary folders. Leave images
// (Print), shortcuts (Open file location) and folder-led menus (Pin to Start)
// entirely in the host, including their extension discovery.
pub(super) fn document_candidates(selected: &[ShellIdentity], include_copy_as_path: bool) -> bool {
    include_copy_as_path
        && !selected.is_empty()
        && selected.iter().enumerate().all(|(index, id)| {
            let Some(path) = id.file_system_path() else {
                return false;
            };
            match path.extension() {
                Some(ext) => ext.to_str().is_some_and(text_extension),
                None => index != 0,
            }
        })
}

pub(super) fn document_kinds(kinds: &[SelectionItemKind]) -> bool {
    kinds.first().is_some_and(supports_document_query)
        && kinds
            .iter()
            .all(|k| k.is_plain_folder() || supports_document_query(k))
}

fn association_commands(
    items: &IShellItemArray,
    kinds: &[SelectionItemKind],
) -> Option<SelectionCommands> {
    let shortcut = matches!(kinds, [kind] if kind.extension() == Some(".lnk"));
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
    SelectionCommands::with_file_operations(items, verbs, rows, kinds.len() == 1)
}

// Display localized association verbs from the default handler. The second
// context supplies file operations and lets us check for missing special verbs.
pub(super) fn document_commands(
    items: &IShellItemArray,
    kinds: &[SelectionItemKind],
) -> Option<SelectionCommands> {
    let single = kinds.len() == 1;
    let image = image_extension(kinds).is_some();
    let verbs = ShellMenu::query(items, CMF_DEFAULTONLY | CMF_VERBSONLY).ok()?;
    let mut rows = verbs.rows();
    let open = find_raw_by_verb(&rows, &["open"])?;
    if !open.is_default || open.offset.is_none() || open.label.is_empty() {
        return None;
    }
    let open_with = find_open_with_index(&rows);
    if single && open_with.is_none() {
        return None;
    }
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
            let mui = command_store_key("Windows.print")?.string("MUIVerb")?;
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
            || !rows[index]
                .children
                .iter()
                .any(|child| child.offset.is_some() && !child.label.is_empty())
        {
            return None;
        }
    }
    Some(SelectionCommands::split(verbs, operations, rows))
}

fn document_verbs_complete(rows: &[RawMenuItem], operations: &[RawMenuItem], image: bool) -> bool {
    // Invoke-optimized providers may return untranslated canonical names.
    // Fall back if the localized menu would lose a verb or its enabled state.
    if find_raw_by_verb(
        operations,
        &[
            "runas",
            "opennewwindow",
            "pintostartscreen",
            "unpinfromstartscreen",
            "pintohome",
            "unpinfromhome",
            "extract",
            "mount",
            "Windows.Play",
            "empty",
            "manage",
            "eject",
        ],
    )
    .is_some()
        || find_raw_by_verb(operations, LOCATION_VERBS).is_some()
    {
        return false;
    }
    ["edit", "print"].iter().all(|&name| {
        let Some(op) = find_raw_by_verb(operations, &[name]) else {
            return true;
        };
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
        r.verb
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case(name))
    })?;
    let mut row = operations.swap_remove(idx);
    let MenuOffset::Selection(index) = row.offset? else {
        return None;
    };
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
