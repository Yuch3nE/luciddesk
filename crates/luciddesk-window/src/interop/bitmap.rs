//! Memory DC lifetime and per-pixel alpha presentation for layered windows.
use std::ptr::{null, null_mut};
use windows::checked::DibSection;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
};

pub(crate) struct Dib {
    pub(crate) dc: HDC,
    previous: HGDIOBJ,
    bitmap: DibSection,
    size: SIZE,
}

impl Dib {
    fn new(dc: HDC, width: i32, height: i32) -> Option<Self> {
        let bitmap = DibSection::new(width, height).ok()?;
        unsafe {
            let dc = CreateCompatibleDC(dc);
            if dc.is_null() {
                return None;
            }
            let previous = SelectObject(dc, bitmap.handle().0);
            if previous.is_null() {
                DeleteDC(dc);
                return None;
            }
            Some(Self { dc, previous, bitmap, size: SIZE { cx: width, cy: height } })
        }
    }

    pub(crate) fn pixels(&mut self) -> &mut [u32] {
        self.bitmap.pixels()
    }

    // Do not hold a pixel slice across native drawing. Flush before CPU access.
    pub(crate) fn draw(&mut self, draw: impl FnOnce(HDC)) {
        draw(self.dc);
        unsafe {
            GdiFlush();
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // A selected bitmap cannot be deleted. Restore first, including on unwind.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteDC(self.dc);
        }
    }
}

pub(crate) fn with_dib(dc: HDC, width: i32, height: i32, paint: impl FnOnce(&mut Dib) -> bool) -> bool {
    Dib::new(dc, width, height).is_some_and(|mut dib| paint(&mut dib))
}

/// A missing source reuses the existing surface during a position/opacity update.
pub(crate) fn present(hwnd: HWND, point: POINT, opacity: u8, source: Option<&Dib>) -> bool {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: opacity,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let origin = POINT::default();
    let (size, dc, offset) = match source {
        Some(dib) => (&raw const dib.size, dib.dc, &raw const origin),
        None => (null(), null_mut(), null()),
    };
    unsafe { UpdateLayeredWindow(hwnd, null_mut(), &point, size, dc, offset, 0, &blend, ULW_ALPHA) != 0 }
}

/// Upload a top-down, premultiplied BGRA preview once, before showing the HWND.
pub fn present_bgra(hwnd: HWND, point: POINT, size: SIZE, opacity: u8, pixels: &[u8]) -> bool {
    if size.cx <= 0
        || size.cy <= 0
        || (size.cx as usize).checked_mul(size.cy as usize).and_then(|n| n.checked_mul(4))
            != Some(pixels.len())
    {
        return false;
    }
    with_dib(null_mut(), size.cx, size.cy, |dib| {
        dib.bitmap.bytes().copy_from_slice(pixels);
        present(hwnd, point, opacity, Some(dib))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_surfaces_before_allocating() {
        for (w, h) in [(-1, 2), (3, 0), (i32::MAX, i32::MAX)] {
            assert!(DibSection::new(w, h).is_err());
        }
        assert!(!present_bgra(null_mut(), POINT::default(), SIZE { cx: 1, cy: 1 }, 255, &[0; 3]));
    }

    #[test]
    #[ignore = "Run alone: checks the process-wide GDI handle count"]
    fn repeated_surface_and_font_use_releases_handles() {
        use super::super::native_edit::{EditFont, line_height_on};
        use windows_sys::Win32::System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources};
        let count = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
        let exercise = || {
            let font = EditFont::new("Segoe UI", 16).unwrap();
            assert!(with_dib(null_mut(), 32, 32, |dib| {
                assert!(line_height_on(dib.dc, font.handle()).unwrap() > 0);
                dib.pixels()[0] = 0xff00_00ff;
                true
            }));
        };
        exercise();
        let before = count();
        for _ in 0..256 {
            exercise();
        }
        unsafe {
            GdiFlush();
        }
        assert_eq!(count(), before);
    }
}
