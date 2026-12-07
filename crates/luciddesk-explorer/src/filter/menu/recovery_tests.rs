//! Exercise the production observer and Shell worker on real HWNDs. Inject the
//! extension delay at the transition boundary, without installing an extension.
use super::{worker::Worker, *};
use luciddesk_shell::{MenuInvocation, show_isolated_item_menu};
use std::{
    thread,
    time::{Duration, Instant},
};

const ACTION: *const u16 = windows_sys::w!("LucidDesk.Test.MenuAction");
const RELEASE: *const u16 = windows_sys::w!("LucidDesk.Test.MenuRelease");
const OUTCOME: *const u16 = windows_sys::w!("LucidDesk.Test.MenuOutcome");
pub(super) const FORCE_OPEN_ERROR: *const u16 = windows_sys::w!("LucidDesk.Test.MenuOpenError");
const STALL_EXPANSION: usize = 1;
const SLOW_RENAME: usize = 2;
const REPLAY_RENAME: usize = 3;
const OPEN_CLASSIC: usize = 4;

pub(super) unsafe fn simulate(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    invocation_id: usize,
    callbacks: &MenuCallbacks,
) -> bool {
    if message != callbacks.open_message {
        return false;
    }
    unsafe {
        if GetPropW(hwnd, session::INVOCATION) as usize != invocation_id {
            return false;
        }
        let action = RemovePropW(hwnd, ACTION) as usize;
        if action == 0 {
            return false;
        }
        let invocation = callbacks.invocation.ticket(hwnd);
        match action {
            STALL_EXPANSION => {
                // The compact flyout has closed, and the extension stops inside
                // the native expansion callback, before the classic menu exists.
                let _expansion = callback::Expansion::begin(HWND(hwnd), &invocation);
                invocation.set(session::CLOSED, 1);
                let release = RemovePropW(hwnd, RELEASE);
                windows_sys::Win32::System::Threading::WaitForSingleObject(release, 15_000);
                windows_sys::Win32::Foundation::CloseHandle(release);
            }
            SLOW_RENAME => {
                let routing = invocation.route();
                invocation.set(session::CLOSED, 1);
                thread::sleep(Duration::from_millis(750));
                let outcome = if invocation.rename().is_ok() { 1 } else { 2 };
                invocation.set(OUTCOME, outcome);
                drop(routing);
                callbacks.previous_test_command.replace(Some(invocation));
            }
            REPLAY_RENAME | OPEN_CLASSIC => {
                if action == REPLAY_RENAME {
                    let rejected = callbacks
                        .previous_test_command
                        .borrow_mut()
                        .take()
                        .is_some_and(|previous| previous.rename().is_err());
                    invocation.set(OUTCOME, if rejected { 1 } else { 2 });
                }
                let root = GetAncestor(hwnd, GA_ROOT);
                let style = GetWindowLongPtrW(root, GWL_EXSTYLE);
                SetWindowLongPtrW(root, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE as isize));
                ShowWindow(root, SW_SHOWNOACTIVATE);
                SetForegroundWindow(root);
                SetPropW(hwnd, FORCE_OPEN_ERROR, 1usize as _);
                let result = callbacks
                    .view
                    .GetItemObject(SVGIO_SELECTION as u32)
                    .and_then(|menu| {
                        let menu = commands::wrap_cancellable(
                            menu,
                            callbacks.first.clone(),
                            callbacks.invocation.ticket(hwnd),
                        );
                        callbacks.show_popup(hwnd, &menu, callbacks.context.get())
                    });
                if let Err(error) = result {
                    invocation.set(session::OPEN_ERROR, error.code().0 as u32 as usize);
                }
            }
            _ => return false,
        }
    }
    true
}

struct Owner(HWND);
impl Owner {
    fn create() -> Self {
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                windows_sys::w!("LucidDesk menu recovery fixture"),
                WS_OVERLAPPEDWINDOW,
                200,
                200,
                420,
                280,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!hwnd.is_null());
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            Self(HWND(hwnd))
        }
    }

    fn prepare(&self, worker: &Worker, path: &std::path::Path, action: usize) -> (HWND, usize) {
        let host = HWND(
            worker
                .prepare(
                    &[path.to_string_lossy().into_owned()],
                    MenuContext {
                        owner: self.0.0 as u64,
                        x: 310,
                        y: 270,
                    },
                )
                .unwrap() as _,
        );
        let invocation = unsafe { GetPropW(host.0, session::INVOCATION) } as usize;
        assert_ne!(invocation, 0);
        assert_eq!(
            unsafe { GetPropW(host.0, windows_sys::w!("LucidDesk.Menu.Presenter")) } as usize,
            1
        );
        unsafe {
            assert_ne!(SetPropW(host.0, ACTION, action as _), 0);
        }
        (host, invocation)
    }

    fn show_classic_and_cancel(&self, host: HWND, id: usize) {
        unsafe extern "system" fn visible_classic(
            hwnd: windows_sys::Win32::Foundation::HWND,
            result: isize,
        ) -> i32 {
            unsafe {
                if GetClassLongPtrW(hwnd, GCW_ATOM) == 32768 && IsWindowVisible(hwnd) != 0 {
                    *(result as *mut bool) = true;
                    return 0;
                }
            }
            1
        }

        let hwnd = host.0 as isize;
        let dismiss = thread::spawn(move || unsafe {
            let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
            let thread_id = GetWindowThreadProcessId(hwnd, null_mut());
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let mut visible = false;
                EnumThreadWindows(thread_id, Some(visible_classic), (&raw mut visible) as _);
                if visible {
                    thread::sleep(Duration::from_millis(120));
                    luciddesk_shell::request_isolated_menu_dismiss(HWND(hwnd), id);
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                thread::sleep(Duration::from_millis(15));
            }
        });
        let opened = show_isolated_item_menu(self.0, host, MenuInvocation::Mouse);
        assert!(
            dismiss.join().unwrap(),
            "the next menu must display a native popup"
        );
        opened.unwrap();
        assert_eq!(
            unsafe { GetPropW(host.0, windows_sys::w!("LucidDesk.Menu.Presenter")) } as usize,
            2
        );
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0.0);
        }
    }
}

#[test]
#[ignore = "injects a delay on a standalone Windows Shell STA, then opens a native menu"]
fn stuck_more_options_transition_recovers_on_a_new_worker() {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_TIMEOUT, HANDLE},
        System::Threading::{CreateEventW, GetCurrentProcess, SetEvent},
    };
    struct Release(HANDLE);
    impl Drop for Release {
        fn drop(&mut self) {
            unsafe {
                SetEvent(self.0);
                CloseHandle(self.0);
            }
        }
    }
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    let owner = Owner::create();
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("expand.txt");
    std::fs::write(&target, "fixture").unwrap();

    let first = Worker::create().unwrap();
    let (host, _) = owner.prepare(&first, &target, STALL_EXPANSION);
    let release = Release(unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) });
    assert!(!release.0.is_null());
    let mut worker_event = null_mut();
    unsafe {
        let process = GetCurrentProcess();
        assert_ne!(
            DuplicateHandle(
                process,
                release.0,
                process,
                &raw mut worker_event,
                0,
                0,
                DUPLICATE_SAME_ACCESS
            ),
            0
        );
        assert_ne!(SetPropW(host.0, RELEASE, worker_event), 0);
    }
    let start = Instant::now();
    let error = show_isolated_item_menu(owner.0, host, MenuInvocation::Mouse).unwrap_err();
    let timed_out_after = start.elapsed();
    assert_eq!(
        error.code(),
        windows::core::WIN32_ERROR(ERROR_TIMEOUT).to_hresult()
    );
    assert!((Duration::from_secs(5)..Duration::from_secs(9)).contains(&timed_out_after));
    assert!(first.finish(true).is_err());
    drop(first);

    let second = Worker::create().unwrap();
    let (new_host, id) = owner.prepare(&second, &target, OPEN_CLASSIC);
    assert_ne!(
        host, new_host,
        "the stalled STA must still be holding the old host"
    );
    owner.show_classic_and_cancel(new_host, id);
    second.finish(false).unwrap();
    drop(release);
    eprintln!(
        "expansion timed out at {timed_out_after:?}; the next native popup closed normally by {:?}",
        start.elapsed()
    );
}

#[test]
#[ignore = "injects delayed rename classification and opens a native menu on the reused Shell view"]
fn delayed_rename_is_received_once_and_cannot_cross_to_next_popup() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    let owner = Owner::create();
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.txt");
    for path in [&first, &second] {
        std::fs::write(path, "fixture").unwrap();
    }
    let worker = Worker::create().unwrap();
    let (host, first_id) = owner.prepare(&worker, &first, SLOW_RENAME);
    show_isolated_item_menu(owner.0, host, MenuInvocation::Mouse).unwrap();
    assert!(session::rename_requested(host.0, first_id));
    assert!(unsafe { GetPropW(host.0, OUTCOME) } as usize == 1);
    worker.finish(false).unwrap();

    let (next_host, next_id) = owner.prepare(&worker, &second, REPLAY_RENAME);
    assert_eq!(host, next_host);
    assert_ne!(first_id, next_id);
    owner.show_classic_and_cancel(next_host, next_id);
    assert_eq!(unsafe { GetPropW(next_host.0, OUTCOME) } as usize, 1);
    assert!(!session::rename_requested(next_host.0, first_id));
    assert!(!session::rename_requested(next_host.0, next_id));
    worker.finish(false).unwrap();
    eprintln!(
        "rename belonged to invocation {first_id}; invocation {next_id} opened and rejected its stale completion"
    );
}
