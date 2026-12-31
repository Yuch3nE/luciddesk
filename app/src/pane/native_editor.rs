//! Shared Win32 EDIT primitives. The host owns input, focus and IME policy.
pub(super) use luciddesk_window::interop::native_edit::{colors, EditFont};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{HBRUSH, HDC},
    UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindowTextLengthW, GetWindowTextW, LWA_ALPHA, LWA_COLORKEY,
        SendMessageW, SetLayeredWindowAttributes, WM_LBUTTONDOWN,
    },
};

pub(super) fn text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let len = unsafe { GetWindowTextLengthW(hwnd) }.max(0);
    read_text(hwnd, &mut vec![0; len as usize + 1])
}

pub(super) fn read_text(hwnd: HWND, buffer: &mut [u16]) -> String {
    let capacity = i32::try_from(buffer.len()).unwrap_or(i32::MAX);
    let count = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), capacity) };
    String::from_utf16_lossy(&buffer[..count.max(0) as usize])
}

/// Transparent pixels hit the owner. Let EDIT place its caret and capture drags.
pub(super) fn forward_press(owner: HWND, edit: HWND, mut point: POINT, keys: usize) {
    use windows_sys::Win32::{Graphics::Gdi::MapWindowPoints, UI::Input::KeyboardAndMouse::SetFocus};
    unsafe {
        MapWindowPoints(owner, edit, &raw mut point, 1);
        SetFocus(edit);
        let pos = u32::from(point.x as u16) | (u32::from(point.y as u16) << 16);
        SendMessageW(edit, WM_LBUTTONDOWN, keys, pos.cast_signed() as isize);
    }
}

pub(super) fn color_key(light_text: bool) -> u32 {
    if light_text { 0x0020_2020 } else { 0x00f5_f5f5 }
}

pub(super) fn set_key(hwnd: HWND, light_text: bool, alpha: Option<u8>) -> bool {
    let flags = if alpha.is_some() {
        LWA_COLORKEY | LWA_ALPHA
    } else {
        LWA_COLORKEY
    };
    unsafe {
        SetLayeredWindowAttributes(hwnd, color_key(light_text), alpha.unwrap_or(255), flags) != 0
    }
}

/// Read the key from the native window: color requests can reenter a borrowed owner.
pub(super) fn keyed_colors(
    hwnd: HWND,
    dc: HDC,
    fallback_dark: bool,
    ink: impl FnOnce(bool) -> u32,
) -> HBRUSH {
    let mut key = color_key(fallback_dark);
    unsafe {
        GetLayeredWindowAttributes(
            hwnd,
            &raw mut key,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
    colors(dc, ink(key == color_key(true)), key)
}
