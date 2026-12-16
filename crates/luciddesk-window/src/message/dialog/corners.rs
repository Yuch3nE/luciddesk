//! Blend the partially covered dialog corner pixels with the desktop.
//! The owner still handles native child controls and all input.
use super::material;
use crate::control_style::ElevationGradient;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

#[derive(Default)]
pub(super) struct Corners {
    windows: Option<[HWND; 4]>,
    surface: Option<SurfaceKey>,
    placement: Option<PlacementKey>,
    visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SurfaceKey {
    width: i32,
    height: i32,
    radius: f32,
    surface: [[f32; 4]; 2],
    close_fill: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PlacementKey {
    left: i32,
    top: i32,
    opacity: u8,
}

impl Corners {
    pub(super) fn create(owner: HWND) -> Self {
        let mut corners = Self {
            windows: Some([null_mut(); 4]),
            ..Self::default()
        };
        for window in corners.windows.as_mut().unwrap() {
            *window = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    windows_sys::w!("STATIC"),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    owner,
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            if window.is_null() {
                return Self::default();
            }
        }
        corners
    }

    pub(super) fn available(&self) -> bool {
        self.windows.is_some()
    }

    pub(super) fn hide(&mut self) {
        if self.visible
            && let Some(windows) = self.windows
        {
            for hwnd in windows {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            self.visible = false;
        }
    }

    pub(super) fn present(
        &mut self,
        bounds: RECT,
        radius: f32,
        opacity: u8,
        gradient: ElevationGradient,
        surface: [[f32; 4]; 2],
        close_fill: [f32; 4],
    ) -> bool {
        let Some(windows) = self.windows else {
            return false;
        };
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        let surface_key = SurfaceKey {
            width,
            height,
            radius,
            surface,
            close_fill,
        };
        let placement_key = PlacementKey {
            left: bounds.left,
            top: bounds.top,
            opacity,
        };
        let surface_dirty = self.surface != Some(surface_key);
        if surface_dirty || self.placement != Some(placement_key) {
            let cap = (radius.ceil() as i32).min(width / 2).min(height / 2);
            if cap <= 0 {
                return false;
            }
            let local = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: opacity,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            for (index, hwnd) in windows.into_iter().enumerate() {
                let bottom = index >= 2;
                let right = index % 2 != 0;
                let x = if right { width - cap } else { 0 };
                let y = if bottom { height - cap } else { 0 };
                let point = POINT {
                    x: bounds.left + x,
                    y: bounds.top + y,
                };
                if !surface_dirty {
                    // During reveal/dismiss slide and fade, reuse the uploaded corner
                    // bitmaps and update only window position and constant alpha.
                    if unsafe {
                        UpdateLayeredWindow(
                            hwnd,
                            null_mut(),
                            &point,
                            null(),
                            null_mut(),
                            null(),
                            0,
                            &blend,
                            ULW_ALPHA,
                        )
                    } == 0
                    {
                        return false;
                    }
                    continue;
                }
                let fill = if index == 1 { close_fill } else { [0.0; 4] };
                let size = SIZE { cx: cap, cy: cap };
                let origin = POINT::default();
                if !material::with_dib(null_mut(), cap, cap, |dib| {
                    for (row, pixels) in dib.pixels().chunks_exact_mut(cap as usize).enumerate() {
                        let py = (y + row as i32) as f32 + 0.5;
                        let rim = material::sample_gradient(gradient, py / height as f32);
                        for (column, pixel) in pixels.iter_mut().enumerate() {
                            let px = (x + column as i32) as f32 + 0.5;
                            let distance = material::rounded_sdf(px, py, local, radius);
                            *pixel =
                                fringe_pixel(distance, surface[usize::from(bottom)], fill, rim);
                        }
                    }
                    unsafe {
                        UpdateLayeredWindow(
                            hwnd,
                            null_mut(),
                            &point,
                            &size,
                            dib.dc,
                            &origin,
                            0,
                            &blend,
                            ULW_ALPHA,
                        ) != 0
                    }
                }) {
                    return false;
                }
            }
            self.surface = Some(surface_key);
            self.placement = Some(placement_key);
        }
        if !self.visible {
            for hwnd in windows {
                unsafe {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
            }
            self.visible = true;
        }
        true
    }
}

impl Drop for Corners {
    fn drop(&mut self) {
        if let Some(windows) = self.windows.take() {
            for hwnd in windows {
                if !hwnd.is_null() {
                    unsafe {
                        DestroyWindow(hwnd);
                    }
                }
            }
        }
    }
}

fn fringe_pixel(distance: f32, surface: [f32; 4], fill: [f32; 4], rim: [f32; 4]) -> u32 {
    let coverage = 0.5 - distance;
    if !(0.0..1.0).contains(&coverage) {
        return 0;
    }
    let pixel = material::source_over(rim, material::source_over(fill, surface));
    u32::from_le_bytes(material::encode_bgra(pixel.map(|value| value * coverage)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fringe_blends_only_pixels_partially_covered_by_the_dialog() {
        let surface = [0.2, 0.4, 0.6, 1.0];
        let paint = |distance| fringe_pixel(distance, surface, [0.0; 4], [0.0; 4]);
        assert_eq!(paint(-0.5), 0);
        assert_eq!(paint(0.5), 0);
        assert_eq!(paint(1.0), 0);
        assert_eq!(paint(0.0).to_le_bytes(), [77, 51, 26, 128]);
        assert!(paint(-0.25) > paint(0.25));
    }

    #[test]
    fn surface_cache_invalidates_on_backdrop_change_while_placement_updates_separately() {
        let opaque = SurfaceKey {
            width: 320,
            height: 200,
            radius: 8.0,
            surface: [[0.12, 0.12, 0.12, 1.0]; 2],
            close_fill: [0.0; 4],
        };
        let live = SurfaceKey {
            surface: [[0.0; 4]; 2],
            ..opaque
        };
        assert_ne!(opaque, live);
        assert_ne!(
            PlacementKey { left: 10, top: 20, opacity: 128 },
            PlacementKey { left: 10, top: 18, opacity: 192 },
        );
    }
}
