//! Exercise the real MessageBox modal pump, without synchronous key injection.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

struct Probe {
    callback: Rc<RefCell<Box<dyn FnMut()>>>,
    pane: HWND,
    observed: Cell<bool>,
    callable: Cell<bool>,
    enabled: Cell<bool>,
    dialog: Cell<bool>,
}

thread_local! {
    static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) };
}

unsafe extern "system" fn inspect(_: HWND, _: u32, timer: usize, _: u32) {
    let dialog = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() };
    let mut class = [0u16; 32];
    let length = unsafe { GetClassNameW(dialog, class.as_mut_ptr(), class.len() as i32) };
    let is_dialog = length > 0 && String::from_utf16_lossy(&class[..length as usize]) == "#32770";
    // Creating a dialog may itself pump timers before activation. Keep the
    // repeating probe alive until the modal dialog is actually ready.
    if !is_dialog {
        return;
    }
    unsafe { KillTimer(std::ptr::null_mut(), timer); }
    PROBE.with(|slot| {
        let slot = slot.borrow();
        let probe = slot.as_ref().unwrap();
        probe.enabled.set(unsafe { IsWindowEnabled(probe.pane) } != 0);
        probe.dialog.set(is_dialog);
        if let Ok(mut callback) = probe.callback.try_borrow_mut() {
            callback();
            probe.callable.set(true);
        }
        probe.observed.set(true);
    });
    // The dialog belongs to this test thread; never locate another app's dialog.
    unsafe { PostMessageW(dialog, WM_CLOSE, 0, 0); }
}

#[test]
fn error_dialog_runs_after_event_borrow_and_keeps_pane_input_callable() {
    // The inline case demonstrates the old failure condition using Windows'
    // own modal timer dispatch. The deferred case exercises production code.
    let pane = Window::new("Event error regression").style(WS_POPUP).create().unwrap();
    for deferred in [false, true] {
        let calls = Rc::new(Cell::new(0));
        let called = calls.clone();
        let callback: Rc<RefCell<Box<dyn FnMut()>>> = Rc::new(RefCell::new(Box::new(move || {
            called.set(called.get() + 1);
        })));
        PROBE.with(|slot| *slot.borrow_mut() = Some(Probe {
            callback: callback.clone(), pane: pane.hwnd().cast(),
            observed: Cell::new(false), callable: Cell::new(false), enabled: Cell::new(false),
            dialog: Cell::new(false),
        }));
        let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, 100, Some(inspect)) };
        assert_ne!(timer, 0);
        {
            let _event = callback.borrow_mut();
            if deferred {
                defer_error(0, "test.deferred_error", "Deferred event error regression".into());
                assert!(!PROBE.with(|slot| slot.borrow().as_ref().unwrap().observed.get()));
            } else {
                crate::error_report::error_in(0, "test.inline_error", "Inline event error regression");
            }
        }
        while !PROBE.with(|slot| slot.borrow().as_ref().unwrap().observed.get()) {
            let mut message = MSG::default();
            unsafe {
                assert!(GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0) > 0);
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let probe = PROBE.with(|slot| slot.borrow_mut().take().unwrap());
        assert!(probe.dialog.get(), "probe must execute inside the real MessageBox loop");
        assert!(probe.enabled.get(), "ownerless MessageBox leaves the pane enabled");
        assert_eq!(probe.callable.get(), deferred);
        assert_eq!(calls.get(), usize::from(deferred));
    }
}

#[test]
#[ignore = "Opens native dialogs and initializes the process log; run alone"]
fn about_export_contains_native_errors_at_the_default_level_even_when_disk_logging_fails() {
    use crate::pane::{diagnostics::Snapshot, tests::test_state};
    use luciddesk_diagnostics::{Level, level};

    let _apartment = crate::pane::test_support::apartment();
    let directory = tempfile::tempdir().unwrap();
    crate::init_logging(&directory.path().join("workspace.db"));
    assert_eq!(level(), Level::Error);
    let log = directory.path().join("logs/diagnostic.log");
    let state = test_state();
    let pane = Window::new("About diagnostics error fixture").style(WS_POPUP).create().unwrap();
    for (key, writable) in [("ui-desktop-read-failed", true), ("ui-explorer-disconnected-waiting-to-reconnect", false)] {
        let cause = crate::i18n::english(key, &[]);
        let display = crate::i18n::with_locale(0, || crate::i18n::text(key));
        assert_ne!(display, cause);
        if !writable {
            std::fs::remove_file(&log).unwrap();
            std::fs::create_dir(&log).unwrap();
        }
        PROBE.with(|slot| *slot.borrow_mut() = Some(Probe {
            callback: Rc::new(RefCell::new(Box::new(|| {}))),
            pane: pane.hwnd().cast(), observed: Cell::new(false), callable: Cell::new(false),
            enabled: Cell::new(false), dialog: Cell::new(false),
        }));
        assert_ne!(unsafe { SetTimer(std::ptr::null_mut(), 0, 100, Some(inspect)) }, 0);
        crate::error_report::error_in(0, "test.native_error", display);
        let probe = PROBE.with(|slot| slot.borrow_mut().take().unwrap());
        assert!(probe.observed.get());

        let report = Snapshot::capture(&state).report();
        assert!(report.contains("Diagnostic level: ERROR"));
        assert!(!report.contains(display), "the localized UI label leaked into the diagnostic");
        let line = report.lines().find(|line| line.contains(&cause) && line.contains("level=ERROR"))
            .expect("the About export must include the modal error");
        let event_start = line.find("event_id=").expect("error record has a diagnostic ID");
        let event_id = line[event_start..].split_whitespace().next().unwrap();
        if writable {
            let file = std::fs::read_to_string(&log).unwrap();
            assert!(file.contains(event_id));
            assert!(file.contains(&cause));
            assert!(!file.contains(display));
        } else {
            assert!(report.contains("io_failures=1"));
        }
    }
}
