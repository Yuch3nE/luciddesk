//! Window geometry and show policy shared by pane hosts.
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::InvalidateRect,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GetClientRect, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        },
    },
};

pub(in crate::pane) fn point(value: isize) -> POINT {
    POINT {
        x: (value as u16).cast_signed().into(),
        y: ((value >> 16) as u16).cast_signed().into(),
    }
}

pub(in crate::pane) fn dpi(hwnd: HWND) -> u32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96)
}

pub(in crate::pane) fn scale(hwnd: HWND) -> f32 {
    dpi(hwnd) as f32 / 96.0
}

pub(in crate::pane) fn client(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(hwnd, &raw mut r);
    }
    r
}

pub(in crate::pane) fn invalidate(hwnd: HWND) {
    unsafe {
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

pub(in crate::pane) fn position(hwnd: HWND, bounds: &RECT, flags: SET_WINDOW_POS_FLAGS) {
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            SWP_NOZORDER | SWP_NOACTIVATE | flags,
        );
    }
}

/// The first frame must be ready and desktop visibility must allow the show.
pub(in crate::pane) unsafe fn defer_pane_show(
    hwnd: HWND,
    msg: u32,
    lp: isize,
    ready: bool,
) -> bool {
    unsafe {
        if crate::window_visibility::defer_show(msg, lp, ready) {
            return true;
        }
        crate::pane::desktop_toggle::gate(hwnd, msg, lp);
    }
    false
}
