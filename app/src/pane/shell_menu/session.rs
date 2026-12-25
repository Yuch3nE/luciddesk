//! Keep Shell's temporary wait cursor on a separate input queue. The live
//! `IContextMenu` and extension objects never leave their creating apartment.
use super::{
    ActionBar, Entry, ModernMenuAction, ModernMenuOptions, ShellIdentity, build_action_bar,
    convert_item,
};
use luciddesk_shell::{ModernContextMenu, ModernMenuSession};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, SetEvent},
    UI::WindowsAndMessaging::*,
};

mod host;
pub(crate) use host::run_menu_host;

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

#[derive(Serialize, Deserialize)]
enum Outcome {
    Done(ModernMenuAction),
    Clipboard(luciddesk_shell::FileCommand),
    Created(Vec<u16>),
}

#[derive(Serialize, Deserialize)]
struct Contents {
    actions: Vec<luciddesk_shell::QuickAction>,
    rows: Vec<luciddesk_shell::ModernMenuItem>,
    more: u32,
}

// At button-down the invocation point is not known yet. The release position
// travels with the chosen command, including across the host pipe.
#[derive(Default, Serialize, Deserialize)]
struct Choice {
    id: u32,
    x: i32,
    y: i32,
}

struct Exchange {
    ready: OwnedHandle,
    reply: OwnedHandle,
    finished: OwnedHandle,
    result: Mutex<Option<Result<Outcome, String>>>,
    view: Mutex<Option<MenuView>>,
    choice: Mutex<Choice>,
    cancelled: AtomicBool,
}

const IDLE: Duration = Duration::from_secs(5);
// Give startup a little more time to reach the first gesture. Once used,
// release all selection handlers on the normal idle deadline.
const FIRST_USE: Duration = Duration::from_secs(15);

thread_local! {
    // The owner retains no thread or event handles after the worker expires.
    static CACHED: Cell<Weak<Worker>> = const { Cell::new(Weak::new()) };
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum MenuKind<'a> {
    #[serde(borrow)]
    Compact(ModernMenuOptions<'a>),
    Classic(&'a str),
    Folder,
}

struct Request {
    exchange: Arc<Exchange>,
    owner: isize,
    point: POINT,
    selected: Arc<[ShellIdentity]>,
    kind: MenuKind<'static>,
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
    fn execute(
        &self,
        session: &mut ModernMenuSession,
        host: &mut host::Cache,
    ) -> Result<Outcome, String> {
        if self.exchange.cancelled.load(Ordering::Acquire) {
            return Ok(Outcome::Done(ModernMenuAction::None));
        }
        let owner = windows::Win32::Foundation::HWND(self.owner as _);
        let point = windows::Win32::Foundation::POINT {
            x: self.point.x,
            y: self.point.y,
        };
        match self.kind {
            MenuKind::Compact(options) => {
                let fast = session
                    .try_build_fast(&self.selected, options)
                    .map_err(|e| e.to_string())?;
                // Don't retire a warm host or start a fallback for a press
                // abandoned while the local Shell calls were in progress.
                if self.exchange.cancelled.load(Ordering::Acquire) {
                    return Ok(Outcome::Done(ModernMenuAction::None));
                }
                if let Some(menu) = fast {
                    host.retire();
                    return present(menu, owner, |contents| self.choose(contents));
                }
            }
            MenuKind::Classic(_) => {
                if luciddesk_shell::try_show_explorer_menu(owner, &self.selected, point)
                    .map_err(|e| e.to_string())?
                {
                    host.retire();
                    return Ok(Outcome::Done(ModernMenuAction::None));
                }
            }
            MenuKind::Folder => {}
        }
        host.execute(self)
    }

    fn choose(&self, contents: Contents) -> Result<Choice, String> {
        let exchange = &self.exchange;
        if exchange.cancelled.load(Ordering::Acquire) {
            return Ok(Choice::default());
        }
        let view = MenuView {
            actions: build_action_bar(contents.actions),
            rows: contents.rows.into_iter().map(convert_item).collect(),
            more: contents.more.cast_signed(),
        };
        *exchange.view.lock().unwrap() = Some(view);
        if unsafe { SetEvent(exchange.ready.as_raw_handle()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        wait(&[exchange.reply.as_raw_handle()], true, None)?;
        Ok(std::mem::take(&mut *exchange.choice.lock().unwrap()))
    }
}

// Both routes own their COM interfaces until the pane returns a command ID.
fn present(
    mut menu: ModernContextMenu,
    owner: windows::Win32::Foundation::HWND,
    choose: impl FnOnce(Contents) -> Result<Choice, String>,
) -> Result<Outcome, String> {
    let Choice { id: command, x, y } = choose(Contents {
        actions: menu.take_quick_actions(),
        rows: menu.take_items(),
        more: menu.show_more_options_id(),
    })?;
    if command == 0 || unsafe { IsWindow(owner.0) } == 0 {
        return Ok(Outcome::Done(ModernMenuAction::None));
    }
    if let Some(clipboard) = menu.clipboard_command(command) {
        return Ok(Outcome::Clipboard(clipboard));
    }
    menu.invoke(
        owner,
        command,
        Some(windows::Win32::Foundation::POINT { x, y }),
    )
    .map(Outcome::Done)
    .map_err(|e| e.to_string())
}

enum Slot {
    Warming,
    Idle,
    Pending(Request),
    Stopped,
}

struct Worker {
    wake: OwnedHandle,
    slot: Mutex<Slot>,
}

pub(super) fn prewarm_host() {
    // Reserve a short-lived worker. Clicks need not wait for startup work.
    if let Ok(worker) = Worker::start(None) {
        CACHED.set(worker);
    }
}

impl Worker {
    fn submit(request: Request) -> Result<Weak<Self>, String> {
        // Check out the worker for the whole modal loop. A nested request
        // must never be queued behind its own unanswered selection.
        if let Some(worker) = CACHED.take().upgrade() {
            let mut slot = worker.slot.lock().unwrap();
            if matches!(*slot, Slot::Warming) {
                // The child hasn't even connected yet. Retire this abandoned
                // startup attempt as soon as the connection returns.
                *slot = Slot::Stopped;
            }
            if matches!(*slot, Slot::Idle)
                || matches!(&*slot, Slot::Pending(old) if old.exchange.cancelled.load(Ordering::Acquire))
            {
                *slot = Slot::Pending(request);
                if unsafe { SetEvent(worker.wake.as_raw_handle()) } == 0 {
                    *slot = Slot::Stopped;
                    return Err(std::io::Error::last_os_error().to_string());
                }
                return Ok(Arc::downgrade(&worker));
            }
        }
        Self::start(Some(request))
    }

    fn start(first: Option<Request>) -> Result<Weak<Self>, String> {
        let worker = Arc::new(Self {
            wake: event()?,
            slot: Mutex::new(if first.is_some() {
                Slot::Idle
            } else {
                Slot::Warming
            }),
        });
        let cached = Arc::downgrade(&worker);
        std::thread::Builder::new()
            .name("menu-shell".into())
            .spawn(move || worker.serve(first))
            .map_err(|e| e.to_string())?;
        Ok(cached)
    }

    fn serve(&self, first: Option<Request>) {
        let _sta = match luciddesk_shell::ShellApartment::initialize_sta() {
            Ok(sta) => sta,
            Err(error) => {
                if let Some(request) = first {
                    *request.exchange.result.lock().unwrap() = Some(Err(error.to_string()));
                }
                return;
            }
        };
        let mut host = host::Cache::default();
        let mut request = if let Some(request) = first {
            request
        } else {
            host.prewarm();
            {
                let mut slot = self.slot.lock().unwrap();
                if matches!(*slot, Slot::Stopped) {
                    return;
                }
                *slot = Slot::Idle;
            }
            let Some(request) = self.next(FIRST_USE) else {
                return;
            };
            request
        };
        let mut session = ModernMenuSession::default();
        loop {
            // Drop all selection-specific COM objects and the result view before idling.
            let result = request.execute(&mut session, &mut host);
            *request.exchange.result.lock().unwrap() = Some(result);
            drop(request);
            let Some(next) = self.next(IDLE) else { return };
            request = next;
        }
    }

    fn next(&self, idle: Duration) -> Option<Request> {
        loop {
            let wake = wait(&[self.wake.as_raw_handle()], true, Some(idle));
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

/// A single, unclaimed right-click. Only the UI side of the exchange is
/// retained here. The command objects stay on the STA that built them.
pub(in crate::pane) struct Prepared {
    pub(super) owner: crate::pane::window::MenuOwner,
    started: Instant,
    selected: Arc<[ShellIdentity]>,
    options: ModernMenuOptions<'static>,
    pending: Pending,
}

pub(super) const PRESS_LIMIT: Duration = Duration::from_secs(2);

impl Prepared {
    pub(super) fn expired(&self) -> bool {
        self.started.elapsed() >= PRESS_LIMIT
    }

    fn matches(
        &self,
        owner: HWND,
        items: &[ShellIdentity],
        options: ModernMenuOptions<'_>,
    ) -> bool {
        self.owner.hwnd() == owner
            && self.owner.is_current()
            && !self.expired()
            && self.options == options
            && self.selected.as_ref() == items
    }
}

pub(super) fn prepare(
    owner: HWND,
    identities: &[ShellIdentity],
    options: ModernMenuOptions<'static>,
) -> Option<Prepared> {
    if identities.is_empty() {
        return None;
    }
    crate::pane::menu_idle::note_activity();
    let selected = Arc::from(identities);
    Some(Prepared {
        owner: crate::pane::window::MenuOwner::capture(owner),
        started: Instant::now(),
        pending: Pending::start(
            owner,
            POINT::default(),
            Arc::clone(&selected),
            MenuKind::Compact(options),
        )
        .ok()?,
        selected,
        options,
    })
}

pub(super) fn run(
    owner: HWND,
    point: POINT,
    identities: &[ShellIdentity],
    options: ModernMenuOptions<'static>,
    prepared: Option<Prepared>,
    show: impl FnOnce(MenuView) -> i32,
) -> Result<ModernMenuAction, String> {
    let pending = match prepared.filter(|p| p.matches(owner, identities, options)) {
        Some(p) => p.pending,
        None => Pending::start(owner, point, identities.into(), MenuKind::Compact(options))?,
    };
    pending
        .finish(owner, point, show)?
        .action(owner, identities)
}

pub(super) fn run_classic(
    owner: HWND,
    point: POINT,
    identities: &[ShellIdentity],
    label: &'static str,
) -> Result<bool, String> {
    let action = Pending::start(owner, point, identities.into(), MenuKind::Classic(label))?
        .finish(owner, point, |_| 0)?
        .action(owner, identities)?;
    Ok(matches!(action, ModernMenuAction::Rename))
}

pub(in crate::pane) fn run_folder(
    owner: HWND,
    point: POINT,
    path: &Path,
) -> Result<luciddesk_shell::FolderMenuResult, String> {
    use luciddesk_shell::FolderMenuResult;
    let item = ShellIdentity::FileSystem {
        path: path.to_owned(),
        file_id: None,
        volume_id: None,
    };
    let result = Pending::start(owner, point, Arc::from([item]), MenuKind::Folder)
        .and_then(|pending| pending.finish(owner, point, |_| 0));
    luciddesk_shell::clear_file_menu_busy_cursor();
    match result? {
        Outcome::Created(wide) => Ok(FolderMenuResult::Invoked {
            created: Some(OsString::from_wide(&wide).into()),
        }),
        Outcome::Done(ModernMenuAction::Invoked) => Ok(FolderMenuResult::Invoked { created: None }),
        Outcome::Done(ModernMenuAction::None) => Ok(FolderMenuResult::Cancelled),
        _ => Err("Unexpected folder menu response".into()),
    }
}

struct Pending {
    exchange: Arc<Exchange>,
    worker: Weak<Worker>,
    finished: bool,
}

impl Pending {
    fn start(
        owner: HWND,
        point: POINT,
        selected: Arc<[ShellIdentity]>,
        kind: MenuKind<'static>,
    ) -> Result<Self, String> {
        let exchange = Arc::new(Exchange {
            ready: event()?,
            reply: event()?,
            finished: event()?,
            result: Mutex::new(None),
            view: Mutex::new(None),
            choice: Mutex::new(Choice::default()),
            cancelled: AtomicBool::new(false),
        });
        let worker = Worker::submit(Request {
            exchange: Arc::clone(&exchange),
            owner: owner as isize,
            point,
            selected,
            kind,
        })?;
        Ok(Self {
            exchange,
            worker,
            finished: false,
        })
    }

    fn finish(
        mut self,
        owner: HWND,
        point: POINT,
        show: impl FnOnce(MenuView) -> i32,
    ) -> Result<Outcome, String> {
        let _menu = crate::pane::menu_idle::MenuScope::enter(false);
        let exchange = &self.exchange;
        let finished = exchange.finished.as_raw_handle();
        if wait(&[exchange.ready.as_raw_handle(), finished], false, None)? == 0 {
            let view = exchange.view.lock().unwrap().take().unwrap();
            if unsafe { IsWindow(owner) } != 0 {
                let id = show(view).max(0) as u32;
                *exchange.choice.lock().unwrap() = Choice {
                    id,
                    x: point.x,
                    y: point.y,
                };
            }
            unsafe { SetEvent(exchange.reply.as_raw_handle()) };
            wait(&[finished], false, None)?;
        }
        self.finished = true;
        let result = exchange.result.lock().unwrap().take();
        result.ok_or_else(|| "Shell menu STA stopped unexpectedly".to_owned())?
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        // Cancellation must never wait inside a window procedure. A request
        // already building will see this flag or receive the default choice.
        if !self.finished {
            self.exchange.cancelled.store(true, Ordering::Release);
            unsafe { SetEvent(self.exchange.reply.as_raw_handle()) };
        }
        let _ = CACHED.try_with(|cache| cache.set(std::mem::take(&mut self.worker)));
    }
}

impl Outcome {
    fn action(self, owner: HWND, identities: &[ShellIdentity]) -> Result<ModernMenuAction, String> {
        match self {
            Self::Done(action) => Ok(action),
            Self::Created(_) => Err("Unexpected item menu response".into()),
            Self::Clipboard(command) => {
                let completed = luciddesk_shell::invoke_menu_clipboard(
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_press_releases_a_ready_menu_and_reuses_the_worker() {
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Abandoned press")
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        let temp = tempfile::tempdir().unwrap();
        let item = |name: &str| {
            let path = temp.path().join(name);
            std::fs::write(&path, b"sample").unwrap();
            ShellIdentity::FileSystem {
                path,
                volume_id: None,
                file_id: None,
            }
        };
        let items = [item("a.txt"), item("b.txt")];
        let options = super::super::menu_options(true);
        let mut p = prepare(hwnd, &items, options).unwrap();
        assert!(p.matches(hwnd, &items, options));
        assert!(!p.matches(null_mut(), &items, options));
        assert!(!p.matches(hwnd, &items[..1], options));
        assert!(!p.matches(hwnd, &[items[1].clone(), items[0].clone()], options));
        assert!(!p.matches(
            hwnd,
            &items,
            ModernMenuOptions {
                allow_rename: false,
                ..options
            }
        ));
        assert!(!p.matches(
            hwnd,
            &items,
            ModernMenuOptions {
                cut_label: "changed",
                ..options
            }
        ));
        p.started -= PRESS_LIMIT;
        assert!(!p.matches(hwnd, &items, options));

        let exchange = Arc::clone(&p.pending.exchange);
        let worker = p.pending.worker.clone();
        let limit = Some(Duration::from_secs(20));
        assert_eq!(
            wait(
                &[
                    exchange.ready.as_raw_handle(),
                    exchange.finished.as_raw_handle()
                ],
                false,
                limit
            ),
            Ok(0)
        );
        drop(p);
        assert_eq!(
            wait(&[exchange.finished.as_raw_handle()], false, limit),
            Ok(0)
        );
        assert!(matches!(
            *exchange.result.lock().unwrap(),
            Some(Ok(Outcome::Done(ModernMenuAction::None)))
        ));
        assert!(worker.ptr_eq(&submit_empty_selection()));
    }

    #[test]
    fn full_commands_round_trip_to_the_pane_without_invoking_on_cancel() {
        let _sta = crate::pane::test_support::apartment();
        let owner = windows_window::Window::new("Isolated selection test")
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.txt");
        std::fs::write(&path, "sample").unwrap();
        let items = [ShellIdentity::FileSystem {
            path: path.clone(),
            volume_id: None,
            file_id: None,
        }];
        let mut options = super::super::menu_options(true);
        options.include_copy_as_path = false;
        // Unlike Shell-supplied action labels, this string always comes from the pane.
        options.show_more_options_label = "更多 \"M\"";
        for expected in [
            ModernMenuAction::Rename,
            ModernMenuAction::ShowMoreOptions,
            ModernMenuAction::None,
        ] {
            let prepared = prepare(owner.hwnd().cast(), &items, options).unwrap();
            let exchange = Arc::clone(&prepared.pending.exchange);
            let result = run(
                owner.hwnd().cast(),
                POINT::default(),
                &items,
                options,
                Some(prepared),
                |view| {
                    assert!(!exchange.cancelled.load(Ordering::Acquire));
                    assert!(exchange.view.lock().unwrap().is_none());
                    let actions = view.actions.unwrap();
                    let rename = actions.buttons.iter().find(|b| b.shortcut == "F2").unwrap();
                    assert!(rename.enabled);
                    let more = view.rows.iter().find(|row| row.id == view.more).unwrap();
                    assert_eq!(more.label, options.show_more_options_label);
                    match expected {
                        ModernMenuAction::Rename => rename.id,
                        ModernMenuAction::ShowMoreOptions => view.more,
                        _ => 0,
                    }
                },
            );
            assert_eq!(result.unwrap(), expected);
            assert_eq!(std::fs::read(&path).unwrap(), b"sample");
        }
    }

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
                None,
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
        let pane = hwnd as isize;
        let observer = std::thread::spawn(move || unsafe {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(10));
                let popup = FindWindowW(windows_sys::w!("#32768"), null());
                if popup.is_null() || IsWindowVisible(popup) == 0 {
                    continue;
                }
                let mut pid = 0;
                let thread = GetWindowThreadProcessId(popup, &raw mut pid);
                let mut info = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                if pid != std::process::id()
                    && GetGUIThreadInfo(thread, &raw mut info) != 0
                    && GetWindow(info.hwndMenuOwner, GW_OWNER) == pane as HWND
                {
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
            assert_ne!(
                observer.join().unwrap(),
                GetWindowThreadProcessId(hwnd, null_mut())
            );
        }
    }

    fn submit_empty_selection() -> Weak<Worker> {
        let result = run(
            null_mut(),
            POINT::default(),
            &[],
            super::super::menu_options(true),
            None,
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
