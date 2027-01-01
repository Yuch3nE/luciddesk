//! Native EDIT uses its selected HFONT for caret, wrapping and IME geometry.
//! Keep its measurements separate from DirectWrite layout for drawn labels.
#![expect(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "HWND, HDC and HFONT are opaque system handles passed by value to Win32"
)]
use windows::{Win32::Graphics::Gdi::HFONT as Font, core::Owned};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        ANTIALIASED_QUALITY, CLEARTYPE_QUALITY, ClientToScreen, CreateFontIndirectW, DC_BRUSH,
        DEFAULT_CHARSET, DT_CALCRECT, DT_EDITCONTROL, DT_NOPREFIX, DT_WORDBREAK, DrawTextW,
        FONT_QUALITY, FW_NORMAL, GetDC, GetStockObject, GetTextMetricsW, HBRUSH, HDC, HFONT,
        HGDIOBJ, LOGFONTW, MapWindowPoints, ReleaseDC, SelectObject, SetBkColor, SetDCBrushColor,
        SetTextColor, TEXTMETRICW,
    },
    UI::WindowsAndMessaging::{
        CreateWindowExW, ES_AUTOHSCROLL, GetLayeredWindowAttributes, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, HWND_TOP, LWA_ALPHA, LWA_COLORKEY,
        SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SendMessageW, SetLayeredWindowAttributes,
        SetWindowPos, WM_LBUTTONDOWN, WM_SETFONT, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP,
    },
};

pub struct EditFont(Owned<Font>);

impl EditFont {
    #[must_use]
    pub fn new(family: &str, height_px: i32) -> Option<Self> {
        Self::with_quality(&windows_sys::wide(family), height_px, ANTIALIASED_QUALITY)
    }

    #[must_use]
    pub(crate) fn clear_type(family: &[u16], height_px: i32) -> Option<Self> {
        Self::with_quality(family, height_px, CLEARTYPE_QUALITY)
    }

    fn with_quality(family: &[u16], height_px: i32, quality: FONT_QUALITY) -> Option<Self> {
        let mut font = LOGFONTW {
            lfHeight: -height_px,
            lfWeight: FW_NORMAL.cast_signed(),
            lfCharSet: DEFAULT_CHARSET,
            lfQuality: quality,
            ..Default::default()
        };
        font.lfFaceName
            .get_mut(..family.len())?
            .copy_from_slice(family);
        Self::from_logfont(&font)
    }

    #[must_use]
    pub fn from_logfont(font: &LOGFONTW) -> Option<Self> {
        let handle = unsafe { CreateFontIndirectW(font) };
        (!handle.is_null()).then(|| Self(unsafe { Owned::new(Font(handle)) }))
    }

    /// Keep this font alive until every attached control is destroyed or switched.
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

    #[must_use]
    pub fn handle(&self) -> HFONT {
        self.0.0
    }
}

struct SelectedFont {
    dc: HDC,
    previous: HGDIOBJ,
}

impl SelectedFont {
    fn new(dc: HDC, font: HFONT) -> Option<Self> {
        if dc.is_null() || font.is_null() {
            return None;
        }
        let previous = unsafe { SelectObject(dc, font) };
        (!previous.is_null()).then(|| Self { dc, previous })
    }
}

impl Drop for SelectedFont {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
        }
    }
}

fn metrics(dc: HDC) -> Option<i32> {
    let mut metrics = TEXTMETRICW::default();
    unsafe { (GetTextMetricsW(dc, &raw mut metrics) != 0).then_some(metrics.tmHeight.max(1)) }
}

pub fn line_height_on(dc: HDC, font: HFONT) -> Option<i32> {
    let _selected = SelectedFont::new(dc, font)?;
    metrics(dc)
}

pub fn line_height(hwnd: HWND, font: HFONT) -> Option<i32> {
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return None;
        }
        let height = line_height_on(dc, font);
        ReleaseDC(hwnd, dc);
        height
    }
}

/// Uses the EDIT line breaking rules so the live multiline control doesn't clip
/// the final line when resized. Returns the text extent and native line height.
pub fn wrapped_extent(
    hwnd: HWND,
    font: HFONT,
    text: &[u16],
    width: i32,
) -> Option<(i32, i32, i32)> {
    let length = i32::try_from(text.len()).ok()?;
    let mut bounds = RECT {
        right: width,
        bottom: 4096,
        ..Default::default()
    };
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return None;
        }
        let result = SelectedFont::new(dc, font).and_then(|_selected| {
            let height = metrics(dc)?;
            DrawTextW(
                dc,
                text.as_ptr(),
                length,
                &raw mut bounds,
                DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX,
            );
            Some((
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                height,
            ))
        });
        ReleaseDC(hwnd, dc);
        result
    }
}

pub fn set_colors(dc: HDC, ink: u32, background: u32) {
    unsafe {
        SetTextColor(dc, ink);
        SetBkColor(dc, background);
    }
}

pub fn colors(dc: HDC, ink: u32, background: u32) -> HBRUSH {
    set_colors(dc, ink, background);
    unsafe {
        SetDCBrushColor(dc, background);
        GetStockObject(DC_BRUSH) as HBRUSH
    }
}

/// Create an initially hidden single-line EDIT over a composition surface.
/// The host owns the returned window, its subclasses, text limit and IME policy.
#[must_use]
pub fn create_search_popup(owner: HWND) -> HWND {
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            windows_sys::w!("EDIT"),
            windows_sys::w!(""),
            WS_POPUP | ES_AUTOHSCROLL as u32,
            0,
            0,
            1,
            1,
            owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    }
}

/// Native EDIT popups have their own surface above the composition canvas.
/// Return whether the text area needs reformatting after a resize.
pub fn position_popup(
    owner: HWND,
    edit: HWND,
    mut origin: POINT,
    width: i32,
    height: i32,
    flags: SET_WINDOW_POS_FLAGS,
) -> bool {
    unsafe {
        if ClientToScreen(owner, &raw mut origin) == 0 {
            return false;
        }
        let mut before = RECT::default();
        GetWindowRect(edit, &raw mut before);
        let resized = before.right - before.left != width || before.bottom - before.top != height;
        if !resized && before.left == origin.x && before.top == origin.y {
            return false;
        }
        SetWindowPos(
            edit,
            HWND_TOP,
            origin.x,
            origin.y,
            width,
            height,
            SWP_NOACTIVATE | flags,
        ) != 0
            && resized
    }
}

pub fn text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let len = usize::try_from(unsafe { GetWindowTextLengthW(hwnd) }).unwrap_or_default();
    read_text(hwnd, &mut vec![0; len + 1])
}

pub fn read_text(hwnd: HWND, buffer: &mut [u16]) -> String {
    if hwnd.is_null() || buffer.is_empty() {
        return String::new();
    }
    let capacity = i32::try_from(buffer.len()).unwrap_or(i32::MAX);
    let count = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), capacity) };
    let copied = usize::try_from(count)
        .unwrap_or_default()
        .min(buffer.len() - 1);
    String::from_utf16_lossy(&buffer[..copied])
}

/// Transparent pixels hit the owner. Let EDIT place its caret and capture drags.
pub fn forward_press(owner: HWND, edit: HWND, mut point: POINT, keys: usize) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    unsafe {
        MapWindowPoints(owner, edit, &raw mut point, 1);
        SetFocus(edit);
        // Mouse messages carry signed client coordinates in the two low words.
        let [x0, x1, ..] = point.x.to_le_bytes();
        let [y0, y1, ..] = point.y.to_le_bytes();
        let pos = i32::from_le_bytes([x0, x1, y0, y1]);
        SendMessageW(edit, WM_LBUTTONDOWN, keys, pos as isize);
    }
}

#[must_use]
pub fn color_key(light_text: bool) -> u32 {
    if light_text { 0x0020_2020 } else { 0x00f5_f5f5 }
}

pub fn set_key(hwnd: HWND, light_text: bool, alpha: Option<u8>) -> bool {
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
pub fn keyed_colors(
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
