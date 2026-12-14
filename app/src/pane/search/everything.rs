//! Everything discovery and the shared search page returned by IPC2 and IPC3.
mod ipc2;
mod ipc3;

use std::{
    cell::Cell,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    ptr,
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, LPARAM},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId},
};

pub(super) const PAGE_SIZE: u32 = 200;
pub(super) const MAX_REFRESH_RESULTS: u32 = 2 * PAGE_SIZE;
const MAX_QUERY_UNITS: usize = 32_767;
const CLASS: &str = "EVERYTHING_TASKBAR_NOTIFICATION";
const INSTANCE_PREFIX: &str = "EVERYTHING_TASKBAR_NOTIFICATION_(";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub path: PathBuf,
    pub folder: bool,
}

#[derive(Debug)]
pub(super) struct Page {
    pub total: u32,
    pub offset: u32,
    pub entries: Vec<Entry>,
}

#[derive(Clone)]
pub(super) struct Cancellation(Arc<OwnedHandle>);

impl Cancellation {
    pub(super) fn new() -> io::Result<Self> {
        let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(Arc::new(unsafe {
            OwnedHandle::from_raw_handle(event)
        })))
    }

    pub(super) fn cancel(&self) {
        unsafe {
            SetEvent(self.handle());
        }
    }

    pub(super) fn is_cancelled(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle(), 0) == 0 }
    }

    fn handle(&self) -> HANDLE {
        self.0.as_raw_handle()
    }
}

struct Instance {
    window: HWND,
    name: String,
    pid: u32,
}

fn instance_name(class: &[u16]) -> Option<String> {
    if class.iter().copied().eq(CLASS.bytes().map(u16::from)) {
        return Some(String::new());
    }
    let (prefix, tail) = class.split_at_checked(INSTANCE_PREFIX.len())?;
    if !prefix
        .iter()
        .copied()
        .eq(INSTANCE_PREFIX.bytes().map(u16::from))
    {
        return None;
    }
    let name = tail
        .strip_suffix(&[u16::from(b')')])
        .filter(|name| !name.is_empty())?;
    String::from_utf16(name).ok()
}

fn from_window(window: HWND) -> Option<Instance> {
    let mut class = [0; 256];
    let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), 256) };
    let name = instance_name(&class[..usize::try_from(length).ok()?])?;
    let mut pid = 0;
    if unsafe { GetWindowThreadProcessId(window, &raw mut pid) } == 0 {
        return None;
    }
    Some(Instance { window, name, pid })
}

fn instance() -> Option<Instance> {
    // Prefer the unnamed instance when Everything 1.4 and 1.5 run side by side.
    let default = unsafe {
        FindWindowW(
            windows_sys::w!("EVERYTHING_TASKBAR_NOTIFICATION"),
            ptr::null(),
        )
    };
    if let Some(instance) = from_window(default) {
        return Some(instance);
    }

    unsafe extern "system" fn find_named(window: HWND, data: LPARAM) -> i32 {
        if let Some(instance) = from_window(window) {
            unsafe { &*(data as *const Cell<Option<Instance>>) }.set(Some(instance));
            return 0;
        }
        1
    }

    let found = Cell::new(None);
    unsafe {
        EnumWindows(Some(find_named), (&raw const found) as LPARAM);
    }
    found.into_inner()
}

pub(super) fn running() -> bool {
    instance().is_some()
}

#[derive(Default)]
pub(super) struct Client {
    legacy: Option<ipc2::Client>,
}

impl Client {
    pub(super) fn query(
        &mut self,
        search: &str,
        offset: u32,
        limit: u32,
        cancel: &Cancellation,
    ) -> Result<Page, String> {
        if search.encode_utf16().take(MAX_QUERY_UNITS + 1).count() > MAX_QUERY_UNITS
            || search.contains('\0')
        {
            return Err(crate::i18n::text("ui-search-query-is-too-long-or-invalid").into());
        }
        let instance = instance()
            .ok_or_else(|| crate::i18n::text("ui-start-everything-enable-ipc-then-refresh"))?;
        self.query_instance(&instance, search, offset, limit, cancel)
    }

    fn query_instance(
        &mut self,
        instance: &Instance,
        search: &str,
        offset: u32,
        limit: u32,
        cancel: &Cancellation,
    ) -> Result<Page, String> {
        // IPC3 availability is the capability check. Older 1.5 builds can
        // still expose a compatible IPC2 window, just like Everything 1.4.
        if let Some(pipe) = ipc3::Client::connect(instance, cancel).map_err(pipe_error)?
            && let Some(page) = pipe
                .query(search, offset, limit, cancel)
                .map_err(pipe_error)?
        {
            return Ok(page);
        }
        if self.legacy.is_none() {
            self.legacy = Some(ipc2::Client::new()?);
        }
        self.legacy
            .as_mut()
            .unwrap()
            .query(instance.window, search, offset, limit, cancel)
    }
}

fn pipe_error(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::TimedOut => timeout_message(),
        _ => error.to_string(),
    }
}

fn timeout_message() -> String {
    crate::i18n::text("ui-everything-search-timed-out-refresh-shortly").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_default_and_named_instances() {
        let name = |class: &str| instance_name(&class.encode_utf16().collect::<Vec<_>>());
        assert_eq!(name("EVERYTHING_TASKBAR_NOTIFICATION"), Some(String::new()));
        assert_eq!(
            name("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"),
            Some("1.5a".into())
        );
        assert_eq!(
            name("EVERYTHING_TASKBAR_NOTIFICATION_(自定义)"),
            Some("自定义".into())
        );
        assert_eq!(name("EVERYTHING_TASKBAR_NOTIFICATION_(broken"), None);
        assert_eq!(name("other_EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"), None);
    }

    #[test]
    #[ignore = "requires Everything and an indexed test directory on the interactive desktop"]
    fn live_everything_query() {
        let root = std::env::var_os("LUCIDDESK_EVERYTHING_TEST_ROOT").map_or_else(
            || {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap()
                    .to_owned()
            },
            PathBuf::from,
        );
        let instance = if let Ok(name) = std::env::var("LUCIDDESK_EVERYTHING_TEST_INSTANCE") {
            let class: Vec<u16> = format!("{INSTANCE_PREFIX}{name})")
                .encode_utf16()
                .chain(Some(0))
                .collect();
            from_window(unsafe { FindWindowW(class.as_ptr(), ptr::null()) }).unwrap()
        } else {
            instance().unwrap()
        };
        let cancel = Cancellation::new().unwrap();
        let has_ipc3 = ipc3::Client::connect(&instance, &cancel).unwrap().is_some();
        if let Ok(expected) = std::env::var("LUCIDDESK_EVERYTHING_TEST_IPC") {
            assert_eq!(if has_ipc3 { "3" } else { "2" }, expected);
        }
        let mut client = Client::default();
        let mut query = |text, offset| {
            client
                .query_instance(&instance, text, offset, 1, &cancel)
                .unwrap()
        };
        let files = format!("file: path:\"{}\" Cargo.toml", root.display());
        let first = query(&files, 0);
        assert_eq!(first.entries.len(), 1, "{first:?}");
        assert!(!first.entries[0].folder);
        assert_eq!(first.entries[0].path.file_name().unwrap(), "Cargo.toml");
        if first.total > 1 {
            let second = query(&files, 1);
            assert_eq!(second.offset, 1);
            assert_eq!(second.entries.len(), 1);
            assert_ne!(first.entries[0].path, second.entries[0].path);
        }
        let folders = format!("folder: path:\"{}\"", root.display());
        assert!(query(&folders, 0).entries[0].folder);
        assert_eq!(query("luciddesk-no-match-7af4d18cb03e", 0).total, 0);
    }
}
