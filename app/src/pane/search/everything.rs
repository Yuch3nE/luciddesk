//! Everything discovery and the shared search page returned by IPC2 and IPC3.
mod ipc2;
mod ipc3;

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    ptr,
    sync::Arc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, LPARAM},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG,
        SMTO_ERRORONEXIT, SendMessageTimeoutW,
    },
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

#[derive(Clone, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Protocol {
    Ipc2,
    Ipc3,
}

#[derive(Clone)]
struct Route {
    instance: Instance,
    protocol: Protocol,
    detected: Instant,
}

impl Instance {
    fn current(&self) -> bool {
        from_window(self.window).as_ref() == Some(self)
    }

    // Everything IPC2 version messages are also supported by 1.5. Only
    // the background settings probe makes these time-bounded calls.
    fn version(&self) -> Option<String> {
        let mut parts = [0usize; 4];
        for (command, part) in parts.iter_mut().enumerate() {
            let ok = unsafe {
                SendMessageTimeoutW(
                    self.window,
                    0x0400,
                    command,
                    0,
                    SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                    120,
                    part,
                )
            };
            if ok == 0 || (command == 0 && *part == 0) {
                return None;
            }
        }
        let [major, minor, revision, build] = parts;
        Some(format!("{major}.{minor}.{revision}.{build}"))
    }
}

fn instances() -> Vec<Instance> {
    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> i32 {
        if let Some(instance) = from_window(window) {
            unsafe { &mut *(data as *mut Vec<Instance>) }.push(instance);
        }
        1
    }
    let mut found: Vec<Instance> = Vec::new();
    unsafe {
        EnumWindows(Some(collect), (&raw mut found) as LPARAM);
    }
    found
}

pub(super) fn running() -> bool {
    let default = unsafe {
        FindWindowW(
            windows_sys::w!("EVERYTHING_TASKBAR_NOTIFICATION"),
            ptr::null(),
        )
    };
    !default.is_null() || !instances().is_empty()
}

fn discover(cancel: &Cancellation) -> Result<(Route, Option<ipc3::Client>), String> {
    choose_instance(instances(), cancel, ipc3::Client::connect)
}

fn choose_instance<T>(
    mut candidates: Vec<Instance>,
    cancel: &Cancellation,
    connect: impl Fn(&Instance, &Cancellation) -> io::Result<Option<T>>,
) -> Result<(Route, Option<T>), String> {
    // Prefer IPC3. Within a protocol prefer the default, then a stable name.
    candidates.sort_by(|a, b| a.name.cmp(&b.name).then(a.pid.cmp(&b.pid)));
    let mut legacy = None;
    let mut failure = None;
    for instance in candidates {
        match connect(&instance, cancel) {
            Ok(Some(pipe)) => {
                return Ok((
                    Route {
                        instance,
                        protocol: Protocol::Ipc3,
                        detected: Instant::now(),
                    },
                    Some(pipe),
                ));
            }
            Ok(None) => {
                legacy.get_or_insert(instance);
            }
            Err(error) if cancel.is_cancelled() => return Err(pipe_error(error)),
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    if let Some(instance) = legacy {
        return Ok((
            Route {
                instance,
                protocol: Protocol::Ipc2,
                detected: Instant::now(),
            },
            None,
        ));
    }
    Err(failure
        .map(pipe_error)
        .unwrap_or_else(|| crate::i18n::text("ui-start-everything-enable-ipc-then-refresh").into()))
}

// A weak reference lets settings report the actual route without retaining
// the panel, the cancellation event or an idle connection after the query ends.
struct Active {
    hwnd: isize,
    pid: u32,
    protocol: Protocol,
    lifetime: std::sync::Weak<OwnedHandle>,
}
static ACTIVE: std::sync::Mutex<Option<Active>> = std::sync::Mutex::new(None);

fn active_route() -> Option<(Instance, Protocol)> {
    let guard = ACTIVE.lock().ok()?;
    let active = guard.as_ref()?;
    let cancel = Cancellation(active.lifetime.upgrade()?);
    let instance = from_window(active.hwnd as HWND)?;
    (instance.pid == active.pid && !cancel.is_cancelled()).then_some((instance, active.protocol))
}

// Only the settings worker owns the cache. Revalidate the route each poll,
// but avoid sending four synchronous version messages to an unchanged instance.
thread_local! {
    static VERSION: std::cell::RefCell<Option<(Instance, String)>> = const { std::cell::RefCell::new(None) };
}

fn cached_version(instance: &Instance, read: impl FnOnce() -> Option<String>) -> Option<String> {
    if let Some(version) = VERSION.with_borrow(|cached| {
        cached.as_ref().filter(|(key, _)| key == instance).map(|(_, version)| version.clone())
    }) {
        return Some(version);
    }
    let version = read();
    VERSION.set(version.as_ref().map(|value| (instance.clone(), value.clone())));
    version
}

pub(super) fn connection_status() -> Option<String> {
    let Some((instance, protocol)) = active_route().or_else(|| {
        let (route, _) = discover(&Cancellation::new().ok()?).ok()?;
        Some((route.instance, route.protocol))
    }) else {
        VERSION.set(None);
        return None;
    };
    let mut parts = Vec::new();
    if let Some(version) = cached_version(&instance, || instance.version()) {
        parts.push(version);
    }
    parts.push(
        match protocol {
            Protocol::Ipc2 => "IPC2",
            Protocol::Ipc3 => "IPC3",
        }
        .into(),
    );
    if !instance.name.is_empty() {
        parts.push(instance.name);
    }
    Some(parts.join(" · "))
}

pub(super) struct Monitor(ipc3::Client);

impl Monitor {
    pub(super) fn changed(self, cancel: &Cancellation) -> bool {
        match self.0.wait_for_change(cancel) {
            Ok(changed) => changed,
            Err(error) => matches!(
                error.kind(),
                io::ErrorKind::BrokenPipe
                    | io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::NotConnected
            ),
        }
    }
}

pub(super) enum Query {
    Results(Page, Option<Monitor>),
    Reload,
}

#[derive(Default)]
pub(super) struct Client {
    legacy: Option<ipc2::Client>,
    route: Option<Route>,
}

impl Client {
    fn connect(
        &mut self,
        offset: u32,
        cancel: &Cancellation,
    ) -> Result<Option<(Route, Option<ipc3::Client>)>, String> {
        // Only a fresh search can change providers. Recheck cached capabilities
        // periodically so a newly started IPC3 instance can take priority.
        if let Some(route) = &self.route
            && (offset != 0 || route.detected.elapsed() < Duration::from_secs(10))
            && route.instance.current()
        {
            if route.protocol == Protocol::Ipc2 {
                return Ok(Some((route.clone(), None)));
            }
            match ipc3::Client::connect(&route.instance, cancel) {
                Ok(Some(pipe)) => return Ok(Some((route.clone(), Some(pipe)))),
                Err(error) if cancel.is_cancelled() => return Err(pipe_error(error)),
                _ => {}
            }
        }
        if offset != 0 {
            // The pending refresh will rediscover the server, never append
            // a page from a newly selected instance.
            return Ok(None);
        }
        // Allow a previously connected application a short restart window.
        // Cold starts fail immediately. Input and shutdown interrupt the wait.
        let reconnect = self
            .route
            .take()
            .is_some_and(|route| !route.instance.current());
        if reconnect {
            for delay in [250, 500, 1000, 2000] {
                if running() {
                    break;
                }
                if unsafe { WaitForSingleObject(cancel.handle(), delay) }
                    != windows_sys::Win32::Foundation::WAIT_TIMEOUT
                {
                    return Err(pipe_error(io::ErrorKind::Interrupted.into()));
                }
            }
        }
        discover(cancel).map(Some)
    }

    pub(super) fn query(
        &mut self,
        search: &str,
        offset: u32,
        limit: u32,
        cancel: &Cancellation,
    ) -> Result<Query, String> {
        if search.encode_utf16().take(MAX_QUERY_UNITS + 1).count() > MAX_QUERY_UNITS
            || search.contains('\0')
        {
            return Err(crate::i18n::text("ui-search-query-is-too-long-or-invalid").into());
        }
        let Some((route, pipe)) = self.connect(offset, cancel)? else {
            return Ok(Query::Reload);
        };
        let result = self.query_instance(route, pipe, search, offset, limit, cancel);
        if result.is_err() && !cancel.is_cancelled() {
            if offset != 0 && self.route.as_ref().is_some_and(|r| !r.instance.current()) {
                return Ok(Query::Reload);
            }
            self.route = None;
        }
        result
    }

    fn query_instance(
        &mut self,
        mut route: Route,
        pipe: Option<ipc3::Client>,
        search: &str,
        offset: u32,
        limit: u32,
        cancel: &Cancellation,
    ) -> Result<Query, String> {
        let results = if let Some(pipe) = pipe
            && let Some(page) = pipe
                .query(search, offset, limit, cancel)
                .map_err(pipe_error)?
        {
            self.legacy = None;
            Query::Results(page, Some(Monitor(pipe)))
        } else {
            if route.protocol == Protocol::Ipc3 && offset > 0 {
                return Ok(Query::Reload);
            }
            route.protocol = Protocol::Ipc2;
            if self.legacy.is_none() {
                self.legacy = Some(ipc2::Client::new()?);
            }
            let page = self.legacy.as_mut().unwrap().query(
                route.instance.window,
                search,
                offset,
                limit,
                cancel,
            )?;
            Query::Results(page, None)
        };
        if let Ok(mut active) = ACTIVE.lock() {
            *active = Some(Active {
                hwnd: route.instance.window as isize,
                pid: route.instance.pid,
                protocol: route.protocol,
                lifetime: Arc::downgrade(&cancel.0),
            });
        }
        self.route = Some(route);
        Ok(results)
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
    fn settings_version_cache_tracks_the_instance_and_retries_failures() {
        let mut instance = Instance { window: ptr::null_mut(), name: String::new(), pid: 42 };
        assert_eq!(cached_version(&instance, || Some("1.4".into())).as_deref(), Some("1.4"));
        assert_eq!(cached_version(&instance, || panic!("redundant version IPC")).as_deref(), Some("1.4"));
        instance.pid += 1;
        assert_eq!(cached_version(&instance, || None), None);
        assert_eq!(cached_version(&instance, || Some("1.5".into())).as_deref(), Some("1.5"));
        instance.name = "other".into();
        assert_eq!(cached_version(&instance, || None), None);
    }

    #[test]
    fn ipc3_precedes_the_default_legacy_instance_and_ties_prefer_default() {
        let cancel = Cancellation::new().unwrap();
        let candidates = || {
            ["work", "", "1.5a"]
                .into_iter()
                .map(|name| Instance {
                    name: name.into(),
                    window: ptr::null_mut(),
                    pid: 42,
                })
                .collect()
        };
        for (ipc3, expected, protocol) in [
            (vec!["1.5a", "work"], "1.5a", Protocol::Ipc3),
            (vec!["work", ""], "", Protocol::Ipc3),
            (vec![], "", Protocol::Ipc2),
        ] {
            let (route, _) = choose_instance(candidates(), &cancel, |instance, _| {
                Ok(ipc3.contains(&instance.name.as_str()).then_some(()))
            })
            .unwrap();
            assert_eq!(route.instance.name, expected);
            assert_eq!(route.protocol, protocol);
        }
    }

    #[test]
    fn lost_instance_never_appends_a_page_from_another_process() {
        let mut client = Client {
            route: Some(Route {
                instance: Instance {
                    window: ptr::null_mut(),
                    name: String::new(),
                    pid: 42,
                },
                protocol: Protocol::Ipc2,
                detected: Instant::now(),
            }),
            ..Default::default()
        };
        let cancel = Cancellation::new().unwrap();
        assert!(matches!(
            client.query("x", 199, PAGE_SIZE + 1, &cancel),
            Ok(Query::Reload)
        ));
        assert!(!client.route.unwrap().instance.current());
    }

    #[test]
    #[ignore = "Requires a live Everything IPC2 or compatible 1.5 window"]
    fn live_legacy_window_queries() {
        let cancel = Cancellation::new().unwrap();
        let (mut route, _) = discover(&cancel).unwrap();
        route.protocol = Protocol::Ipc2;
        let mut client = Client {
            route: Some(route),
            ..Default::default()
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let search = format!("file: path:\"{}\" Cargo.toml", root.display());
        let Query::Results(first, None) = client.query(&search, 0, 2, &cancel).unwrap() else {
            panic!("expected IPC2")
        };
        let Query::Results(next, None) = client.query(&search, 1, 2, &cancel).unwrap() else {
            panic!("expected IPC2 continuation")
        };
        assert_eq!(first.entries[1], next.entries[0]);
        assert!(connection_status().unwrap().contains("IPC2"));
    }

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
            discover(&Cancellation::new().unwrap()).unwrap().0.instance
        };
        let cancel = Cancellation::new().unwrap();
        let has_ipc3 = ipc3::Client::connect(&instance, &cancel).unwrap().is_some();
        if let Ok(expected) = std::env::var("LUCIDDESK_EVERYTHING_TEST_IPC") {
            assert_eq!(if has_ipc3 { "3" } else { "2" }, expected);
        }
        let mut client = Client::default();
        let mut query = |text, offset| {
            let pipe = ipc3::Client::connect(&instance, &cancel).unwrap();
            let protocol = if pipe.is_some() {
                Protocol::Ipc3
            } else {
                Protocol::Ipc2
            };
            let route = Route {
                instance: instance.clone(),
                protocol,
                detected: Instant::now(),
            };
            let Query::Results(page, monitor) = client
                .query_instance(route, pipe, text, offset, 1, &cancel)
                .unwrap()
            else {
                panic!("unexpected instance change")
            };
            if std::env::var_os("LUCIDDESK_EVERYTHING_TEST_IPC").is_some() {
                assert_eq!(has_ipc3, monitor.is_some());
            }
            page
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
