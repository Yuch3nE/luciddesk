//! Native EDIT uses its selected HFONT for caret, wrapping and IME geometry.
//! Keep its measurements separate from DirectWrite layout for drawn labels.
use windows::{Win32::Graphics::Gdi::HFONT as Font, core::Owned};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{SendMessageW, WM_SETFONT},
};

pub struct EditFont(Owned<Font>);

impl EditFont {
    pub fn new(family: &str, height_px: i32) -> Option<Self> {
        Self::with_quality(&windows_sys::wide(family), height_px, ANTIALIASED_QUALITY)
    }

    pub(crate) fn clear_type(family: &[u16], height_px: i32) -> Option<Self> {
        Self::with_quality(family, height_px, CLEARTYPE_QUALITY)
    }

    fn with_quality(family: &[u16], height_px: i32, quality: FONT_QUALITY) -> Option<Self> {
        let mut font = LOGFONTW {
            lfHeight: -height_px,
            lfWeight: FW_NORMAL.cast_signed(),
            lfCharSet: DEFAULT_CHARSET,
            lfQuality: quality as u8,
            ..Default::default()
        };
        font.lfFaceName.get_mut(..family.len())?.copy_from_slice(family);
        Self::from_logfont(&font)
    }

    pub fn from_logfont(font: &LOGFONTW) -> Option<Self> {
        let handle = unsafe { CreateFontIndirectW(font) };
        (!handle.is_null()).then(|| Self(unsafe { Owned::new(Font(handle)) }))
    }

    /// Keep this font alive until every attached control is destroyed or switched.
    pub fn apply(&self, hwnd: HWND, redraw: bool) {
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, self.handle() as usize, isize::from(redraw));
        }
    }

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
pub fn wrapped_extent(hwnd: HWND, font: HFONT, text: &[u16], width: i32) -> Option<(i32, i32, i32)> {
    let length = i32::try_from(text.len()).ok()?;
    let mut bounds = RECT { right: width, bottom: 4096, ..Default::default() };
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
            Some((bounds.right - bounds.left, bounds.bottom - bounds.top, height))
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
