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
    last: Option<Frame>,
    visible: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Frame {
    bounds: [i32; 4],
    radius: f32,
    opacity: u8,
    close_fill: [f32; 4],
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
        let frame = Frame {
            bounds: [bounds.left, bounds.top, bounds.right, bounds.bottom],
            radius,
            opacity,
            close_fill,
        };
        if self.last != Some(frame) {
            let width = bounds.right - bounds.left;
            let height = bounds.bottom - bounds.top;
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
            for (index, hwnd) in windows.into_iter().enumerate() {
                let bottom = index >= 2;
                let right = index % 2 != 0;
                let x = if right { width - cap } else { 0 };
                let y = if bottom { height - cap } else { 0 };
                let fill = if index == 1 { close_fill } else { [0.0; 4] };
                let point = POINT {
                    x: bounds.left + x,
                    y: bounds.top + y,
                };
                let size = SIZE { cx: cap, cy: cap };
                let origin = POINT::default();
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: opacity,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                if !material::with_dib(null_mut(), cap, cap, |dc, pixels| {
                    for (row, pixels) in pixels.chunks_exact_mut(cap as usize).enumerate() {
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
                            dc,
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
            self.last = Some(frame);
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
}
