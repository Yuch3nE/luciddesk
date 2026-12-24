//! One Explorer STA per filter session. Reuse idle menu hosts and keep command
//! dialogs alive when changing targets; all Shell objects stay on this thread.
use super::{super::wire::MenuContext, MenuHost, selection::ResolvedTargets};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::{Win32::Foundation::E_FAIL, core::Result};
use windows_sys::Win32::{
    Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
    System::{Com::*, LibraryLoader::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

type ReplyResult<T> = std::result::Result<T, i32>;

struct Reply<T> {
    sender: Option<mpsc::SyncSender<ReplyResult<T>>>,
    ready: Wake,
}

enum Wake {
    Event(Arc<RequestSignal>),
    Desktop { view: isize, message: u32, tag: usize },
}

impl<T> Reply<T> {
    fn send(self, result: ReplyResult<T>) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(result);
        }
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        // Publish the result or disconnection before waking the desktop STA.
        drop(self.sender.take());
        match &self.ready {
            Wake::Event(signal) => signal.notify(),
            Wake::Desktop { view, message, tag } => unsafe {
                // A wake carries no pointers or result. Only the desktop STA
                // can consume its current receiver, even after a late post.
                PostMessageW(*view as _, *message, *tag, 0);
            },
        }
    }
}

pub struct Preparation {
    pub sequence: u32,
    result: mpsc::Receiver<ReplyResult<isize>>,
    deadline: Instant,
}

impl Preparation {
    pub fn poll(&self, worker: &Worker) -> Option<Result<isize>> {
        let result = match self.result.try_recv() {
            Ok(Ok(hwnd)) => Ok(hwnd),
            Ok(Err(code)) => Err(windows::core::HRESULT(code).into()),
            Err(mpsc::TryRecvError::Disconnected) => Err(E_FAIL.into()),
            Err(mpsc::TryRecvError::Empty) if Instant::now() < self.deadline => return None,
            Err(mpsc::TryRecvError::Empty) => {
                Err(windows::Win32::Foundation::ERROR_TIMEOUT.to_hresult().into())
            }
        };
        if let Some(active) = worker.active.borrow_mut().as_mut() {
            match &result {
                Ok(hwnd) => active.hwnd = *hwnd,
                Err(_) => active.cancel(),
            }
        }
        Some(result)
    }
}
enum Request {
    Prepare {
        names: Vec<String>,
        context: MenuContext,
        reply: Reply<isize>,
        cancelled: Arc<AtomicBool>,
    },
    Finish,
    Cancel {
        reply: Reply<()>,
    },
    Shutdown,
}
pub struct Worker {
    requests: mpsc::Sender<Request>,
    signal: Arc<RequestSignal>,
    thread: std::thread::JoinHandle<()>,
    active: RefCell<Option<ActiveInvocation>>,
}

// The worker owns a reference until its wait loop exits; closing a HANDLE
// while another thread is waiting on it would be undefined behavior.
struct RequestSignal(isize);
impl RequestSignal {
    fn new() -> Result<Arc<Self>> {
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if handle.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        Ok(Arc::new(Self(handle as isize)))
    }
    fn notify(&self) {
        unsafe { SetEvent(self.0 as _); }
    }
}
impl Drop for RequestSignal {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0 as _); }
    }
}

struct ActiveInvocation {
    cancelled: Arc<AtomicBool>,
    hwnd: isize,
}
impl ActiveInvocation {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if self.hwnd != 0 {
            unsafe { PostMessageW(self.hwnd as _, WM_CANCELMODE, 0, 0); }
        }
    }
}
impl Worker {
    pub fn create() -> Result<Self> {
        let (requests, receiver) = mpsc::channel();
        let signal = RequestSignal::new()?;
        let worker_signal = signal.clone();
        let thread = std::thread::Builder::new()
            .name("LucidDesk native menu".into())
            .spawn(move || unsafe {
                let initialized = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
                if initialized < 0 {
                    return;
                }
                let mut current: Option<MenuHost> = None;
                let mut retired: Vec<MenuHost> = Vec::new();
                let mut last_cleanup = Instant::now();
                'worker: loop {
                    loop {
                        match receiver.try_recv() {
                            Ok(Request::Prepare {
                                names,
                                context,
                                reply,
                                cancelled,
                            }) => {
                                if cancelled.load(Ordering::Acquire) {
                                    continue;
                                }
                                let result = prepare_host(
                                    &mut current,
                                    &mut retired,
                                    &names,
                                    context,
                                    &cancelled,
                                )
                                .map_err(|error| error.code().0);
                                if cancelled.load(Ordering::Acquire) {
                                    if let Some(host) = &current {
                                        let _ = host.finish(true);
                                    }
                                    continue;
                                }
                                reply.send(result);
                            }
                            Ok(Request::Finish) => {
                                if let Some(host) = &current {
                                    let _ = host.finish(false);
                                }
                            }
                            Ok(Request::Cancel { reply }) => {
                                let result =
                                    current.as_ref().map_or(Ok(()), |host| host.finish(true));
                                reply.send(result.map_err(|e| e.code().0));
                            }
                            Ok(Request::Shutdown) => break 'worker,
                            Err(mpsc::TryRecvError::Disconnected) => break 'worker,
                            Err(mpsc::TryRecvError::Empty) => break,
                        }
                    }
                    if !pump_messages() {
                        break;
                    }
                    if !retired.is_empty() && last_cleanup.elapsed() >= Duration::from_secs(1) {
                        retired.retain(MenuHost::has_owned_windows);
                        last_cleanup = Instant::now();
                    }
                    let timeout = if retired.is_empty() {
                        INFINITE
                    } else {
                        Duration::from_secs(1).saturating_sub(last_cleanup.elapsed())
                            .as_millis().max(1) as u32
                    };
                    let handles = [worker_signal.0 as _];
                    if MsgWaitForMultipleObjectsEx(1, handles.as_ptr(), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                        == windows_sys::Win32::Foundation::WAIT_FAILED
                    {
                        break;
                    }
                }
                drop(current);
                drop(retired);
                CoUninitialize();
                // Also covers a class registered before a failed host creation.
                super::unregister_host_class();
            })
            .map_err(|error| windows::core::Error::new(E_FAIL, error.to_string()))?;
        super::super::library::keep_thread(&thread)?;
        Ok(Self {
            requests,
            signal,
            thread,
            active: RefCell::new(None),
        })
    }
    pub fn is_alive(&self) -> bool {
        !self.thread.is_finished()
    }
    fn send(&self, request: Request) -> Result<()> {
        self.requests.send(request).map_err(|_| windows::core::Error::from_hresult(E_FAIL))?;
        self.signal.notify();
        Ok(())
    }
    pub fn begin_prepare(
        &self, names: &[String], context: MenuContext, sequence: u32,
        view: isize, message: u32, tag: usize,
    ) -> Result<Preparation> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::sync_channel(1);
        self.send(Request::Prepare {
            names: names.to_vec(),
            context,
            reply: Reply {
                sender: Some(sender),
                ready: Wake::Desktop { view, message, tag },
            },
            cancelled: cancelled.clone(),
        })?;
        *self.active.borrow_mut() = Some(ActiveInvocation {
            cancelled,
            hwnd: 0,
        });
        Ok(Preparation { sequence, result, deadline: Instant::now() + Duration::from_secs(3) })
    }
    #[cfg(test)]
    pub fn prepare(&self, names: &[String], context: MenuContext) -> Result<isize> {
        let owner = isize::try_from(context.owner).unwrap();
        let pending = self.begin_prepare(names, context, 1, owner, WM_NULL, 0)?;
        loop {
            if let Some(result) = pending.poll(self) { return result; }
            if !pump_messages() { return Err(E_FAIL.into()); }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    pub fn finish(&self, cancel: bool) -> Result<()> {
        // Properties may still own a modal loop on the Shell STA. Normal
        // dismissal only queues cleanup and never allocates an unused reply.
        if !cancel {
            return self.send(Request::Finish);
        }
        if let Some(active) = self.active.borrow().as_ref() {
            active.cancel();
        }
        // Return only after the menu STA has dismissed/closed the presenter.
        // If an extension stalls, its atomic token still prevents later display
        // and command invocation; never forcibly terminate Explorer's thread.
        self.request_reply(
            Duration::from_secs(2),
            "菜单取消等待超时，已保留取消标记",
            |reply| Request::Cancel { reply },
        )
    }

    fn request_reply<T>(
        &self,
        timeout: Duration,
        timeout_message: &str,
        request: impl FnOnce(Reply<T>) -> Request,
    ) -> Result<T> {
        let (sender, result) = mpsc::sync_channel(1);
        let ready = RequestSignal::new()?;
        self.send(request(Reply {
            sender: Some(sender),
            ready: Wake::Event(ready.clone()),
        }))?;
        let deadline = Instant::now() + timeout;
        let handles = [ready.0 as _];
        loop {
            match result.try_recv() {
                Ok(Ok(value)) => return Ok(value),
                Ok(Err(code)) => return Err(windows::core::HRESULT(code).into()),
                Err(mpsc::TryRecvError::Disconnected) => return Err(E_FAIL.into()),
                Err(mpsc::TryRecvError::Empty) => {}
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(windows::core::Error::new(E_FAIL, timeout_message));
            }
            // Service synchronous COM calls while the desktop filter borrows
            // its state. Queued requests must wait until that borrow ends.
            let milliseconds = remaining.as_millis().clamp(1, u128::from(u32::MAX - 1)) as u32;
            unsafe {
                let wake = MsgWaitForMultipleObjectsEx(
                    1,
                    handles.as_ptr(),
                    milliseconds,
                    QS_SENDMESSAGE,
                    MWMO_INPUTAVAILABLE,
                );
                if wake == WAIT_FAILED {
                    return Err(windows::core::Error::from_thread());
                }
                if wake == WAIT_OBJECT_0 + 1 {
                    let mut message = MSG::default();
                    PeekMessageW(
                        &raw mut message,
                        std::ptr::null_mut(),
                        WM_NULL,
                        WM_NULL,
                        PM_NOREMOVE | PM_QS_SENDMESSAGE,
                    );
                }
            }
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(active) = self.active.get_mut() {
            active.cancel();
        }
        let _ = self.send(Request::Shutdown);
    }
}

/// Runs only on the menu STA; resolve before replacing a useful host and keep
/// hosts with outstanding command dialogs alive until the periodic cleanup.
fn prepare_host(
    current: &mut Option<MenuHost>,
    retired: &mut Vec<MenuHost>,
    names: &[String],
    context: MenuContext,
    cancelled: &Arc<AtomicBool>,
) -> Result<isize> {
    if current.as_ref().is_some_and(MenuHost::is_busy) {
        return Err(
            windows::Win32::Foundation::ERROR_BUSY.to_hresult().into(),
        );
    }
    let targets = ResolvedTargets::resolve(names)?;
    if let Some(host) = current.as_mut() {
        // A transient presenter failure must not pin the session to classic
        // menus forever. Keep the fallback for this invocation, then retry
        // creation on the next request. Healthy compact hosts remain cached.
        if host.presenter.is_some() {
            match host.reprepare(&targets, context, cancelled.clone()) {
                Ok(true) => return host.view_hwnd(),
                Ok(false) => {},
                Err(_) => {
                    // Refreshing the cached Shell view can fail after changing
                    // the collection. Do not reuse any of its partial state.
                    host.invalidate();
                }
            }
        }
    }
    if cancelled.load(Ordering::Acquire) {
        return Err(windows::Win32::Foundation::E_ABORT.into());
    }
    // Tear down an idle presenter before initializing its replacement.
    if let Some(previous) = current.take() {
        if previous.has_owned_windows() {
            retired.push(previous);
        }
    }
    let next = MenuHost::create(&targets, context, cancelled.clone())?;
    let hwnd = next.view_hwnd()?;
    *current = Some(next);
    Ok(hwnd)
}

// Runs on the independent menu STA, where WinUI and posted input must dispatch.
fn pump_messages() -> bool {
    unsafe {
        let mut msg = MSG::default();
        for _ in 0..32 {
            if PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                break;
            }
            if msg.message == WM_QUIT {
                return false;
            }
            let module = GetModuleHandleW(windows_sys::w!("Microsoft.UI.Windowing.Core.dll"));
            let consumed = GetProcAddress(module, windows_sys::s!("ContentPreTranslateMessage"))
                .is_some_and(|proc| {
                    let translate: unsafe extern "system" fn(*const MSG) -> i32 =
                        std::mem::transmute(proc);
                    translate(&msg) != 0
                });
            if !consumed {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a native Shell view and Win11 Presenter"]
    fn compact_presenter_is_reused_across_pane_owners() {
        use super::super::{MENU_CLOSED, MENU_INVOCATION};

        fn wait_for(message: &str, mut done: impl FnMut() -> bool) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !done() {
                assert!(Instant::now() < deadline, "{message}");
                assert!(pump_messages());
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        unsafe {
            windows::Win32::System::Ole::OleInitialize(None).unwrap();
            let owners = [40, 440].map(|x| {
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, windows_sys::w!("STATIC"),
                    windows_sys::w!("Compact menu switch fixture"), WS_POPUP,
                    x, 80, 320, 120, std::ptr::null_mut(), std::ptr::null_mut(),
                    std::ptr::null_mut(), std::ptr::null());
                assert!(!hwnd.is_null());
                hwnd
            });
            let dir = tempfile::tempdir().unwrap();
            let worker = Worker::create().unwrap();
            let dismiss = RegisterWindowMessageW(windows_sys::w!("LucidDesk.IsolatedMenu.Dismiss.v1"));
            assert_ne!(dismiss, 0);
            let mut first_host = None;
            for (index, owner) in owners.into_iter().enumerate() {
                let path = dir.path().join(format!("menu-target-{index}.txt"));
                std::fs::write(&path, "menu handoff fixture").unwrap();
                let host = worker.prepare(&[path.to_string_lossy().into_owned()],
                    MenuContext { owner: owner as u64, x: 110 + index as i32 * 400, y: 120 }).unwrap();
                assert_eq!(*first_host.get_or_insert(host), host);
                let hwnd = host as windows_sys::Win32::Foundation::HWND;
                assert_eq!(GetPropW(hwnd, windows_sys::w!("LucidDesk.Menu.Presenter")) as usize, 1);
                let invocation = GetPropW(hwnd, MENU_INVOCATION) as usize;
                assert_ne!(invocation, 0);
                assert_ne!(PostMessageW(hwnd, dismiss, invocation, 0), 0);
                wait_for("dismissal was not acknowledged", || !GetPropW(hwnd, MENU_CLOSED).is_null());
                worker.finish(false).unwrap();
            }
            worker.send(Request::Shutdown).unwrap();
            wait_for("menu worker did not exit", || !worker.is_alive());
            for owner in owners { DestroyWindow(owner); }
            windows::Win32::System::Ole::OleUninitialize();
        }
    }

    #[test]
    #[ignore = "creates a native Shell view; run separately outside the restricted test sandbox"]
    fn fallback_host_is_replaced_on_the_next_request() {
        unsafe {
            windows::Win32::System::Ole::OleInitialize(None).unwrap();
            let owner = CreateWindowExW(0, windows_sys::w!("STATIC"), windows_sys::w!(""),
                WS_POPUP, 0, 0, 640, 480, std::ptr::null_mut(), std::ptr::null_mut(),
                std::ptr::null_mut(), std::ptr::null());
            assert!(!owner.is_null());
            let path = std::env::temp_dir().join(format!("luciddesk-menu-retry-{}.txt", std::process::id()));
            std::fs::write(&path, b"owned menu retry fixture").unwrap();
            {
                let names = vec![path.to_string_lossy().into_owned()];
                let targets = ResolvedTargets::resolve(&names).unwrap();
                let context = MenuContext { owner: owner as u64, x: 20, y: 20 };
                let cancelled = Arc::new(AtomicBool::new(false));
                let fallback = MenuHost::create_impl(&targets, context, cancelled.clone(), false).unwrap();
                let marker = windows_sys::w!("LucidDesk.Test.FallbackHost");
                assert_ne!(SetPropW(fallback.view_hwnd().unwrap() as _, marker, 1usize as _), 0);
                let mut current = Some(fallback);
                let mut retired = Vec::new();
                let hwnd = prepare_host(&mut current, &mut retired, &names, context, &cancelled).unwrap();
                assert!(GetPropW(hwnd as _, marker).is_null(), "a fallback host must not remain cached");
                assert!(retired.is_empty());
                assert_eq!(current.as_ref().unwrap().names, names);
            }
            std::fs::remove_file(path).unwrap();
            DestroyWindow(owner);
            windows::Win32::System::Ole::OleUninitialize();
        }
    }

    #[test]
    fn stalled_prepare_returns_to_desktop_and_cancels_late_result() {
        let (requests, receiver) = mpsc::channel();
        let worker = Worker {
            requests,
            signal: RequestSignal::new().unwrap(),
            thread: std::thread::spawn(|| {}),
            active: RefCell::new(None),
        };
        let context = MenuContext { owner: 1, x: 0, y: 0 };
        let mut pending = worker.begin_prepare(&["test".into()], context, 39, 0, WM_NULL, 0).unwrap();
        let Request::Prepare { reply, cancelled, .. } = receiver.try_recv().unwrap() else {
            panic!("missing preparation");
        };
        assert!(pending.poll(&worker).is_none());
        assert!(!cancelled.load(Ordering::Acquire));
        pending.deadline = Instant::now();
        let error = pending.poll(&worker).unwrap().unwrap_err();
        assert_eq!(error.code(), windows::Win32::Foundation::ERROR_TIMEOUT.to_hresult());
        assert!(cancelled.load(Ordering::Acquire));
        drop(pending);
        drop(worker);
        assert!(matches!(receiver.try_recv(), Ok(Request::Shutdown)));
        reply.send(Ok(42));
        assert!(cancelled.load(Ordering::Acquire));
    }

    #[test]
    fn idle_worker_wakes_for_requests_and_shutdown() {
        let worker = Worker::create().unwrap();
        worker.finish(true).unwrap();
        worker.send(Request::Shutdown).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while worker.is_alive() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(!worker.is_alive());
    }

    #[test]
    fn dropping_worker_signals_shutdown_without_waiting_for_a_timeout() {
        let (requests, receiver) = mpsc::channel();
        let signal = RequestSignal::new().unwrap();
        let waiting = signal.clone();
        let (done, completion) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            assert_eq!(unsafe { WaitForSingleObject(waiting.0 as _, 3000) }, 0);
            assert!(matches!(receiver.recv().unwrap(), Request::Shutdown));
            done.send(()).unwrap();
        });
        drop(Worker { requests, signal, thread, active: RefCell::new(None) });
        completion.recv_timeout(Duration::from_secs(3)).unwrap();
    }

    #[test]
    fn modal_worker_does_not_block_normal_finish_and_cancel_propagates_close_failure() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let (requests, receiver) = mpsc::channel();
        let (unblock, modal) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            // Simulate a Properties dialog keeping the Shell worker occupied.
            modal.recv().unwrap();
            assert!(matches!(receiver.recv().unwrap(), Request::Finish));
            let Request::Cancel { reply } = receiver.recv().unwrap() else {
                panic!("Expected a cancellation acknowledgement request");
            };
            reply.send(Err(windows::Win32::Foundation::E_ACCESSDENIED.0));
        });
        let worker = Worker {
            requests,
            signal: RequestSignal::new().unwrap(),
            thread,
            active: RefCell::new(Some(ActiveInvocation { cancelled: cancelled.clone(), hwnd: 0 })),
        };
        worker.finish(false).unwrap();
        unblock.send(()).unwrap();
        assert_eq!(
            worker.finish(true).unwrap_err().code(),
            windows::Win32::Foundation::E_ACCESSDENIED
        );
        assert!(cancelled.load(Ordering::Acquire));
        drop(worker);
        assert!(cancelled.load(Ordering::Acquire), "retiring a failed worker must not revive late commands");
    }
}
