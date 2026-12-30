//! Deferred callbacks; always release queue borrows before executing or dropping captures.
use super::*;

thread_local! {
    static DEFERRED: RefCell<std::collections::HashMap<usize, Box<dyn FnOnce()>>> = RefCell::new(std::collections::HashMap::new());
    static POSTED: RefCell<std::collections::HashMap<(isize, usize), Box<dyn FnOnce()>>> = RefCell::new(std::collections::HashMap::new());
    static NEXT_ACTION: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// Dispatch in the subclass, outside the windows-window callback, so Shell can
// pump messages without detaching the pane's normal event handler.
#[track_caller]
pub(in crate::pane) fn post_action(hwnd: HWND, action: impl FnOnce() + 'static) -> bool {
    let Some(token) = NEXT_ACTION.with(|next| {
        let token = next.get().checked_add(1)?;
        next.set(token);
        Some(token)
    }) else {
        return false;
    };
    let key = (hwnd as isize, token);
    POSTED.with(|queue| queue.borrow_mut().insert(key, Box::new(action)));
    if unsafe { PostMessageW(hwnd, RUN_POSTED_ACTION, token, 0) } == 0 {
        let error = std::io::Error::last_os_error();
        let action = POSTED.with(|queue| queue.borrow_mut().remove(&key));
        drop(action);
        crate::error_report::log("ui.post_action", &format!("PostMessageW failed: {error}"));
        return false;
    }
    true
}

// A thread timer runs after the current window callback has returned. Modal
// menus then pump pane messages with its windows-window handler installed.
#[track_caller]
pub(in crate::pane) fn defer_action(action: impl FnOnce() + 'static) -> bool {
    if let Err(error) = try_defer_action(action) {
        crate::error_report::log("ui.defer_action", &format!("SetTimer failed: {error}"));
        return false;
    }
    true
}

pub(in crate::pane) fn try_defer_action(action: impl FnOnce() + 'static) -> std::io::Result<()> {
    unsafe extern "system" fn dispatch(_: HWND, _: u32, timer: usize, _: u32) {
        unsafe {
            KillTimer(std::ptr::null_mut(), timer);
        }
        let action = DEFERRED.with(|queue| queue.borrow_mut().remove(&timer));
        if let Some(action) = action {
            action();
        }
    }
    let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, USER_TIMER_MINIMUM, Some(dispatch)) };
    if timer == 0 {
        let error = std::io::Error::last_os_error();
        return Err(if error.raw_os_error() == Some(0) {
            std::io::Error::other("SetTimer returned 0")
        } else {
            error
        });
    }
    DEFERRED.with(|queue| {
        queue.borrow_mut().insert(timer, Box::new(action));
    });
    Ok(())
}

pub(super) fn run(hwnd: HWND, wparam: usize) {
    let action = POSTED.with(|queue| queue.borrow_mut().remove(&(hwnd as isize, wparam)));
    if let Some(action) = action {
        action();
    }
}

pub(super) fn cancel(hwnd: HWND) {
    // Release cancelled closures outside the queue borrow; their captured
    // values may themselves destroy windows and reenter this procedure.
    let cancelled = POSTED.with(|queue| {
        let mut queue = queue.borrow_mut();
        let keys: Vec<_> = queue
            .keys()
            .copied()
            .filter(|key| key.0 == hwnd as isize)
            .collect();
        keys.into_iter()
            .filter_map(|key| queue.remove(&key))
            .collect::<Vec<_>>()
    });
    drop(cancelled);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_pane_right_click_queues_a_second_icon_menu_while_the_first_is_pending() {
        use crate::pane::{Item, tests::test_model};
        use luciddesk_core::ShellIdentity;

        let _apartment = crate::pane::test_support::apartment();
        let mut model = test_model("Menu handoff fixture");
        model.items = ["first", "second"].map(|name| Item {
            identity: ShellIdentity::Namespace { parsing_name: format!("test:{name}") },
            label: name.into(),
            details: Default::default(),
            image: None,
        }).into();
        let pane = create(
            RectDip::new(40.0, 40.0, 320.0, 200.0),
            Rc::new(RefCell::new(model)),
            |_| false,
        ).unwrap();
        let hwnd = pane.hwnd().cast();
        let original = DEFERRED.with(|queue| queue.borrow().keys().copied().collect::<Vec<_>>());
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
        for x in [56.0, 144.0] {
            let point = ((x * dpi) as usize | (((64.0 * dpi) as usize) << 16)).cast_signed();
            let mut message = MSG::default();
            unsafe {
                SendMessageW(hwnd, WM_RBUTTONUP, 0, point);
                assert_ne!(PeekMessageW(&raw mut message, hwnd, WM_CONTEXTMENU, WM_CONTEXTMENU, PM_REMOVE), 0);
                DispatchMessageW(&raw const message);
            }
        }
        // A repeated keyboard/menu-button request is still suppressed.
        unsafe { SendMessageW(hwnd, WM_CONTEXTMENU, hwnd as usize, -1); }
        let mut requests = DEFERRED.with(|queue| {
            let mut queue = queue.borrow_mut();
            let timers: Vec<_> = queue.keys().copied().filter(|id| !original.contains(id)).collect();
            timers.into_iter().filter_map(|id| queue.remove(&id).map(|action| (id, action))).collect::<Vec<_>>()
        });
        for (timer, _) in &requests {
            unsafe { KillTimer(std::ptr::null_mut(), *timer); }
        }
        assert_eq!(requests.len(), 2, "the active pane must forward a fresh right-click to the menu queue");
        let mut message = MSG::default();
        let mut take_pointer_sync = || {
            unsafe { PeekMessageW(&raw mut message, hwnd, SYNC_POINTER, SYNC_POINTER, PM_REMOVE) != 0 }
        };
        while take_pointer_sync() {}
        drop(requests.pop());
        assert!(!take_pointer_sync(), "the second request still owns the pane's menu activity");
        drop(requests);
        assert!(take_pointer_sync(), "the pane resyncs its pointer when the last request ends");
    }

    #[test]
    fn running_action_releases_queue_and_runs_only_once() {
        let called = Rc::new(std::cell::Cell::new(0));
        let observed = called.clone();
        POSTED.with(|queue| {
            queue.borrow_mut().insert(
                (0, 7),
                Box::new(move || {
                    POSTED.with(|queue| assert!(queue.try_borrow_mut().is_ok()));
                    observed.set(observed.get() + 1);
                }),
            )
        });
        run(std::ptr::null_mut(), 7);
        run(std::ptr::null_mut(), 7);
        assert_eq!(called.get(), 1);
    }

    #[test]
    fn cancelling_releases_queue_before_dropping_captures() {
        struct ReentrantDrop(Rc<std::cell::Cell<bool>>);
        impl Drop for ReentrantDrop {
            fn drop(&mut self) {
                POSTED.with(|queue| assert!(queue.try_borrow_mut().is_ok()));
                self.0.set(true);
            }
        }
        let dropped = Rc::new(std::cell::Cell::new(false));
        let capture = ReentrantDrop(dropped.clone());
        POSTED.with(|queue| {
            queue
                .borrow_mut()
                .insert((0, 8), Box::new(move || drop(capture)))
        });
        cancel(std::ptr::null_mut());
        assert!(dropped.get());
        POSTED.with(|queue| assert!(!queue.borrow().contains_key(&(0, 8))));
    }
}
