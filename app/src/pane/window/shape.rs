//! HWND clipping for custom corners and the legacy host-backdrop accent.
use windows::{
    Win32::{Foundation::HWND as Window, Graphics::Gdi as gdi},
    core::Owned,
};
use windows_sys::Win32::Foundation::HWND;

#[derive(Default)]
pub(in crate::pane) struct WindowShape {
    use_region: Option<bool>,
    bounds: Option<(i32, i32, i32)>,
    pub(super) hidden: bool,
}

impl WindowShape {
    pub(in crate::pane) fn custom() -> Self {
        Self { use_region: Some(true), ..Self::default() }
    }

    pub(in crate::pane) fn update(&mut self, hwnd: HWND, width: i32, height: i32, radius: f32, scale: f32) {
        let use_region = *self.use_region.get_or_insert_with(|| {
            let mut preference = 0i32;
            unsafe {
                windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
                    windows::Win32::Foundation::HWND(hwnd),
                    windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&raw mut preference).cast(),
                    size_of::<i32>() as u32,
                )
                .is_err()
            }
        });
        if !use_region {
            return;
        }
        // Match the composition outer radius. GDI uses a diameter.
        let diameter = if radius > 0.0 {
            (radius * scale * 2.0).round() as i32
        } else {
            0
        }
        .clamp(0, width.min(height).max(0));
        let bounds = (diameter > 0).then_some((width, height, diameter));
        if self.bounds == bounds {
            return;
        }
        if self.hidden || Self::apply(hwnd, bounds, false) {
            self.bounds = bounds;
        }
    }

    pub(super) fn hide(&mut self, hwnd: HWND, hidden: bool) {
        if self.hidden != hidden && Self::apply(hwnd, self.bounds, hidden) {
            self.hidden = hidden;
        }
    }

    fn apply(hwnd: HWND, bounds: Option<(i32, i32, i32)>, hidden: bool) -> bool {
        unsafe {
            let region = if hidden {
                gdi::CreateRectRgn(0, 0, 0, 0)
            } else if let Some((width, height, diameter)) = bounds {
                gdi::CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter)
            } else {
                return gdi::SetWindowRgn(Window(hwnd), None, true) != 0;
            };
            windows::checked::set_window_region(Window(hwnd), Owned::new(region))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

    #[test]
    fn downlevel_corners_follow_resize_dpi_and_drag_visibility() {
        let window = windows_window::Window::new("Downlevel corners")
            .size(240, 160)
            .style(WS_POPUP)
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        let mut shape = WindowShape {
            use_region: Some(true),
            ..Default::default()
        };
        unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            shape.update(hwnd, 240, 160, 20.0, 1.0);
            assert_eq!(GetWindowRgn(hwnd, region), COMPLEXREGION);
            assert_eq!(PtInRegion(region, 0, 0), 0);
            assert_ne!(PtInRegion(region, 120, 0), 0);
            // A failed region allocation must not clear the current clip.
            assert!(!windows::checked::set_window_region(
                Window(hwnd),
                Owned::default()
            ));
            assert_eq!(GetWindowRgn(hwnd, region), COMPLEXREGION);
            shape.hide(hwnd, true);
            assert_eq!(GetWindowRgn(hwnd, region), NULLREGION);
            shape.update(hwnd, 320, 200, 20.0, 2.0);
            assert_eq!(GetWindowRgn(hwnd, region), NULLREGION);
            shape.hide(hwnd, false);
            assert_eq!(GetWindowRgn(hwnd, region), COMPLEXREGION);
            assert_eq!(PtInRegion(region, 10, 10), 0);
            assert_ne!(PtInRegion(region, 300, 100), 0);
            shape.update(hwnd, 320, 200, 0.0, 2.0);
            assert_eq!(GetWindowRgn(hwnd, region), 0);
            DeleteObject(region);
        }
    }
}
