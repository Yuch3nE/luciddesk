//! Adapt the host's active language and font generation to the shared Canvas.
pub(super) use luciddesk_ui::canvas::*;
use windows::{canvas as c, core::Result};

fn fallback() -> FontFallback<'static> {
    FontFallback {
        family: crate::i18n::default_font(),
        revision: super::assets::font_revision(),
    }
}

pub(super) fn apply_fallback(format: &c::TextFormat) -> Result<()> {
    luciddesk_ui::canvas::apply_fallback(format, fallback())
}

pub(super) fn ellipsis(format: &c::TextFormat) -> Result<()> {
    luciddesk_ui::canvas::ellipsis(format, fallback())
}

pub(super) fn label_format(
    family: &str,
    size: f32,
    weight: i32,
    alignment: c::TextAlignment,
    wrapping: c::WordWrapping,
    delimiter: Option<char>,
) -> Result<c::TextFormat> {
    luciddesk_ui::canvas::label_format(
        family,
        size,
        weight,
        alignment,
        wrapping,
        delimiter,
        fallback(),
    )
}

/// Schedule control repainting only while the last visible frame was moving.
#[derive(Default)]
pub(super) struct ControlRedraw(super::frame_clock::FrameTimer<0x4c46>);

impl ControlRedraw {
    pub fn tick(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        msg: u32,
        wp: usize,
        lp: isize,
    ) -> bool {
        self.tick_region(hwnd, msg, wp, lp, None)
    }

    pub fn tick_region(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        msg: u32,
        wp: usize,
        lp: isize,
        region: Option<&windows_sys::Win32::Foundation::RECT>,
    ) -> bool {
        if !self.0.tick(hwnd, msg, wp, lp) {
            return false;
        }
        self.sync(hwnd, true);
        if self.0.active() {
            unsafe {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                    hwnd,
                    region.map_or(std::ptr::null(), std::ptr::from_ref),
                    0,
                );
            }
        }
        true
    }

    pub fn sync(&mut self, hwnd: windows_sys::Win32::Foundation::HWND, playing: bool) {
        if playing && super::visibility::drawable(hwnd) {
            self.0.start(hwnd);
        } else {
            self.0.stop(hwnd);
        }
    }
}

#[cfg(test)]
mod tests;
