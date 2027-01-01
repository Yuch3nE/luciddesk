//! Window geometry in physical pixels.
#![expect(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "HWND is an opaque Win32 handle passed by value, never a Rust pointer to dereference"
)]
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::InvalidateRect,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GetClientRect, GetWindowRect, IsIconic, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE,
            SWP_NOZORDER, SetWindowPos,
        },
    },
};

/// Decode the signed 16-bit coordinates packed in a mouse message.
#[must_use]
pub fn point(value: isize) -> POINT {
    let [x0, x1, y0, y1, ..] = value.to_le_bytes();
    POINT {
        x: i16::from_le_bytes([x0, x1]).into(),
        y: i16::from_le_bytes([y0, y1]).into(),
    }
}

#[must_use]
pub fn dpi(hwnd: HWND) -> u32 {
    unsafe { GetDpiForWindow(hwnd) }.max(96)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Windows display DPI fits exactly in f32"
)]
#[must_use]
pub fn scale(hwnd: HWND) -> f32 {
    dpi(hwnd) as f32 / 96.0
}

#[must_use]
pub fn client(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(hwnd, &raw mut r);
    }
    r
}

/// Skip minimized windows because they report the icon's bounds.
#[must_use]
pub fn layout_bounds(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    if unsafe { IsIconic(hwnd) != 0 || GetWindowRect(hwnd, &raw mut rect) == 0 } {
        return None;
    }
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

pub fn invalidate(hwnd: HWND) {
    // InvalidateRect(NULL, ...) would invalidate every window on the desktop.
    if hwnd.is_null() {
        return;
    }
    unsafe {
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

pub fn position(hwnd: HWND, bounds: &RECT, flags: SET_WINDOW_POS_FLAGS) {
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.left,
            bounds.top,
            bounds.right.saturating_sub(bounds.left),
            bounds.bottom.saturating_sub(bounds.top),
            SWP_NOZORDER | SWP_NOACTIVATE | flags,
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mouse_coordinates_sign_extend_both_axes() {
        let point = super::point(i32::from_le_bytes([0xfe, 0xff, 0x00, 0x80]) as isize);
        assert_eq!((point.x, point.y), (-2, -32_768));
    }
}
