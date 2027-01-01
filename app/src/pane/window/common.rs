//! Geometry shared with other windows plus the desktop pane show policy.
pub(in crate::pane) use luciddesk_window::geometry::{
    client, dpi, invalidate, layout_bounds, point, position, scale,
};
use windows_sys::Win32::Foundation::HWND;

/// The first frame must be ready and desktop visibility must allow the show.
pub(in crate::pane) unsafe fn defer_pane_show(
    hwnd: HWND,
    msg: u32,
    lp: isize,
    ready: bool,
) -> bool {
    unsafe {
        if luciddesk_window::visibility::defer_show(msg, lp, ready) {
            return true;
        }
        crate::pane::desktop_toggle::gate(hwnd, msg, lp);
    }
    false
}
