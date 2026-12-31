//! Transfer HWND clip ownership only after successful allocation and installation.
use windows::{
    Win32::{Foundation::HWND as Window, Graphics::Gdi as gdi},
    core::Owned,
};
use windows_sys::Win32::Foundation::{HWND, RECT};

pub fn clip(hwnd: HWND, [left, top, right, bottom]: [i32; 4]) -> bool {
    let region = unsafe { Owned::new(gdi::CreateRectRgn(left, top, right, bottom)) };
    windows::checked::set_window_region(Window(hwnd), region)
}

pub fn round_rect(hwnd: HWND, width: i32, height: i32, diameter: i32) -> bool {
    let region =
        unsafe { Owned::new(gdi::CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter)) };
    windows::checked::set_window_region(Window(hwnd), region)
}

pub fn clear(hwnd: HWND) -> bool {
    unsafe { gdi::SetWindowRgn(Window(hwnd), None, true) != 0 }
}

/// Keep partially covered pixels outside the main HWND when the corner
/// surfaces can blend them with the desktop.
pub(crate) fn apply_rounded_region(
    hwnd: HWND,
    width: i32,
    height: i32,
    radius: f32,
    antialias: bool,
) -> bool {
    rounded_region(width, height, radius, antialias)
        .is_some_and(|region| windows::checked::set_window_region(Window(hwnd), region))
}

fn rounded_region(width: i32, height: i32, radius: f32, antialias: bool) -> Option<Owned<gdi::HRGN>> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let frame = RECT { left: 0, top: 0, right: width, bottom: height };
    let cap = (radius.ceil() as i32).clamp(0, height / 2);
    let limit = if antialias { -0.5 } else { 0.0 };
    unsafe {
        let region = Owned::new(gdi::CreateRectRgn(0, cap, width, (height - cap).max(cap)));
        if region.is_invalid() {
            return None;
        }
        if cap == 0 {
            return Some(region);
        }
        // Reuse one scratch region across all top and bottom scanlines.
        let row = Owned::new(gdi::CreateRectRgn(0, 0, 0, 0));
        if row.is_invalid() {
            return None;
        }
        let max_x = width / 2;
        for y in 0..cap {
            let py = y as f32 + 0.5;
            let mut left = 0;
            while left < max_x && rounded_sdf(left as f32 + 0.5, py, frame, radius) > limit {
                left += 1;
            }
            let right = (width - left).max(left);
            if right > left {
                for row_y in [y, height - 1 - y] {
                    if !gdi::SetRectRgn(*row, left, row_y, right, row_y + 1).as_bool()
                        || gdi::CombineRgn(Some(*region), Some(*region), Some(*row), gdi::RGN_OR).0 == 0
                    {
                        return None;
                    }
                }
            }
        }
        Some(region)
    }
}

pub(crate) fn rounded_sdf(px: f32, py: f32, frame: RECT, radius: f32) -> f32 {
    let w = (frame.right - frame.left) as f32;
    let h = (frame.bottom - frame.top) as f32;
    let cx = frame.left as f32 + w * 0.5;
    let cy = frame.top as f32 + h * 0.5;
    let r = radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    let qx = (px - cx).abs() - (w * 0.5 - r);
    let qy = (py - cy).abs() - (h * 0.5 - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::PtInRegion;
    #[test]
    fn rounded_region_matches_the_painted_corners() {
        let (width, height) = (49u16, 32u16);
        let frame = RECT { left: 0, top: 0, right: i32::from(width), bottom: i32::from(height) };
        for radius in [0.0, 4.0, 9.5, 16.0] {
            for antialias in [false, true] {
                let region = rounded_region(frame.right, frame.bottom, radius, antialias).unwrap();
                let limit = if antialias { -0.5 } else { 0.0 };
                for y in 0..height {
                    for x in 0..width {
                        let d = rounded_sdf(f32::from(x) + 0.5, f32::from(y) + 0.5, frame, radius);
                        assert_eq!(
                            unsafe { PtInRegion(region.0, i32::from(x), i32::from(y)) } != 0,
                            d <= limit,
                            "point ({x}, {y}), radius {radius}, antialias {antialias}",
                        );
                    }
                }
            }
        }
    }
}
