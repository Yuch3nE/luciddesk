//! At most one button-down prediction on the pane UI thread. The actual
//! context-menu message still decides the selection and whether to show a menu.
use super::{MENUS, ShellIdentity, menu_options, session, use_compact};
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        KillTimer, SetTimer, WM_CANCELMODE, WM_CAPTURECHANGED, WM_DESTROY, WM_KEYDOWN,
        WM_KILLFOCUS, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SHOWWINDOW, WM_SYSKEYDOWN,
        WM_TIMER,
    },
};

pub(in crate::pane) use session::Prepared;
const EXPIRE: usize = 0x4c50_4d50;

thread_local! {
    static PRESS: Cell<Option<Prepared>> = const { Cell::new(None) };
}

fn take() -> Option<Prepared> {
    let prepared = PRESS.take()?;
    unsafe { KillTimer(prepared.owner.hwnd(), EXPIRE) };
    Some(prepared)
}

pub(in crate::pane) fn begin(owner: HWND, items: &[ShellIdentity], allow_rename: bool) {
    drop(take());
    if !use_compact() || MENUS.with_borrow(|menus| menus.running) {
        return;
    }
    // A release outside the pane may never reach it. Don't capture the mouse
    // or leave the host waiting indefinitely in that case.
    let Some(prepared) = session::prepare(owner, items, menu_options(allow_rename)) else {
        return;
    };
    if unsafe { SetTimer(owner, EXPIRE, session::PRESS_LIMIT.as_millis() as u32, None) } != 0 {
        PRESS.set(Some(prepared));
    }
}

pub(in crate::pane) fn claim(owner: HWND, position: isize) -> Option<Prepared> {
    take().filter(|p| position != -1 && p.owner.hwnd() == owner)
}

pub(in crate::pane) fn observe(hwnd: HWND, message: u32, wparam: usize) {
    if message == WM_RBUTTONDOWN {
        drop(take());
        return;
    }
    let timeout = message == WM_TIMER && wparam == EXPIRE;
    let cancelled = matches!(
        message,
        WM_CANCELMODE
            | WM_CAPTURECHANGED
            | WM_KILLFOCUS
            | WM_DESTROY
            | WM_LBUTTONDOWN
            | WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_MOUSEWHEEL
    ) || (message == WM_SHOWWINDOW && wparam == 0);
    if (cancelled || timeout)
        && let Some(prepared) = PRESS.take()
    {
        // A timer already queued for a previous press can arrive after KillTimer.
        if prepared.owner.hwnd() == hwnd && (cancelled || prepared.expired()) {
            unsafe { KillTimer(hwnd, EXPIRE) };
        } else {
            PRESS.set(Some(prepared));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_matching_mouse_request_can_claim_a_press_once() {
        let _sta = crate::pane::test_support::apartment();
        let owner = windows_window::Window::new("Press owner").create().unwrap();
        let other = windows_window::Window::new("Other pane").create().unwrap();
        let hwnd = owner.hwnd().cast();
        let other = other.hwnd().cast();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("selection.txt");
        std::fs::write(&path, "test").unwrap();
        let items = [ShellIdentity::FileSystem {
            path,
            volume_id: None,
            file_id: None,
        }];
        let start = || {
            PRESS.set(Some(
                session::prepare(hwnd, &items, menu_options(true)).unwrap(),
            ))
        };
        start();
        observe(other, WM_CANCELMODE, 0);
        observe(hwnd, WM_TIMER, EXPIRE); // stale timer from an earlier press
        assert!(claim(hwnd, 0).is_some());
        assert!(claim(hwnd, 0).is_none());
        start();
        assert!(claim(hwnd, -1).is_none());
        assert!(claim(hwnd, 0).is_none());
        start();
        assert!(claim(other, 0).is_none());
        for message in [
            WM_CANCELMODE,
            WM_CAPTURECHANGED,
            WM_KILLFOCUS,
            WM_DESTROY,
            WM_RBUTTONDOWN,
        ] {
            start();
            observe(hwnd, message, 0);
            assert!(claim(hwnd, 0).is_none());
        }
    }
}
