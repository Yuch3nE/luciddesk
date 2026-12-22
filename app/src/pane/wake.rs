//! Coalesced worker notifications. The mutex also fences HWND destruction.
use std::sync::{Arc, Mutex};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub(super) const READY: u32 = WM_APP + 0x4c2;

/// windows-window detaches its callback during dispatch. COM may pump a READY
/// message in that interval; replay it only after the outer callback is restored.
pub(super) fn protect_dispatch(hwnd: isize) -> Result<(), String> {
    protect_message_dispatch(hwnd, READY)
}

/// Only for payload-free queue notifications, never pointer-bearing messages or
/// user commands: multiple notifications may safely collapse into one drain.
pub(super) fn protect_message_dispatch(hwnd: isize, message: u32) -> Result<(), String> {
    use std::{cell::{Cell, RefCell}, collections::BTreeSet, rc::Rc};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCDESTROY;

    // Subclasses are installed and destroyed on the window's own thread.
    // Reinstalling the same (HWND, message) would replace and leak the Rc.
    thread_local! {
        static INSTALLED: RefCell<BTreeSet<(isize, u32)>> = const { RefCell::new(BTreeSet::new()) };
    }

    #[derive(Default)]
    struct Dispatch {
        active: Cell<bool>,
        deferred: Cell<bool>,
        destroyed: Cell<bool>,
    }
    unsafe extern "system" fn dispatch(
        hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, wp: usize, lp: isize,
        id: usize, data: usize,
    ) -> isize {
        // A nested WM_NCDESTROY can release the subclass's ownership while the
        // outer call is still running. Keep a reference for each invocation.
        let pointer = data as *const Dispatch;
        let state = unsafe { Rc::increment_strong_count(pointer); Rc::from_raw(pointer) };
        if msg == WM_NCDESTROY {
            state.destroyed.set(true);
            let _ = INSTALLED.try_with(|keys| keys.borrow_mut().remove(&(hwnd as isize, id as u32)));
            unsafe { RemoveWindowSubclass(hwnd, Some(dispatch), id); drop(Rc::from_raw(pointer)); }
        }
        if state.active.get() {
            if msg == id as u32 && wp == 0 && lp == 0 {
                state.deferred.set(true);
                return 0;
            }
            return unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
        }
        state.active.set(true);
        let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
        state.active.set(false);
        if state.deferred.replace(false) && !state.destroyed.get() {
            // Repost directly: Wake still marks the swallowed message queued.
            unsafe {
                PostMessageW(hwnd, id as u32, 0, 0);
            }
        }
        result
    }
    if !INSTALLED.with(|keys| keys.borrow_mut().insert((hwnd, message))) {
        return Ok(());
    }
    let pointer = Rc::into_raw(Rc::new(Dispatch::default()));
    if unsafe {
        SetWindowSubclass(
            hwnd as _,
            Some(dispatch),
            message as usize,
            pointer as usize,
        )
    } == 0
    {
        let error = std::io::Error::last_os_error();
        INSTALLED.with(|keys| keys.borrow_mut().remove(&(hwnd, message)));
        unsafe { drop(Rc::from_raw(pointer)); }
        return Err(error.to_string());
    }
    Ok(())
}

#[derive(Clone, Default)]
pub(super) struct Wake(Arc<Mutex<(isize, bool, bool)>>);

pub(super) struct NotifyOnDrop(Wake);
impl Drop for NotifyOnDrop {
    fn drop(&mut self) { self.0.notify(); }
}

impl Wake {
    pub fn on_drop(&self) -> NotifyOnDrop { NotifyOnDrop(self.clone()) }
    pub fn same_queue(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn bind(&self, hwnd: isize) {
        *self.0.lock().unwrap() = (hwnd, false, false);
        self.notify();
    }

    pub fn unbind(&self) {
        *self.0.lock().unwrap() = (0, false, false);
    }

    pub fn received(&self) -> bool {
        let mut state = self.0.lock().unwrap();
        state.1 = false;
        std::mem::take(&mut state.2)
    }

    fn layout_changed(&self) {
        self.0.lock().unwrap().2 = true;
        self.notify();
    }

    /// Observe lifecycle and per-window DPI without borrowing PaneApp during
    /// synchronous destruction or layout callbacks.
    pub fn watch_window(&self, hwnd: isize) -> Result<(), String> {
        use windows_sys::Win32::UI::Shell::SetWindowSubclass;
        let data = Box::into_raw(Box::new(self.clone()));
        if unsafe { SetWindowSubclass(hwnd as _, Some(window_event), READY as usize, data as usize) } == 0 {
            unsafe { drop(Box::from_raw(data)); }
            return Err(crate::i18n::text("ui-could-not-register-panel-notifications").into());
        }
        Ok(())
    }

    /// Called only on the UI thread, outside any PaneApp borrow.
    pub fn refresh_hotkeys(&self) -> bool {
        let hwnd = self.0.lock().unwrap().0;
        hwnd != 0 && unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd as _, super::runtime::REFRESH_HOTKEYS, 0, 0)
        } == 1
    }

    pub fn notify(&self) {
        let mut state = self.0.lock().unwrap();
        if state.0 != 0 && !state.1 {
            state.1 = unsafe { PostMessageW(state.0 as _, READY, 0, 0) } != 0;
        }
    }
}

unsafe extern "system" fn window_event(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    data: usize,
) -> isize {
    use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
    let wake = unsafe { &*(data as *const Wake) };
    if msg == WM_DPICHANGED {
        wake.layout_changed();
    } else if msg == WM_NCDESTROY {
        wake.notify();
        unsafe {
            RemoveWindowSubclass(hwnd, Some(window_event), id);
            drop(Box::from_raw(data as *mut Wake));
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn custom_queue_notifications_coalesce_and_duplicate_install_is_safe() {
        let trigger = WM_APP + 20;
        let ready = WM_APP + 21;
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let observed = count.clone();
        let window = windows_window::Window::new("Custom queue wake regression")
            .style(WS_POPUP)
            .on_message(move |hwnd, msg, _, _| {
                if msg == WM_DESTROY {
                    return Some(0);
                }
                if msg == ready {
                    observed.set(observed.get() + 1);
                    return Some(0);
                }
                if msg == trigger {
                    for _ in 0..5 {
                        unsafe {
                            SendMessageW(hwnd, ready, 0, 0);
                        }
                    }
                    assert_eq!(observed.get(), 0, "never reenter a queue drain");
                    return Some(0);
                }
                None
            })
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        protect_message_dispatch(hwnd as isize, ready).unwrap();
        protect_message_dispatch(hwnd as isize, ready).unwrap();
        unsafe {
            SendMessageW(hwnd, trigger, 0, 0);
            let mut message = MSG::default();
            assert_ne!(
                PeekMessageW(&raw mut message, hwnd, ready, ready, PM_REMOVE),
                0
            );
            DispatchMessageW(&message);
            assert_eq!(
                PeekMessageW(&raw mut message, hwnd, ready, ready, PM_REMOVE),
                0
            );
        }
        assert_eq!(count.get(), 1);
    }

    #[test]
    fn nested_window_destruction_does_not_replay_a_deferred_wake() {
        let window = windows_window::Window::new("Destroyed wake regression")
            .style(WS_POPUP)
            .on_message(move |hwnd, msg, _, _| {
                if msg == WM_DESTROY {
                    return Some(0);
                }
                if msg == WM_APP + 20 {
                    unsafe {
                        SendMessageW(hwnd, READY, 0, 0);
                        DestroyWindow(hwnd);
                    }
                    return Some(0);
                }
                None
            })
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        protect_dispatch(hwnd as isize).unwrap();
        unsafe {
            SendMessageW(hwnd, WM_APP + 20, 0, 0);
            assert_eq!(IsWindow(hwnd), 0);
            let mut message = MSG::default();
            while PeekMessageW(
                &raw mut message,
                std::ptr::null_mut(),
                READY,
                READY,
                PM_REMOVE,
            ) != 0
            {
                // windows-window's detached callback falls through on the nested
                // destroy. WM_QUIT bypasses PeekMessage's range filter; consume
                // this test-owned quit without mistaking it for a replay.
                assert_eq!(message.message, WM_QUIT);
            }
        }
    }

    #[test]
    fn nested_dispatch_preserves_worker_wake_and_future_notifications() {
        let wake = Wake::default();
        let handler_wake = wake.clone();
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let observed = count.clone();
        let window = windows_window::Window::new("Nested wake regression")
            .style(WS_POPUP)
            .on_message(move |hwnd, msg, _, _| {
                if msg == WM_DESTROY { return Some(0); }
                if msg != READY { return None; }
                handler_wake.received();
                observed.set(observed.get() + 1);
                if observed.get() == 1 {
                    handler_wake.notify();
                    // Model a COM call pumping the next worker completion while
                    // windows-window has temporarily detached this callback.
                    unsafe {
                        let mut message = MSG::default();
                        assert_ne!(PeekMessageW(&raw mut message, hwnd, READY, READY, PM_REMOVE), 0);
                        DispatchMessageW(&message);
                    }
                }
                Some(0)
            }).create().unwrap();
        let hwnd = window.hwnd().cast();
        protect_dispatch(hwnd as isize).unwrap();
        wake.bind(hwnd as isize);
        let pump = || unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&raw mut message, hwnd, READY, READY, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        };
        pump();
        assert_eq!(count.get(), 2, "nested worker completion must be delivered after the callback returns");
        wake.notify();
        pump();
        assert_eq!(count.get(), 3, "coalescing must not remain stuck after nested dispatch");
        wake.unbind();
    }

    #[test]
    fn worker_exit_wakes_after_disconnect_even_during_unwinding() {
        let wake = Wake::default();
        let window = windows_window::Window::new("Worker exit test").style(WS_POPUP).create().unwrap();
        let hwnd = window.hwnd().cast();
        let take = || unsafe {
            let mut message = MSG::default();
            PeekMessageW(&raw mut message, hwnd, READY, READY, PM_REMOVE) != 0
        };
        wake.bind(window.hwnd() as isize);
        assert!(take());
        wake.received();
        for panic in [false, true] {
            let ready = wake.clone();
            let (sender, receiver) = std::sync::mpsc::channel::<()>();
            let result = std::thread::spawn(move || {
                let _exit = ready.on_drop();
                let _sender = sender;
                assert!(!panic, "injected worker panic");
            }).join();
            assert_eq!(result.is_err(), panic);
            assert!(take());
            assert_eq!(receiver.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
            wake.received();
        }
        wake.unbind();
    }

    #[test]
    fn pane_dpi_and_destruction_notify_without_borrowing_application_state() {
        let wake = Wake::default();
        let supervisor = windows_window::Window::new("Lifecycle supervisor")
            .style(WS_POPUP)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create().unwrap();
        let pane = windows_window::Window::new("Lifecycle pane")
            .style(WS_POPUP)
            .on_message(|_, msg, _, _| matches!(msg, WM_DESTROY | WM_DPICHANGED).then_some(0))
            .create().unwrap();
        wake.bind(supervisor.hwnd() as isize);
        wake.watch_window(pane.hwnd() as isize).unwrap();
        let take = || unsafe {
            let mut message = MSG::default();
            PeekMessageW(&raw mut message, supervisor.hwnd().cast(), READY, READY, PM_REMOVE) != 0
        };
        assert!(take());
        assert!(!wake.received());
        unsafe { SendMessageW(pane.hwnd().cast(), WM_DPICHANGED, 0, 0); }
        assert!(take());
        assert!(wake.received());
        drop(pane);
        assert!(take());
        assert!(!wake.received());
        wake.unbind();
    }

    #[test]
    fn worker_bursts_coalesce_and_notifications_stop_after_unbind() {
        let wake = Wake::default();
        let window = windows_window::Window::new("Wake test")
            .size(1, 1)
            .style(WS_POPUP)
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
        let take = || unsafe {
            let mut msg = MSG::default();
            PeekMessageW(&raw mut msg, hwnd, READY, READY, PM_REMOVE) != 0
        };
        wake.bind(window.hwnd() as isize);
        let worker = wake.clone();
        std::thread::spawn(move || {
            for _ in 0..1000 {
                worker.notify();
            }
        })
        .join()
        .unwrap();
        assert!(take());
        assert!(!take());
        wake.received();
        wake.notify();
        assert!(take());
        wake.unbind();
        wake.notify();
        assert!(!take());
    }
}
