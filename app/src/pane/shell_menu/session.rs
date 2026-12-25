//! Keep Shell's temporary wait cursor on a separate input queue. The live
//! IContextMenu and extension objects never leave their creating apartment.
use super::{
    ActionBar, Entry, ModernMenuAction, ModernMenuOptions, ShellIdentity, build_action_bar,
    convert_item,
};
use luciddesk_shell::ModernMenuSession;
use std::{
    cell::Cell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicI32, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, SetEvent},
    UI::WindowsAndMessaging::*,
};

pub(super) struct MenuView {
    pub actions: Option<ActionBar>,
    pub rows: Vec<Entry>,
    pub more: i32,
}

fn event() -> Result<OwnedHandle, String> {
    let handle = unsafe { CreateEventW(null(), 0, 0, null()) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

// The owner must answer synchronous Shell requests, but queued mouse/key
// input belongs to the flyout. The Shell STA pumps its own hidden windows.
fn wait(handles: &[RawHandle], shell: bool, timeout: Option<Duration>) -> Result<u32, String> {
    let started = Instant::now();
    let count = handles.len() as u32;
    let mask = if shell { QS_ALLINPUT } else { QS_SENDMESSAGE };
    unsafe {
        loop {
            let remaining = if let Some(limit) = timeout {
                let left = limit.saturating_sub(started.elapsed());
                if left.is_zero() {
                    return Ok(WAIT_TIMEOUT);
                }
                (left.as_millis() as u32).max(1)
            } else {
                u32::MAX
            };
            let status = MsgWaitForMultipleObjectsEx(
                count,
                handles.as_ptr(),
                remaining,
                mask,
                MWMO_INPUTAVAILABLE,
            );
            if status < count || status == WAIT_TIMEOUT {
                return Ok(status);
            }
            if status != count {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let mut msg = MSG::default();
            if shell {
                if PeekMessageW(&raw mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        return Err("Shell menu STA stopped".into());
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            } else {
                PeekMessageW(
                    &raw mut msg,
                    null_mut(),
                    0,
                    0,
                    PM_NOREMOVE | PM_QS_SENDMESSAGE,
                );
            }
        }
    }
}

enum Outcome {
    Done(ModernMenuAction),
    Clipboard(luciddesk_shell::FileCommand),
}

struct Exchange {
    ready: OwnedHandle,
    reply: OwnedHandle,
    finished: OwnedHandle,
    result: Mutex<Option<Result<Outcome, String>>>,
    view: Mutex<Option<MenuView>>,
    command: AtomicI32,
}

// A cancelled or unwinding flyout must also release the waiting STA.
struct Reply(Arc<Exchange>);
impl Drop for Reply {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.0.reply.as_raw_handle());
        }
    }
}

const IDLE: Duration = Duration::from_secs(5);

thread_local! {
    // The owner retains no thread or event handles after the worker expires.
    static CACHED: Cell<Weak<Worker>> = const { Cell::new(Weak::new()) };
}

#[derive(Clone, Copy)]
enum MenuKind {
    Compact(ModernMenuOptions<'static>),
    Classic(&'static str),
}

struct Request {
    exchange: Arc<Exchange>,
    owner: isize,
    point: POINT,
    selected: Vec<ShellIdentity>,
    kind: MenuKind,
}

// Signal even if initialization fails or the thread unwinds before publishing a view.
impl Drop for Request {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.exchange.finished.as_raw_handle());
        }
    }
}

impl Request {
    fn execute(&self, session: &mut ModernMenuSession) -> Result<Outcome, String> {
        let options = match self.kind {
            MenuKind::Compact(options) => options,
            MenuKind::Classic(label) => {
                use luciddesk_shell::ClassicMenuAction;
                let owner = windows::Win32::Foundation::HWND(self.owner as _);
                let point = windows::Win32::Foundation::POINT {
                    x: self.point.x,
                    y: self.point.y,
                };
                let action = luciddesk_shell::show_classic_on_sta(owner, &self.selected, point, label)
                    .map_err(|e| e.to_string())?;
                return Ok(match action {
                    ClassicMenuAction::Clipboard(command) => Outcome::Clipboard(command),
                    ClassicMenuAction::Rename => Outcome::Done(ModernMenuAction::Rename),
                    ClassicMenuAction::Done => Outcome::Done(ModernMenuAction::None),
                });
            }
        };
        let mut menu = session
            .build(&self.selected, options)
            .map_err(|e| e.to_string())?;
        let view = MenuView {
            actions: build_action_bar(&menu),
            rows: menu.take_items().into_iter().map(convert_item).collect(),
            more: menu.show_more_options_id() as i32,
        };
        let exchange = &self.exchange;
        *exchange.view.lock().unwrap() = Some(view);
        if unsafe { SetEvent(exchange.ready.as_raw_handle()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        wait(&[exchange.reply.as_raw_handle()], true, None)?;
        let command = exchange.command.load(Ordering::Acquire);
        if command <= 0 {
            return Ok(Outcome::Done(ModernMenuAction::None));
        }
        if let Some(clipboard) = menu.clipboard_command(command as u32) {
            return Ok(Outcome::Clipboard(clipboard));
        }
        menu.invoke(
            windows::Win32::Foundation::HWND(self.owner as _),
            command as u32,
            Some(windows::Win32::Foundation::POINT {
                x: self.point.x,
                y: self.point.y,
            }),
        )
        .map(Outcome::Done)
        .map_err(|e| e.to_string())
    }
}

enum Slot {
    Idle,
    Pending(Request),
    Stopped,
}

struct Worker {
    wake: OwnedHandle,
    slot: Mutex<Slot>,
}

impl Worker {
    fn submit(request: Request) -> Result<Weak<Self>, String> {
        // Check out the worker for the whole modal loop. A nested request
        // must never be queued behind its own unanswered selection.
        if let Some(worker) = CACHED.take().upgrade() {
            let mut slot = worker.slot.lock().unwrap();
            if matches!(*slot, Slot::Idle) {
                *slot = Slot::Pending(request);
                if unsafe { SetEvent(worker.wake.as_raw_handle()) } == 0 {
                    *slot = Slot::Stopped;
                    return Err(std::io::Error::last_os_error().to_string());
                }
                return Ok(Arc::downgrade(&worker));
            }
        }
        let worker = Arc::new(Self {
            wake: event()?,
            slot: Mutex::new(Slot::Idle),
        });
        let cached = Arc::downgrade(&worker);
        std::thread::Builder::new()
            .name("menu-shell".into())
            .spawn(move || worker.serve(request))
            .map_err(|e| e.to_string())?;
        Ok(cached)
    }

    fn serve(&self, mut request: Request) {
        let _sta = match luciddesk_shell::ShellApartment::initialize_sta() {
            Ok(sta) => sta,
            Err(error) => {
                *request.exchange.result.lock().unwrap() = Some(Err(error.to_string()));
                return;
            }
        };
        let mut session = ModernMenuSession::default();
        loop {
            // Drop all selection-specific COM objects and the result view before idling.
            let result = request.execute(&mut session);
            *request.exchange.result.lock().unwrap() = Some(result);
            drop(request);
            let Some(next) = self.next() else { return };
            request = next;
        }
    }

    fn next(&self) -> Option<Request> {
        loop {
            let wake = wait(&[self.wake.as_raw_handle()], true, Some(IDLE));
            // Check the slot and retire under the same lock as submit. If a
            // publisher wins at the timeout boundary its request still runs.
            let mut slot = self.slot.lock().unwrap();
            match std::mem::replace(&mut *slot, Slot::Stopped) {
                Slot::Pending(next) => {
                    *slot = Slot::Idle;
                    return Some(next);
                }
                Slot::Idle if matches!(wake, Ok(0)) => {
                    // A signal racing the previous timeout can remain set.
                    *slot = Slot::Idle;
                }
                _ => return None,
            }
        }
    }
}

pub(super) fn run(
    owner: HWND,
    point: POINT,
    identities: &[ShellIdentity],
    options: ModernMenuOptions<'static>,
    show: impl FnOnce(MenuView) -> i32,
) -> Result<ModernMenuAction, String> {
    run_menu(owner, point, identities, MenuKind::Compact(options), show)
}

pub(super) fn run_classic(
    owner: HWND,
    point: POINT,
    identities: &[ShellIdentity],
    label: &'static str,
) -> Result<bool, String> {
    let action = run_menu(owner, point, identities, MenuKind::Classic(label), |_| 0)?;
    Ok(matches!(action, ModernMenuAction::Rename))
}

fn run_menu(
    owner: HWND,
    point: POINT,
    identities: &[ShellIdentity],
    kind: MenuKind,
    show: impl FnOnce(MenuView) -> i32,
) -> Result<ModernMenuAction, String> {
    let exchange = Arc::new(Exchange {
        ready: event()?,
        reply: event()?,
        finished: event()?,
        result: Mutex::new(None),
        view: Mutex::new(None),
        command: AtomicI32::new(0),
    });
    let reply = Reply(Arc::clone(&exchange));
    let worker = Worker::submit(Request {
        exchange: Arc::clone(&exchange),
        owner: owner as isize,
        point,
        selected: identities.to_vec(),
        kind,
    })?;
    let finished = exchange.finished.as_raw_handle();
    if wait(&[exchange.ready.as_raw_handle(), finished], false, None)? == 0 {
        let view = exchange.view.lock().unwrap().take().unwrap();
        if unsafe { IsWindow(owner) } != 0 {
            exchange.command.store(show(view), Ordering::Release);
        }
        drop(reply);
        wait(&[finished], false, None)?;
    }
    CACHED.set(worker);
    let result = exchange
        .result
        .lock()
        .unwrap()
        .take()
        .ok_or_else(|| "Shell menu STA stopped unexpectedly".to_owned())??;
    match result {
        Outcome::Done(action) => Ok(action),
        Outcome::Clipboard(command) => {
            let completed = luciddesk_shell::invoke_file_commands(
                windows::Win32::Foundation::HWND(owner),
                identities,
                command,
            )
            .map_err(|e| e.to_string())?;
            Ok(if completed {
                ModernMenuAction::Invoked
            } else {
                ModernMenuAction::None
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Run alone with --ignored --nocapture. The Shell and installed extensions
    // can keep RPC connections after the last menu and even after STA teardown.
    // Sample through the cooldown instead of treating the peak as a leak.
    #[test]
    #[ignore = "real Shell extensions, several minutes of idle sampling"]
    fn profile_long_interval_shell_handles() {
        use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};

        let _sta = crate::pane::test_support::apartment();
        let owner = windows_window::Window::new("Menu handle test")
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.txt");
        std::fs::write(&path, "sample").unwrap();
        let selection = [ShellIdentity::FileSystem {
            path,
            volume_id: None,
            file_id: None,
        }];
        let start = Instant::now();
        let sample = |phase: &str, round: usize| unsafe {
            let process = GetCurrentProcess();
            let mut handles = 0;
            let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
            memory.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            assert_ne!(GetProcessHandleCount(process, &raw mut handles), 0);
            assert_ne!(
                GetProcessMemoryInfo(process, (&raw mut memory).cast(), memory.cb),
                0
            );
            let user = GetGuiResources(process, GR_USEROBJECTS);
            eprintln!(
                "{phase} round={round} elapsed_s={} handles={handles} gdi={} user={user} private_kib={}",
                start.elapsed().as_secs(),
                GetGuiResources(process, GR_GDIOBJECTS),
                memory.PrivateUsage / 1024,
            );
            user
        };
        let idle = |duration| assert_eq!(wait(&[], true, Some(duration)).unwrap(), WAIT_TIMEOUT);
        super::super::prewarm_if_enabled();
        idle(Duration::from_secs(2));
        const ROUNDS: usize = 36;
        let baseline = sample("warm", 0);
        for round in 1..=ROUNDS {
            run(
                owner.hwnd().cast(),
                POINT::default(),
                &selection,
                super::super::menu_options(true),
                |view| {
                    assert!(!view.rows.is_empty());
                    0
                },
            )
            .unwrap();
            idle(IDLE + Duration::from_secs(1));
            assert!(CACHED.take().upgrade().is_none());
            sample("retired", round);
        }
        let mut settled = 0;
        for round in 1..=8 {
            idle(Duration::from_secs(30));
            settled = sample("cooldown", round);
        }
        // Allow one-time extension resources, but catch a retained object per query.
        assert!(
            settled.saturating_sub(baseline) < ROUNDS as u32 / 2,
            "USER objects grew from {baseline} to {settled} after {ROUNDS} menus"
        );
    }

    #[test]
    #[ignore = "opens and cancels a local classic menu on the interactive desktop"]
    fn classic_menu_uses_a_separate_input_thread_and_clears_busy_cursor() {
        let _sta = crate::pane::test_support::apartment();
        let owner = windows_window::Window::new("Classic menu test")
            .style(WS_POPUP)
            .size(120, 120)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create()
            .unwrap();
        let hwnd = owner.hwnd().cast();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.txt");
        std::fs::write(&path, "sample").unwrap();
        // A parsing name without a filesystem identity forces the local fallback.
        let items = [ShellIdentity::Namespace {
            parsing_name: path.to_str().unwrap().to_owned(),
        }];
        let observer = std::thread::spawn(|| unsafe {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(10));
                let popup = FindWindowW(windows_sys::w!("#32768"), null());
                if popup.is_null() || IsWindowVisible(popup) == 0 {
                    continue;
                }
                let mut pid = 0;
                let thread = GetWindowThreadProcessId(popup, &raw mut pid);
                if pid == std::process::id() {
                    PostMessageW(popup, WM_CANCELMODE, 0, 0);
                    PostMessageW(popup, WM_KEYDOWN, 0x1b, 1);
                    return thread;
                }
            }
            panic!("classic popup did not appear");
        });
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            let previous = SetCursor(LoadCursorW(null_mut(), IDC_APPSTARTING));
            let anchor = super::super::Anchor::Point(POINT { x: 200, y: 200 });
            let rename = super::super::show_classic_items_menu(hwnd, anchor, &items);
            let cursor = SetCursor(previous);
            assert!(!rename);
            assert_eq!(cursor, LoadCursorW(null_mut(), IDC_ARROW));
            assert_ne!(observer.join().unwrap(), GetWindowThreadProcessId(hwnd, null_mut()));
        }
    }

    fn submit_empty_selection() -> Weak<Worker> {
        let result = run(
            null_mut(),
            POINT::default(),
            &[],
            super::super::menu_options(true),
            |_| panic!("empty menu must not open"),
        );
        assert!(result.is_err());
        let worker = CACHED.take();
        CACHED.set(worker.clone());
        worker
    }

    #[test]
    fn menu_worker_is_reused_by_both_menus_then_retires_and_restarts() {
        let _sta = crate::pane::test_support::apartment();
        let first = submit_empty_selection();
        assert!(first.upgrade().is_some());
        assert!(!run_classic(null_mut(), POINT::default(), &[], "Open file location").unwrap());
        let classic = CACHED.take();
        assert!(first.ptr_eq(&classic));
        CACHED.set(classic);
        assert!(first.ptr_eq(&submit_empty_selection()));

        let start = Instant::now();
        while first.strong_count() != 0 && start.elapsed() < IDLE + Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(start.elapsed() >= IDLE - Duration::from_millis(100));
        assert!(first.upgrade().is_none());
        let next = submit_empty_selection();
        assert!(!first.ptr_eq(&next));
        assert!(next.upgrade().is_some());
    }
}
