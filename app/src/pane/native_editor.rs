//! Shared Win32 EDIT primitives. The host owns input, focus and IME policy.
use windows::{Win32::Graphics::Gdi::HFONT as Font, core::Owned};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        ANTIALIASED_QUALITY, CreateFontW, DC_BRUSH, DEFAULT_CHARSET, FW_NORMAL,
        GetStockObject, HBRUSH, HDC, HFONT, SetBkColor, SetDCBrushColor, SetTextColor,
    },
    UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindowTextLengthW, GetWindowTextW, LWA_ALPHA, LWA_COLORKEY,
        SendMessageW, SetLayeredWindowAttributes, WM_SETFONT,
    },
};

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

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

pub(super) struct EditFont {
    font: Owned<Font>,
}

impl EditFont {
    pub fn new(family: &str, height_px: i32) -> Option<Self> {
        let face = wide(family);
        let font = unsafe {
            CreateFontW(
                -height_px,
                0,
                0,
                0,
                FW_NORMAL.cast_signed(),
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                0,
                0,
                u32::from(ANTIALIASED_QUALITY),
                0,
                face.as_ptr(),
            )
        };
        (!font.is_null()).then(|| Self {
            font: unsafe { Owned::new(Font(font)) },
        })
    }

    pub fn apply(&self, hwnd: HWND, redraw: bool) {
        unsafe {
            SendMessageW(
                hwnd,
                WM_SETFONT,
                self.handle() as usize,
                isize::from(redraw),
            );
        }
    }

    pub fn handle(&self) -> HFONT {
        self.font.0
    }
}

// Avoid white, which is also the system selection text color.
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

pub(super) fn colors(dc: HDC, ink: u32, background: u32) -> HBRUSH {
    unsafe {
        SetTextColor(dc, ink);
        SetBkColor(dc, background);
        SetDCBrushColor(dc, background);
        GetStockObject(DC_BRUSH) as HBRUSH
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
