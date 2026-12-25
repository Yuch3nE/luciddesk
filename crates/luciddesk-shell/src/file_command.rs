//! Canonical Shell verbs preserve Explorer clipboard formats and file dialogs.
use luciddesk_core::ShellIdentity;
use std::{cell::RefCell, rc::Rc};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, S_OK},
        System::{Com::IDataObject, Ole::OleFlushClipboard},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Interface, PCSTR, PCWSTR, PSTR, Result},
};

thread_local! {
    static FILE_CLIPBOARD: RefCell<Option<IDataObject>> = const { RefCell::new(None) };
}

fn is_current_file_clipboard(data: &IDataObject) -> bool {
    // S_FALSE also succeeds as an HRESULT, but means ownership has changed.
    let code = unsafe { windows_sys::Win32::System::Ole::OleIsCurrentClipboard(data.as_raw()) };
    code == S_OK.0
}

/// Persists the current file clipboard, if owned by this STA, before OLE teardown.
pub fn flush_file_clipboard() {
    while let Ok(Some(data)) = FILE_CLIPBOARD.try_with(RefCell::take) {
        if is_current_file_clipboard(&data) {
            let _ = unsafe { OleFlushClipboard() };
        }
    }
}

// Only an explicit Windows cancellation is benign. Do not hide generic E_ABORT,
// permission failures or an extension's unknown error as user cancellation.
pub(crate) fn command_completed(result: Result<()>) -> Result<bool> {
    let win32_cancelled = windows::Win32::Foundation::ERROR_CANCELLED.to_hresult();
    match result {
        Ok(()) => Ok(true),
        Err(error) if error.code() == COPYENGINE_E_USER_CANCELLED || error.code() == win32_cancelled => {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

// PerformOperations may fail or be cancelled after recycling part of a batch.
// Reconcile the namespace at completion, independently of panel/icon visibility,
// and preserve the original operation result if this best-effort update fails.
fn recycling_completed(result: Result<()>, refresh: impl FnOnce() -> Result<()>) -> Result<bool> {
    if let Err(error) = refresh() {
        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Debug,
            "shell.file-operation", &format!("Recycle namespace reconciliation failed: {error}"));
    }
    command_completed(result)
}

fn refresh_recycle_namespace() -> Result<()> {
    unsafe {
        let item: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let view: IShellView = item.BindToHandler(None, &BHID_SFViewObject)?;
        view.Refresh()
    }
}

pub(crate) fn file_command_completed(command: FileCommand, result: Result<()>) -> Result<bool> {
    if command == FileCommand::Delete {
        recycling_completed(result, refresh_recycle_namespace)
    } else {
        command_completed(result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FileCommand {
    Copy,
    Cut,
    Paste,
    Delete,
}

impl FileCommand {
    fn verb(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Cut => "cut",
            Self::Paste => "paste",
            Self::Delete => "delete",
        }
    }
}

/// Copies filesystem items using Windows conflict and progress dialogs.
/// # Errors
/// Returns a Shell error if sources, destination or copy operation fail.
pub fn copy_to_folder(
    owner: HWND,
    selected: &[ShellIdentity],
    destination: &std::path::Path,
) -> Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    if selected.is_empty() {
        return Ok(());
    }
    unsafe {
        let target: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(destination.as_os_str()), None)?;
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        operation.SetOwnerWindow(owner)?;
        operation.SetOperationFlags(FOF_ALLOWUNDO)?;
        operation.CopyItems(&shell_items(selected)?, &target)?;
        command_completed(operation.PerformOperations())?;
    }
    Ok(())
}

/// Pastes into this exact folder; missing folders never fall back to Desktop.
/// # Errors
/// Returns errors opening the destination or invoking the clipboard command.
pub fn paste_into_folder(owner: HWND, destination: &std::path::Path) -> Result<bool> {
    unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(destination.as_os_str()), None)?;
        paste_into_item(owner, &item)
    }
}

// Background menus can omit Paste from GetCommandString; invoke its canonical verb.
fn paste_into_item(owner: HWND, item: &IShellItem) -> Result<bool> {
    unsafe {
        let folder: IShellFolder = item.BindToHandler(None, &BHID_SFObject)?;
        let context: IContextMenu = folder.CreateViewObject(owner)?;
        let menu = Menu(windows::checked::create_popup_menu()?);
        context
            .QueryContextMenu(menu.0, 0, 1, 0x7fff, CMF_NORMAL)
            .ok()?;
        let info = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd: owner,
            lpVerb: PCSTR(b"paste\0".as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        command_completed(context.InvokeCommand(&info))
    }
}

/// The Shell data object and drag loop for an outgoing file drop.
pub struct FileDrag(windows::Win32::System::Com::IDataObject);

impl FileDrag {
    /// Creates a native Shell data object from the selected items.
    /// # Errors
    /// Returns an error if the Shell cannot bind the selection as a data object.
    pub fn new(selected: &[ShellIdentity]) -> Result<Self> {
        unsafe { shell_items(selected)?.BindToHandler(None, &BHID_DataObject).map(Self) }
    }

    #[must_use]
    pub fn data(&self) -> &windows::Win32::System::Com::IDataObject {
        &self.0
    }

    /// Runs the native drag loop with the Shell's default drop source.
    /// # Errors
    /// Returns an error if the Shell cannot run the drag.
    pub fn run(&self, owner: HWND, image: Option<&crate::FileDragImage>) -> Result<()> {
        self.run_with_source(owner, image, None)
    }

    /// Runs the Shell file drag with an optional caller-provided drop source.
    /// # Errors
    /// Returns an error if the Shell cannot run the drag.
    pub fn run_with_source(
        &self,
        owner: HWND,
        image: Option<&crate::FileDragImage>,
        source: Option<&windows::Win32::System::Ole::IDropSource>,
    ) -> Result<()> {
        use windows::Win32::System::Ole::*;
        // A preview failure must not prevent the underlying file operation.
        let _image_helper = image.and_then(|image| image.initialize(self.data()).ok());
        unsafe {
            SHDoDragDrop(
                Some(owner),
                self.data(),
                source,
                DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK,
            )?;
        }
        Ok(())
    }
}

/// Starts a native file drag; Explorer determines destination copy/move semantics.
/// # Errors
/// Returns errors creating the Shell data object or starting the drag loop.
pub fn drag_file_items(
    owner: HWND,
    selected: &[ShellIdentity],
    image: Option<&crate::FileDragImage>,
) -> Result<()> {
    if selected.is_empty() {
        return Ok(());
    }
    FileDrag::new(selected)?.run(owner, image)
}

struct MenuMessageState {
    context: IContextMenu,
}

pub(super) struct MenuMessages {
    state: Rc<MenuMessageState>,
    owner: HWND,
}

impl MenuMessages {
    pub(super) fn install(owner: HWND, context: &IContextMenu) -> Result<Self> {
        let state = Rc::new(MenuMessageState {
            context: context.clone(),
        });
        // Use the address of the owned reference as the subclass ID. A stale
        // guard cannot detach another registration on a reused owner HWND.
        let registered = Rc::into_raw(Rc::clone(&state));
        if unsafe {
            windows_sys::Win32::UI::Shell::SetWindowSubclass(
                owner.0,
                Some(menu_messages),
                registered as usize,
                registered as usize,
            )
        } == 0
        {
            let error = windows::core::Error::from_thread();
            unsafe { drop(Rc::from_raw(registered)) };
            return Err(error);
        }
        Ok(Self { state, owner })
    }
}

impl Drop for MenuMessages {
    fn drop(&mut self) {
        unsafe {
            detach_menu_messages(self.owner.0, Rc::as_ptr(&self.state));
        }
    }
}

unsafe fn detach_menu_messages(
    hwnd: windows_sys::Win32::Foundation::HWND,
    registered: *const MenuMessageState,
) {
    unsafe {
        if windows_sys::Win32::UI::Shell::RemoveWindowSubclass(
            hwnd,
            Some(menu_messages),
            registered as usize,
        ) != 0
        {
            drop(Rc::from_raw(registered));
        }
    }
}

unsafe extern "system" fn menu_messages(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _id: usize,
    data: usize,
) -> isize {
    unsafe {
        let registered = data as *const MenuMessageState;
        Rc::increment_strong_count(registered);
        let state = Rc::from_raw(registered);
        if msg == WM_NCDESTROY {
            detach_menu_messages(hwnd, registered);
        }
        if let Some(result) = luciddesk_menu::dispatch_shell_menu_message(&state.context, msg, wp, lp) {
            return result;
        }
        windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, msg, wp, lp)
    }
}

pub(super) const LAST_SHELL_MENU_COMMAND_ID: u32 = 0x7fff;

pub(super) fn shell_menu_command_offset(chosen: i32) -> Option<usize> {
    (1..=LAST_SHELL_MENU_COMMAND_ID as i32)
        .contains(&chosen)
        .then(|| chosen as usize - 1)
}

/// Shows the local filesystem menu. Returns true for inline rename.
/// # Errors
/// Returns errors creating the Shell menu or invoking its selected command.
pub fn show_file_items_menu(
    owner: HWND,
    selected: &[ShellIdentity],
    point: POINT,
    open_location_label: &str,
) -> Result<bool> {
    show_local_classic_menu(owner, selected, point, open_location_label, || Ok(()))?
        .finish(owner, selected)
}

/// Shows the classic menu directly or after the compact menu closes.
/// Prefers Explorer and falls back to [`show_file_items_menu`] when unavailable.
/// Only the local fallback can return true for inline rename.
///
/// # Errors
/// Returns errors invoking a command or displaying the fallback menu.
pub fn show_more_options(
    owner: HWND,
    selected: &[ShellIdentity],
    point: POINT,
    open_location_label: &str,
) -> Result<bool> {
    show_classic_on_sta(owner, selected, point, open_location_label)?.finish(owner, selected)
}

/// Work remaining on the pane's UI thread after a classic menu closes.
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum ClassicMenuAction {
    Done,
    Rename,
    Clipboard(FileCommand),
}

impl ClassicMenuAction {
    fn finish(self, owner: HWND, selected: &[ShellIdentity]) -> Result<bool> {
        if let Self::Clipboard(command) = self {
            invoke_file_commands(owner, selected, command)?;
        }
        Ok(self == Self::Rename)
    }
}

pub(super) fn clipboard_verb(verb: Option<&str>) -> Option<FileCommand> {
    [FileCommand::Copy, FileCommand::Cut]
        .into_iter()
        .find(|command| verb.is_some_and(|v| v.eq_ignore_ascii_case(command.verb())))
}

/// Show the classic menu on a menu STA, leaving clipboard and rename work to the UI.
/// # Errors
/// Returns errors displaying the menu or invoking the selected command.
pub fn show_classic_on_sta(
    owner: HWND,
    selected: &[ShellIdentity],
    point: POINT,
    open_location_label: &str,
) -> Result<ClassicMenuAction> {
    if try_show_explorer_menu(owner, selected, point)? {
        return Ok(ClassicMenuAction::Done);
    }
    show_local_classic_menu(owner, selected, point, open_location_label, || Ok(()))
}

/// Only an unavailable Explorer site should lead to a second, local attempt.
/// Cancellation and successful invocation both count as handled.
///
/// # Errors
/// Returns an error on reentry or a failed Explorer operation.
pub fn try_show_explorer_menu(owner: HWND, selected: &[ShellIdentity], point: POINT) -> Result<bool> {
    if selected.is_empty() {
        return Ok(true);
    }
    let _active = crate::native_menu::ActiveMenu::acquire()?;
    crate::native_menu::expanded::try_show(owner, selected, point)
}

/// A stationary pointer may never receive `WM_SETCURSOR` during menu handoff.
/// Only reset temporary busy cursors on the calling input queue. Preserve
/// hidden, text, resize and custom pointers for keyboard-initiated menus.
pub fn clear_file_menu_busy_cursor() {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursor, IDC_APPSTARTING, IDC_ARROW, IDC_WAIT, LoadCursorW, SetCursor,
    };
    unsafe {
        let cursor = GetCursor();
        if !cursor.is_null()
            && (cursor == LoadCursorW(null_mut(), IDC_WAIT)
                || cursor == LoadCursorW(null_mut(), IDC_APPSTARTING))
        {
            let arrow = LoadCursorW(null_mut(), IDC_ARROW);
            if !arrow.is_null() {
                SetCursor(arrow);
            }
        }
    }
}

// SetWindowSubclass and TrackPopupMenuEx need a same-thread owner. Only
// attach to the pane's input queue after Shell has finished building the menu.
pub(super) struct PopupOwner(pub(super) windows_sys::Win32::Foundation::HWND);

impl PopupOwner {
    pub(super) fn for_thread(owner: HWND) -> Result<Option<Self>> {
        use windows_sys::Win32::{
            System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::{CreateWindowExW, GetWindowThreadProcessId, WS_POPUP},
        };
        unsafe {
            let thread = GetWindowThreadProcessId(owner.0, std::ptr::null_mut());
            if thread == 0 {
                return Err(windows::core::Error::from_thread());
            }
            if thread == GetCurrentThreadId() {
                return Ok(None);
            }
            let hwnd = CreateWindowExW(
                0, windows_sys::w!("STATIC"), std::ptr::null(), WS_POPUP, 0, 0, 0, 0,
                owner.0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            Ok(Some(Self(hwnd)))
        }
    }
}

impl Drop for PopupOwner {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.0); }
    }
}

/// Display a local popup on the calling STA, including the isolated menu host.
/// Report readiness before entering the unbounded modal loop.
///
/// # Errors
/// Returns menu construction, readiness callback, or command invocation errors.
pub fn show_local_classic_menu(
    owner: HWND,
    selected: &[ShellIdentity],
    point: POINT,
    open_location_label: &str,
    ready: impl FnOnce() -> Result<()>,
) -> Result<ClassicMenuAction> {
    if selected.is_empty() {
        return Ok(ClassicMenuAction::Done);
    }
    let _active = crate::native_menu::ActiveMenu::acquire()?;
    let theme = luciddesk_menu::apply_scoped_theme(owner.0);
    unsafe {
        let context: IContextMenu = shell_items(selected)?.BindToHandler(None, &BHID_SFUIObject)?;
        let menu = Menu(windows::checked::create_popup_menu()?);
        context
            .QueryContextMenu(
                menu.0,
                0,
                1,
                LAST_SHELL_MENU_COMMAND_ID,
                CMF_NORMAL | CMF_CANRENAME,
            )
            .ok()?;
        add_location_command(menu.0, selected, open_location_label)?;
        clear_file_menu_busy_cursor();
        let proxy = PopupOwner::for_thread(owner)?;
        let on_worker = proxy.is_some();
        let popup = proxy.as_ref().map_or(owner, |window| HWND(window.0));
        let messages = MenuMessages::install(popup, &context)?;
        let frame = luciddesk_menu::MenuFrame::install_with_theme(
            owner.0,
            windows_sys::Win32::Foundation::POINT { x: point.x, y: point.y },
            theme.as_ref(),
        );
        ready()?;
        let chosen = TrackPopupMenuEx(
            menu.0,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            point.x,
            point.y,
            popup,
            None,
        )
        .0;
        let command = shell_menu_command_offset(chosen)
            .map(|offset| (offset, menu_invocation(owner, offset, Some(point))));
        drop(frame);
        drop(messages);
        drop(proxy);
        drop(theme);
        if chosen as usize == OPEN_LOCATION {
            open_location(&selected[0])?;
            return Ok(ClassicMenuAction::Done);
        }
        let Some((offset, command)) = command else {
            return Ok(ClassicMenuAction::Done);
        };
        let verb = canonical_verb(&context, offset);
        if selected.len() == 1
            && verb.as_deref().is_some_and(|verb| verb.eq_ignore_ascii_case("rename"))
        {
            return Ok(ClassicMenuAction::Rename);
        }
        // The cached menu STA can exit after five seconds. Keep clipboard
        // ownership on the long-lived UI apartment as in the compact menu.
        if on_worker && let Some(command) = clipboard_verb(verb.as_deref()) {
            return Ok(ClassicMenuAction::Clipboard(command));
        }
        let result = context.InvokeCommand((&raw const command).cast());
        if verb.as_deref().is_some_and(|verb| verb.eq_ignore_ascii_case("delete")) {
            file_command_completed(FileCommand::Delete, result)?;
        } else {
            command_completed(result)?;
        }
        Ok(ClassicMenuAction::Done)
    }
}

pub(super) fn menu_invocation(
    owner: HWND,
    offset: usize,
    point: Option<POINT>,
) -> CMINVOKECOMMANDINFOEX {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT},
        WindowsAndMessaging::GetWindowThreadProcessId,
    };
    let mut flags = SEE_MASK_UNICODE;
    // A disposable host must not exit while Shell is still starting the verb.
    let mut owner_pid = 0;
    if unsafe { GetWindowThreadProcessId(owner.0, &raw mut owner_pid) } != 0
        && owner_pid != std::process::id()
    {
        flags |= SEE_MASK_NOASYNC;
    }
    if point.is_some() {
        flags |= CMIC_MASK_PTINVOKE;
        if unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0 {
            flags |= CMIC_MASK_SHIFT_DOWN;
        }
        if unsafe { GetKeyState(i32::from(VK_CONTROL)) } < 0 {
            flags |= CMIC_MASK_CONTROL_DOWN;
        }
    }
    CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: flags,
        hwnd: owner,
        lpVerb: PCSTR(offset as *const u8),
        lpVerbW: PCWSTR(offset as *const u16),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: point.unwrap_or_default(),
        ..Default::default()
    }
}

pub(crate) fn canonical_verb(context: &IContextMenu, offset: usize) -> Option<String> {
    let mut wide = [0u16; 256];
    if unsafe {
        context.GetCommandString(
            offset, GCS_VERBW, None, PSTR(wide.as_mut_ptr().cast()), wide.len() as u32,
        )
    }.is_ok()
        && let Some(end) = wide.iter().position(|&unit| unit == 0).filter(|&end| end != 0)
        && let Ok(verb) = String::from_utf16(&wide[..end])
    {
        return Some(verb);
    }

    let mut ansi = [0u8; 256];
    unsafe {
        context.GetCommandString(offset, GCS_VERBA, None, PSTR(ansi.as_mut_ptr()), ansi.len() as u32)
    }.ok()?;
    let end = ansi.iter().position(|&byte| byte == 0).filter(|&end| end != 0)?;
    // The canonical verbs we recognize contain only ASCII.
    std::str::from_utf8(&ansi[..end]).ok().map(str::to_owned)
}

// Outside the range assigned to Shell extensions by QueryContextMenu.
const OPEN_LOCATION: usize = 0x8000;

pub(crate) fn normalize_menu_label(label: &str) -> String {
    let without_hotkey = label.split('\t').next().unwrap_or(label).replace('&', "");
    let trimmed = without_hotkey.trim();
    let stripped = trimmed
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .filter(|(_, key)| key.len() == 1 && key.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map_or(trimmed, |(prefix, _)| prefix.trim_end());
    stripped.to_lowercase()
}

fn menu_item_is_separator(menu: HMENU, position: u32) -> bool {
    let mut item = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_FTYPE,
        ..Default::default()
    };
    unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }.is_ok()
        && (item.fType & MFT_SEPARATOR).0 != 0
}

fn menu_has_label(menu: HMENU, label: &str) -> bool {
    const MIIM_STRING_FLAG: MENU_ITEM_MASK = MENU_ITEM_MASK(0x0000_0040);
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if count <= 0 {
        return false;
    }
    let target = normalize_menu_label(label);
    for position in 0..count as u32 {
        let mut item = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STRING_FLAG,
            ..Default::default()
        };
        if !unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }.is_ok()
            || (item.fType & MFT_SEPARATOR).0 != 0
            || item.cch == 0
        {
            continue;
        }
        let mut buffer = vec![0u16; item.cch as usize + 1];
        item.dwTypeData = windows::core::PWSTR(buffer.as_mut_ptr());
        item.cch += 1;
        if unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }.is_ok() {
            let text = String::from_utf16_lossy(&buffer[..item.cch as usize]);
            if normalize_menu_label(&text) == target {
                return true;
            }
        }
    }
    false
}

fn add_location_command(menu: HMENU, selected: &[ShellIdentity], label: &str) -> Result<()> {
    if selected.len() != 1 {
        return Ok(());
    }
    let Some(path) = selected[0]
        .file_system_path()
        .filter(|path| path.parent().is_some())
    else {
        return Ok(());
    };
    // Shell shortcuts already provide a native "Open file location" pointing to
    // the shortcut target; skip injecting a conflicting same-named entry.
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        || menu_has_label(menu, label)
    {
        return Ok(());
    }
    unsafe {
        let count = GetMenuItemCount(Some(menu)).max(0) as u32;
        let insert_at = 1.min(count);
        let needs_separator = insert_at < count && !menu_item_is_separator(menu, insert_at);
        let label = HSTRING::from(label);
        InsertMenuW(menu, insert_at, MF_BYPOSITION | MF_STRING, OPEN_LOCATION, &label)?;
        if needs_separator {
            InsertMenuW(menu, insert_at + 1, MF_BYPOSITION | MF_SEPARATOR, 0, None)?;
        }
    }
    Ok(())
}

fn find_menu_command(
    menu: HMENU,
    last_id: u32,
    matches: &mut impl FnMut(usize) -> bool,
) -> Result<Option<(usize, bool)>> {
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if count < 0 {
        return Err(windows::core::Error::from_thread());
    }
    for position in 0..count as u32 {
        let mut item = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_SUBMENU,
            ..Default::default()
        };
        unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }?;
        if (item.fType & MFT_SEPARATOR).0 != 0 {
            continue;
        }
        let enabled = (item.fState & (MFS_DISABLED | MFS_GRAYED)).0 == 0;
        if !item.hSubMenu.0.is_null() {
            if let Some((offset, child_enabled)) = find_menu_command(item.hSubMenu, last_id, matches)? {
                return Ok(Some((offset, enabled && child_enabled)));
            }
        } else if (1..=last_id).contains(&item.wID) {
            let offset = item.wID as usize - 1;
            if matches(offset) {
                return Ok(Some((offset, enabled)));
            }
        }
    }
    Ok(None)
}

pub(crate) fn open_location(identity: &ShellIdentity) -> Result<()> {
    // Passing the item's full PIDL with no child array opens its parent and
    // selects the item, including a folder or shortcut itself (not its target).
    unsafe {
        let item = shell_item(identity)?;
        let pidl = SHGetIDListFromObject(&item)?;
        let result = SHOpenFolderAndSelectItems(pidl, None, 0);
        windows::Win32::System::Com::CoTaskMemFree(Some(pidl.cast()));
        result
    }
}

pub(super) struct Menu(pub(super) HMENU);
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub(crate) fn shell_item(identity: &ShellIdentity) -> Result<IShellItem> {
    let name = HSTRING::from(identity.activation_name());
    unsafe { SHCreateItemFromParsingName(&name, None) }
}

pub(crate) fn shell_items(selected: &[ShellIdentity]) -> Result<IShellItemArray> {
    struct Pidl(*mut Common::ITEMIDLIST);
    impl Drop for Pidl {
        fn drop(&mut self) {
            unsafe {
                windows::Win32::System::Com::CoTaskMemFree(Some(self.0.cast()));
            }
        }
    }
    unsafe {
        let pidls: Vec<_> = selected
            .iter()
            .map(|identity| {
                let item = shell_item(identity)?;
                SHGetIDListFromObject(&item).map(Pidl)
            })
            .collect::<Result<_>>()?;
        let pointers: Vec<_> = pidls.iter().map(|pidl| pidl.0.cast_const()).collect();
        SHCreateShellItemArrayFromIDLists(&pointers)
    }
}

fn invoke_with_shell_items(
    owner: HWND,
    selected: &[ShellIdentity],
    command: FileCommand,
) -> Result<bool> {
    use windows::Win32::System::{
        Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC,
            STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
        },
        DataExchange::RegisterClipboardFormatW,
        Memory::{GlobalLock, GlobalUnlock},
        Ole::{
            DROPEFFECT_COPY, DROPEFFECT_MOVE, OleSetClipboard, ReleaseStgMedium,
        },
    };
    unsafe {
        let items = shell_items(selected)?;
        if command == FileCommand::Delete {
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            operation.SetOwnerWindow(owner)?;
            operation
                .SetOperationFlags(FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE)?;
            operation.DeleteItems(&items)?;
            if !file_command_completed(command, operation.PerformOperations())? { return Ok(false); }
            return Ok(!operation.GetAnyOperationsAborted()?.as_bool());
        }
        let data: IDataObject = items.BindToHandler(None, &BHID_DataObject)?;
        let format_id = RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT);
        if format_id == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let memory = windows::checked::movable_global_alloc(size_of::<u32>())?;
        let mut medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: memory },
            ..Default::default()
        };
        let pointer = GlobalLock(memory).cast::<u32>();
        if pointer.is_null() {
            let error = windows::core::Error::from_thread();
            ReleaseStgMedium(&mut medium);
            return Err(error);
        }
        pointer.write(if command == FileCommand::Cut {
            DROPEFFECT_MOVE.0
        } else {
            DROPEFFECT_COPY.0
        });
        let _ = GlobalUnlock(memory);
        let format = FORMATETC {
            cfFormat: format_id as u16,
            dwAspect: DVASPECT_CONTENT.0 as u32,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
            ..Default::default()
        };
        if let Err(error) = data.SetData(&format, &medium, true) {
            ReleaseStgMedium(&mut medium);
            return Err(error);
        }
        OleSetClipboard(&data)?;
        // A nested command may have replaced the clipboard while OLE pumped messages.
        if is_current_file_clipboard(&data) {
            let previous = FILE_CLIPBOARD.replace(Some(data));
            drop(previous);
        }
        Ok(true)
    }
}

/// Store a menu's Cut/Copy data on the long-lived OLE STA. The menu already
/// checked command availability, including for virtual items. Re-querying a
/// single namespace item's full context menu would reload all handlers here.
/// # Errors
/// Returns errors setting the clipboard, or rejects a non-clipboard verb.
pub fn invoke_menu_clipboard(
    owner: HWND,
    selected: &[ShellIdentity],
    command: FileCommand,
) -> Result<bool> {
    if !matches!(command, FileCommand::Copy | FileCommand::Cut) || selected.is_empty() {
        return Err(windows::Win32::Foundation::E_INVALIDARG.into());
    }
    invoke_with_shell_items(owner, selected, command)
}

/// Executes one Shell command for the entire selection, preserving a single
/// clipboard data object and the Shell's batch confirmation/conflict handling.
/// Paste uses a directory only when exactly one directory is selected, otherwise Desktop.
/// Call on the OLE STA without app/model borrows; Shell can pump window messages.
/// # Errors
/// Returns errors from Shell target resolution or command execution.
pub fn invoke_file_commands(
    owner: HWND,
    selected: &[ShellIdentity],
    command: FileCommand,
) -> Result<bool> {
    unsafe {
        if command == FileCommand::Paste {
            let directory = selected.first().filter(|identity| {
                selected.len() == 1
                    && matches!(identity, ShellIdentity::FileSystem { path, .. } if path.is_dir())
            });
            let item = if let Some(identity) = directory {
                shell_item(identity)?
            } else {
                SHGetKnownFolderItem::<IShellItem>(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?
            };
            return paste_into_item(owner, &item);
        }
        let Some(identity) = selected.first() else {
            return Ok(false);
        };
        let file_clipboard = matches!(command, FileCommand::Copy | FileCommand::Cut)
            && matches!(identity, ShellIdentity::FileSystem { .. });
        if selected.len() > 1 || file_clipboard {
            return invoke_with_shell_items(owner, selected, command);
        }
        let context: IContextMenu = shell_item(identity)?.BindToHandler(None, &BHID_SFUIObject)?;
        let menu = Menu(windows::checked::create_popup_menu()?);
        let result = context.QueryContextMenu(menu.0, 0, 1, 0x7fff, CMF_NORMAL);
        result.ok()?;
        let Some((offset, true)) = find_menu_command(menu.0, result.0 as u32 & 0xffff, &mut |offset| {
            canonical_verb(&context, offset)
                .is_some_and(|verb| verb.eq_ignore_ascii_case(command.verb()))
        })? else {
            return Ok(false);
        };
        let info = menu_invocation(owner, offset, None);
        file_command_completed(command, context.InvokeCommand((&raw const info).cast()))
    }
}

#[cfg(test)]
mod tests {
    #[windows::core::implement(IContextMenu)]
    struct VerbProvider(bool);

    impl IContextMenu_Impl for VerbProvider_Impl {
        fn QueryContextMenu(&self, _: HMENU, _: u32, _: u32, _: u32, _: u32) -> windows::core::HRESULT {
            S_OK
        }

        fn InvokeCommand(&self, _: *const CMINVOKECOMMANDINFO) -> Result<()> {
            Ok(())
        }

        fn GetCommandString(&self, _: usize, kind: u32, _: *const u32, text: PSTR, max: u32) -> Result<()> {
            if kind == GCS_VERBW && self.0 {
                let verb: Vec<u16> = "ReNaMe\0".encode_utf16().collect();
                assert!(max as usize >= verb.len());
                unsafe { std::ptr::copy_nonoverlapping(verb.as_ptr(), text.as_ptr().cast(), verb.len()) };
            } else if kind == GCS_VERBA {
                let verb = b"DeLeTe\0";
                assert!(max as usize >= verb.len());
                unsafe { std::ptr::copy_nonoverlapping(verb.as_ptr(), text.as_ptr(), verb.len()) };
            } else {
                return Err(windows::Win32::Foundation::E_NOTIMPL.into());
            }
            Ok(())
        }
    }

    #[test]
    fn menu_clipboard_rejects_other_commands_before_binding_the_selection() {
        let items = [ShellIdentity::Namespace { parsing_name: "::{invalid}".into() }];
        for command in [FileCommand::Paste, FileCommand::Delete] {
            let error = invoke_menu_clipboard(HWND::default(), &items, command).unwrap_err();
            assert_eq!(error.code(), windows::Win32::Foundation::E_INVALIDARG);
        }
    }

    #[test]
    fn canonical_verbs_prefer_unicode_and_fall_back_to_ansi() {
        let unicode: IContextMenu = VerbProvider(true).into();
        let ansi: IContextMenu = VerbProvider(false).into();
        assert!(canonical_verb(&unicode, 0).unwrap().eq_ignore_ascii_case("rename"));
        assert!(canonical_verb(&ansi, 0).unwrap().eq_ignore_ascii_case("delete"));
    }

    #[test]
    fn overlapping_menu_guards_release_only_their_own_subclass_reference() {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

        let context: IContextMenu = VerbProvider(true).into();
        let owner = HWND(unsafe {
            CreateWindowExW(
                0, windows_sys::w!("STATIC"), null(), WS_POPUP, 0, 0, 1, 1,
                null_mut(), null_mut(), null_mut(), null(),
            )
        });
        assert!(!owner.0.is_null());
        assert!(PopupOwner::for_thread(owner).unwrap().is_none());
        let first = MenuMessages::install(owner, &context).unwrap();
        let second = MenuMessages::install(owner, &context).unwrap();
        let old = Rc::downgrade(&first.state);
        let live = Rc::downgrade(&second.state);
        drop(first);
        assert_eq!(old.strong_count(), 0);
        assert_eq!(live.strong_count(), 2);
        assert_ne!(unsafe { DestroyWindow(owner.0) }, 0);
        assert_eq!(live.strong_count(), 1);
        drop(second);
        assert_eq!(live.strong_count(), 0);
    }

    #[test]
    fn classic_menu_defers_only_cut_and_copy_to_the_ui() {
        assert_eq!(clipboard_verb(Some("CuT")), Some(FileCommand::Cut));
        assert_eq!(clipboard_verb(Some("copy")), Some(FileCommand::Copy));
        for verb in [None, Some("paste"), Some("copyaspath"), Some("rename"), Some("delete")] {
            assert_eq!(clipboard_verb(verb), None);
        }
    }

    #[test]
    fn popup_selection_only_accepts_shell_command_ids() {
        let last = LAST_SHELL_MENU_COMMAND_ID as i32;
        assert_eq!(shell_menu_command_offset(1), Some(0));
        assert_eq!(shell_menu_command_offset(last), Some(last as usize - 1));
        for invalid in [-1, 0, OPEN_LOCATION as i32, i32::MAX] {
            assert_eq!(shell_menu_command_offset(invalid), None);
        }
    }

    #[test]
    fn tracked_file_clipboard_is_released_when_the_last_apartment_guard_drops() {
        let first = crate::ShellApartment::initialize_sta().unwrap();
        let second = crate::ShellApartment::initialize_sta().unwrap();
        let data = FileDrag::new(&[ShellIdentity::FileSystem {
            path: std::env::current_exe().unwrap(),
            volume_id: None,
            file_id: None,
        }])
        .unwrap();
        // Track an object without publishing it to the system clipboard.
        FILE_CLIPBOARD.replace(Some(data.0));
        drop(first);
        assert!(FILE_CLIPBOARD.with(|clipboard| clipboard.borrow().is_some()));
        drop(second);
        assert!(FILE_CLIPBOARD.with(|clipboard| clipboard.borrow().is_none()));
    }

    #[test]
    fn shortcut_lookup_only_queries_real_menu_commands() {
        use super::*;

        unsafe {
            let menu = Menu(windows::checked::create_popup_menu().unwrap());
            let label = windows::core::w!("Item");
            AppendMenuW(menu.0, MF_STRING, 2, label).unwrap();
            AppendMenuW(menu.0, MF_SEPARATOR, 0, None).unwrap();
            AppendMenuW(menu.0, MF_STRING | MF_GRAYED, 9, label).unwrap();
            AppendMenuW(menu.0, MF_STRING, 14, label).unwrap();

            let mut queried = Vec::new();
            let command = find_menu_command(menu.0, 9, &mut |offset| {
                queried.push(offset);
                offset == 8
            }).unwrap();
            assert_eq!(command, Some((8, false)));
            assert_eq!(queried, [1, 8]);
        }
    }

    #[test]
    fn recycling_completion_reconciles_partial_failures_without_masking_results() {
        use std::cell::Cell;
        use windows::{core::Error, Win32::Foundation::{E_ACCESSDENIED, E_FAIL, ERROR_CANCELLED}};
        let calls = Cell::new(0);
        let refresh = || {
            calls.set(calls.get() + 1);
            Err(Error::from_hresult(E_FAIL))
        };
        assert!(super::recycling_completed(Ok(()), refresh).unwrap());
        assert!(!super::recycling_completed(Err(Error::from_hresult(ERROR_CANCELLED.to_hresult())), refresh).unwrap());
        assert_eq!(super::recycling_completed(Err(Error::from_hresult(E_ACCESSDENIED)), refresh).unwrap_err().code(), E_ACCESSDENIED);
        assert_eq!(calls.get(), 3, "a partial/cancelled batch may already have recycled items");
    }

    #[test]
    #[ignore = "Reconciles the live Recycle Bin namespace without changing its contents"]
    fn live_recycling_completion_without_a_panel() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        assert!(super::recycling_completed(Ok(()), super::refresh_recycle_namespace).unwrap());
    }

    #[test]
    fn explicit_cancellation_is_not_an_error_but_failures_keep_their_hresult() {
        use windows::Win32::Foundation::{ERROR_CANCELLED, E_ACCESSDENIED, E_ABORT};
        use windows::core::Error;
        assert!(super::command_completed(Ok(())).unwrap());
        for code in [
            ERROR_CANCELLED.to_hresult(),
            super::COPYENGINE_E_USER_CANCELLED,
        ] {
            assert!(!super::command_completed(Err(Error::from_hresult(code))).unwrap());
        }
        for code in [E_ACCESSDENIED, E_ABORT, super::COPYENGINE_E_CANCELLED] {
            assert_eq!(super::command_completed(Err(Error::from_hresult(code))).unwrap_err().code(), code);
        }
    }
    #[test]
    fn drag_image_preserves_native_file_data() {
        use super::*;
        use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
        let _apartment = crate::ShellApartment::initialize_sta().unwrap();
        let selected = [ShellIdentity::FileSystem {
            path: std::env::current_exe().unwrap(), volume_id: None, file_id: None,
        }];
        unsafe {
            let data: IDataObject = shell_items(&selected).unwrap().BindToHandler(None, &BHID_DataObject).unwrap();
            let file_format = FORMATETC {
                cfFormat: 15, // CF_HDROP
                dwAspect: DVASPECT_CONTENT.0 as u32, lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32, ..Default::default()
            };
            data.QueryGetData(&file_format).ok().unwrap();
            let image = crate::FileDragImage {
                width: 2, height: 2, pixels: [0, 0, 255, 255].repeat(4),
                hotspot: windows::Win32::Foundation::POINT { x: 1, y: 1 },
            };
            let _helper = image.initialize(&data).unwrap();
            data.QueryGetData(&file_format).ok().expect("Custom image must preserve file-drop formats");
            assert_eq!(crate::drag_shell_identities(&data).unwrap(), selected);
        }
    }

    #[test]
    fn location_command_preserves_shell_ids_and_avoids_duplicates_or_extra_separators() {
        use super::*;
        let item = ShellIdentity::FileSystem {
            path: r"C:\Folder\file.txt".into(), volume_id: None, file_id: None,
        };
        let shortcut = ShellIdentity::FileSystem {
            path: r"C:\Folder\app.lnk".into(), volume_id: None, file_id: None,
        };
        unsafe {
            // Multiple Shell entries get OPEN_LOCATION followed by a separator.
            let menu = Menu(windows::checked::create_popup_menu().unwrap());
            AppendMenuW(menu.0, MF_STRING, 1, windows::core::w!("Open")).unwrap();
            AppendMenuW(menu.0, MF_STRING, 2, windows::core::w!("Properties")).unwrap();
            add_location_command(menu.0, std::slice::from_ref(&item), "Open file location").unwrap();
            assert_eq!(GetMenuItemCount(Some(menu.0)), 4);
            assert_eq!(GetMenuItemID(menu.0, 0), 1);
            assert_eq!(GetMenuItemID(menu.0, 1), OPEN_LOCATION as u32);
            assert!(menu_item_is_separator(menu.0, 2));
            assert_eq!(GetMenuItemID(menu.0, 3), 2);

            // A single existing Shell entry does not get a dangling trailing separator.
            let single = Menu(windows::checked::create_popup_menu().unwrap());
            AppendMenuW(single.0, MF_STRING, 1, windows::core::w!("Shell command")).unwrap();
            add_location_command(single.0, std::slice::from_ref(&item), "Open file location").unwrap();
            assert_eq!(GetMenuItemCount(Some(single.0)), 2);
            assert_eq!(GetMenuItemID(single.0, 1), OPEN_LOCATION as u32);

            // An existing separator at position 1 is reused rather than doubled.
            let separated = Menu(windows::checked::create_popup_menu().unwrap());
            AppendMenuW(separated.0, MF_STRING, 1, windows::core::w!("Open")).unwrap();
            AppendMenuW(separated.0, MF_SEPARATOR, 0, None).unwrap();
            AppendMenuW(separated.0, MF_STRING, 2, windows::core::w!("Properties")).unwrap();
            add_location_command(separated.0, std::slice::from_ref(&item), "Open file location").unwrap();
            assert_eq!(GetMenuItemCount(Some(separated.0)), 4);
            assert_eq!(GetMenuItemID(separated.0, 1), OPEN_LOCATION as u32);
            assert!(menu_item_is_separator(separated.0, 2));
            assert_eq!(GetMenuItemID(separated.0, 3), 2);

            // Existing native "Open file location" (including CJK access keys) and .lnk shortcuts are skipped.
            let duplicate = Menu(windows::checked::create_popup_menu().unwrap());
            AppendMenuW(duplicate.0, MF_STRING, 1, windows::core::w!("打开")).unwrap();
            AppendMenuW(duplicate.0, MF_STRING, 2, windows::core::w!("打开文件位置(&I)")).unwrap();
            add_location_command(duplicate.0, std::slice::from_ref(&item), "打开文件位置").unwrap();
            assert_eq!(GetMenuItemCount(Some(duplicate.0)), 2);

            let link_menu = Menu(windows::checked::create_popup_menu().unwrap());
            AppendMenuW(link_menu.0, MF_STRING, 1, windows::core::w!("Open")).unwrap();
            add_location_command(link_menu.0, std::slice::from_ref(&shortcut), "Open file location").unwrap();
            assert_eq!(GetMenuItemCount(Some(link_menu.0)), 1);

            for items in [vec![], vec![item.clone(), item], vec![ShellIdentity::Namespace { parsing_name: "virtual".into() }]] {
                let menu = Menu(windows::checked::create_popup_menu().unwrap());
                add_location_command(menu.0, &items, "Open file location").unwrap();
                assert_eq!(GetMenuItemCount(Some(menu.0)), 0);
            }
        }
    }

    use super::*;

    #[test]
    fn folder_item_menu_copy_and_missing_paste_destination() {
        let _apartment = crate::ShellApartment::initialize_sta().unwrap();
        let root = std::env::temp_dir().join(format!(
            "luciddesk-folder-shell-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let destination = root.join("destination");
        std::fs::create_dir(&destination).unwrap();
        let paths = [root.join("one.txt"), root.join("two.txt")];
        for path in &paths {
            std::fs::write(path, b"folder copy").unwrap();
        }
        let items: Vec<_> = paths
            .iter()
            .map(|path| ShellIdentity::FileSystem {
                path: path.clone(),
                volume_id: None,
                file_id: None,
            })
            .collect();
        unsafe {
            let context: IContextMenu = shell_items(&items)
                .unwrap()
                .BindToHandler(None, &BHID_SFUIObject)
                .unwrap();
            let menu = Menu(windows::checked::create_popup_menu().unwrap());
            context
                .QueryContextMenu(menu.0, 0, 1, 0x7fff, CMF_NORMAL)
                .ok()
                .unwrap();
        }
        copy_to_folder(HWND::default(), &items, &destination).unwrap();
        for path in &paths {
            assert_eq!(std::fs::read(path).unwrap(), b"folder copy");
            let copied = destination.join(path.file_name().unwrap());
            assert_eq!(std::fs::read(&copied).unwrap(), b"folder copy");
            std::fs::remove_file(copied).unwrap();
            std::fs::remove_file(path).unwrap();
        }
        assert!(paste_into_folder(HWND::default(), &root.join("missing")).is_err());
        std::fs::remove_dir(destination).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    #[ignore = "Uses the interactive Shell clipboard; restores its previous contents"]
    fn shell_copy_and_cut_paste_preserve_file_contents() {
        use windows::Win32::{
            Foundation::CLIPBRD_E_CANT_OPEN,
            System::{
                Com::IDataObject,
                Ole::{OleFlushClipboard, OleGetClipboard, OleSetClipboard},
            },
        };
        let _apartment = crate::ShellApartment::initialize_sta().unwrap();
        struct Clipboard(Option<IDataObject>);
        impl Drop for Clipboard {
            fn drop(&mut self) {
                unsafe {
                    if OleSetClipboard(self.0.as_ref()).is_ok() && self.0.is_some() {
                        let _ = OleFlushClipboard();
                    }
                }
            }
        }
        let _clipboard = Clipboard(unsafe { OleGetClipboard().ok() });
        let root = std::env::temp_dir().join(format!(
            "luciddesk-clipboard-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let copied = root.join("copied");
        let moved = root.join("moved");
        std::fs::create_dir_all(&copied).unwrap();
        std::fs::create_dir_all(&moved).unwrap();
        let source = root.join("fixture.txt");
        std::fs::write(&source, b"clipboard regression").unwrap();
        let identity = |path| ShellIdentity::FileSystem {
            path,
            volume_id: None,
            file_id: None,
        };
        let paste = |path| {
            let selected = [identity(path)];
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                // Let clipboard listeners finish requesting delayed data from this STA.
                unsafe {
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&message);
                    }
                }
                match invoke_file_commands(HWND::default(), &selected, FileCommand::Paste) {
                    Err(error)
                        if error.code() == CLIPBRD_E_CANT_OPEN
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    result => return result.unwrap(),
                }
            }
        };
        for (command, from, to) in [
            (FileCommand::Copy, source.clone(), copied.clone()),
            (FileCommand::Cut, copied.join("fixture.txt"), moved.clone()),
        ] {
            assert!(
                invoke_file_commands(HWND::default(), &[identity(from.clone())], command)
                    .unwrap()
            );
            let tracked = FILE_CLIPBOARD.with(|clipboard| clipboard.borrow().clone());
            assert!(tracked.as_ref().is_some_and(is_current_file_clipboard));
            assert!(paste(to.clone()));
            let destination = to.join("fixture.txt");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !destination.exists() && std::time::Instant::now() < deadline {
                unsafe {
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&message);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(std::fs::read(destination).unwrap(), b"clipboard regression");
            assert_eq!(from.exists(), command == FileCommand::Copy);
        }
        let nested = root.join("nested");
        std::fs::create_dir(&nested).unwrap();
        let sources = [root.join("batch-a.txt"), nested.join("batch-b.txt")];
        for path in &sources {
            std::fs::write(path, b"batch clipboard").unwrap();
        }
        for (command, paths, target) in [
            (FileCommand::Copy, sources.to_vec(), copied.clone()),
            (
                FileCommand::Cut,
                vec![copied.join("batch-a.txt"), copied.join("batch-b.txt")],
                moved.clone(),
            ),
        ] {
            let selected: Vec<_> = paths.iter().cloned().map(&identity).collect();
            assert!(invoke_file_commands(HWND::default(), &selected, command).unwrap());
            assert!(paste(target.clone()));
            for path in &paths {
                let destination = target.join(path.file_name().unwrap());
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while !destination.exists() && std::time::Instant::now() < deadline {
                    unsafe {
                        let mut message = MSG::default();
                        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&message);
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                assert_eq!(std::fs::read(destination).unwrap(), b"batch clipboard");
                assert_eq!(path.exists(), command == FileCommand::Copy);
            }
        }
        drop(_clipboard);
        std::fs::remove_dir_all(root).unwrap();
    }
}
