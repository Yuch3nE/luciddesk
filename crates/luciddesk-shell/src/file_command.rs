//! Canonical Shell verbs preserve Explorer clipboard formats and file dialogs.
use crate::native_menu::{
    Menu,
    commands::{LAST_SHELL_MENU_COMMAND_ID, find_menu_command, menu_invocation},
};
use luciddesk_core::ShellIdentity;
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::{HWND, S_OK},
        System::{Com::IDataObject, Ole::OleFlushClipboard},
        UI::{
            Shell::{
                BHID_DataObject, BHID_SFObject, BHID_SFUIObject, BHID_SFViewObject,
                CFSTR_PREFERREDDROPEFFECT, CMF_NORMAL, CMINVOKECOMMANDINFO,
                COPYENGINE_E_USER_CANCELLED, Common, FOF_ALLOWUNDO, FOF_WANTNUKEWARNING,
                FOFX_RECYCLEONDELETE, FOLDERID_Desktop, FOLDERID_RecycleBinFolder, FileOperation,
                IContextMenu, IFileOperation, IShellFolder, IShellItem, IShellItemArray,
                IShellView, KF_FLAG_DEFAULT, SHCreateItemFromParsingName,
                SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHGetIDListFromObject,
                SHGetKnownFolderItem, SHOpenFolderAndSelectItems,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PCSTR, Result},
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
        let menu = Menu::new()?;
        context
            .QueryContextMenu(menu.0, 0, 1, LAST_SHELL_MENU_COMMAND_ID, CMF_NORMAL)
            .ok()?;
        let info = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>().try_into().unwrap(),
            hwnd: owner,
            lpVerb: PCSTR(c"paste".as_ptr().cast()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        command_completed(context.InvokeCommand(&raw const info))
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

pub(super) fn clipboard_verb(verb: Option<&str>) -> Option<FileCommand> {
    [FileCommand::Copy, FileCommand::Cut]
        .into_iter()
        .find(|command| verb.is_some_and(|v| v.eq_ignore_ascii_case(command.verb())))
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
        let menu = Menu::new()?;
        let result = context.QueryContextMenu(menu.0, 0, 1, LAST_SHELL_MENU_COMMAND_ID, CMF_NORMAL);
        result.ok()?;
        let last_id = result.0.cast_unsigned() & 0xffff;
        let Some((offset, true)) = find_menu_command(menu.0, &context, last_id, command.verb())? else {
            return Ok(false);
        };
        let info = menu_invocation(owner, offset, None);
        file_command_completed(command, context.InvokeCommand((&raw const info).cast()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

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
        for code in [E_ACCESSDENIED, E_ABORT, windows::Win32::UI::Shell::COPYENGINE_E_CANCELLED] {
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
    fn folder_copy_and_missing_paste_destination() {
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
