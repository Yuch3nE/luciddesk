use crate::control_style::ElevationGradient;
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{Dwm::*, Gdi::*},
};

fn set_window_attribute(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
    unsafe {
        DwmSetWindowAttribute(hwnd, attribute as u32, (&raw const value).cast(), size_of::<u32>() as u32);
    }
}

pub(super) fn configure_frame(hwnd: HWND, dark: bool) {
    crate::composition::disable_window_transitions(hwnd);
    set_window_attribute(hwnd, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED as u32);
    set_window_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set_window_attribute(hwnd, DWMWA_BORDER_COLOR, 0xffff_fffe);
    set_window_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32);
    // A system backdrop can fill the rectangle outside an applied HWND region.
    set_window_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE as u32);
}

pub(super) fn opaque_surface(rgb: u32) -> [f32; 4] {
    let [b, g, r, _] = rgb.to_le_bytes();
    [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0]
}

pub(super) fn fill_surface(dc: HDC, rect: RECT, surface: [f32; 4]) -> bool {
    let pixel = u32::from_le_bytes(encode_bgra(surface));
    paint_dib_u32(dc, rect, false, |_, pixels, _, _| {
        pixels.fill(pixel);
    })
}

/// Keep partially covered pixels outside the main HWND when the corner
/// surfaces can blend them with the desktop.
pub(super) fn apply_rounded_region(hwnd: HWND, width: i32, height: i32, radius: f32, antialias: bool) -> bool {
    const RGN_OR: RGN_COMBINE_MODE = 2;
    if width <= 0 || height <= 0 {
        return false;
    }
    let frame = RECT { left: 0, top: 0, right: width, bottom: height };
    let cap = (radius.ceil() as i32).clamp(0, height / 2);
    let limit = if antialias { -0.5 } else { 0.0 };
    unsafe {
        let region = CreateRectRgn(0, cap, width, (height - cap).max(cap));
        if region.is_null() {
            return false;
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
                    let row = CreateRectRgn(left, row_y, right, row_y + 1);
                    if !row.is_null() {
                        CombineRgn(region, region, row, RGN_OR);
                        DeleteObject(row);
                    }
                }
            }
        }
        if SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
            return false;
        }
        true
    }
}

/// Draw GDI text or an icon into a premultiplied mask composited over `surface`
/// so the themed background stays consistent between glyphs. Uses dark-on-white
/// or light-on-black mask polarity matching `rgb` for ClearType contrast gamma.
pub(super) fn paint_mask(
    dc: HDC,
    rect: RECT,
    rgb: u32,
    surface: [f32; 4],
    draw: impl FnOnce(HDC, RECT, u32),
) -> bool {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return true;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let [blue, green, red, _] = rgb.to_le_bytes();
    let fg = [f32::from(red) / 255.0, f32::from(green) / 255.0, f32::from(blue) / 255.0];
    let dark_ink = (u16::from(red) * 77 + u16::from(green) * 150 + u16::from(blue) * 29) < 128 * 256;
    unsafe {
        let memory = CreateCompatibleDC(dc);
        if memory.is_null() {
            return false;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(memory);
            return false;
        }
        let previous = SelectObject(memory, bitmap);
        let length = width as usize * height as usize * 4;
        std::ptr::write_bytes(bits.cast::<u8>(), if dark_ink { 0xff } else { 0 }, length);
        draw(
            memory,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            if dark_ink { 0x000000 } else { 0xffffff },
        );
        GdiFlush();
        for pixel in std::slice::from_raw_parts_mut(bits.cast::<u8>(), length).chunks_exact_mut(4) {
            // Luminance extracts smooth grayscale coverage from ClearType RGB subpixels
            // while remaining exact for grayscale icon masks (where r == g == b).
            let luma = ((u16::from(pixel[2]) * 77
                + u16::from(pixel[1]) * 150
                + u16::from(pixel[0]) * 29
                + 128)
                >> 8) as u8;
            let alpha = f32::from(if dark_ink { 255 - luma } else { luma }) / 255.0;
            let out = source_over([fg[0], fg[1], fg[2], alpha], surface);
            pixel.copy_from_slice(&encode_bgra(out));
        }
        let painted = BitBlt(
            dc, rect.left, rect.top, width, height, memory, 0, 0, SRCCOPY,
        ) != 0;
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        DeleteDC(memory);
        painted
    }
}

/// Recover coverage for native controls painted over black and white, then
/// composite over `surface` so transparent corners match the dialog veil.
pub(super) fn paint_over_backdrop(
    dc: HDC,
    rect: RECT,
    surface: [f32; 4],
    draw: impl Fn(HDC, RECT),
) -> bool {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return true;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let memory = CreateCompatibleDC(dc);
        if memory.is_null() {
            return false;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(memory);
            return false;
        }
        let previous = SelectObject(memory, bitmap);
        let length = width as usize * height as usize * 4;
        let bits = bits.cast::<u8>();
        let local = RECT { right: width, bottom: height, ..RECT::default() };
        std::slice::from_raw_parts_mut(bits.cast::<u32>(), length / 4).fill(0xff00_0000);
        draw(memory, local);
        GdiFlush();
        let on_black = std::slice::from_raw_parts(bits, length).to_vec();
        std::ptr::write_bytes(bits, 0xff, length);
        draw(memory, local);
        GdiFlush();
        let on_white = std::slice::from_raw_parts_mut(bits, length);
        let [sb, sg, sr, sa] = encode_bgra(surface);
        for (dark, light) in on_black.chunks_exact(4).zip(on_white.chunks_exact_mut(4)) {
            let missing = light[0].saturating_sub(dark[0])
                .min(light[1].saturating_sub(dark[1]))
                .min(light[2].saturating_sub(dark[2]));
            let alpha = (255 - missing).max(dark[0]).max(dark[1]).max(dark[2]);
            let inv = u16::from(255 - alpha);
            let blend = |fg: u8, bg: u8| fg.saturating_add(((u16::from(bg) * inv + 127) / 255) as u8);
            light.copy_from_slice(&[
                blend(dark[0], sb),
                blend(dark[1], sg),
                blend(dark[2], sr),
                blend(alpha, sa),
            ]);
        }
        let painted = BitBlt(dc, rect.left, rect.top, width, height, memory, 0, 0, SRCCOPY) != 0;
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        DeleteDC(memory);
        painted
    }
}

pub(super) fn source_over(src: [f32; 4], dst: [f32; 4]) -> [f32; 4] {
    let a = src[3].clamp(0.0, 1.0);
    let inv = 1.0 - a;
    [
        src[0] * a + dst[0] * inv,
        src[1] * a + dst[1] * inv,
        src[2] * a + dst[2] * inv,
        a + dst[3] * inv,
    ]
}

pub(super) fn encode_bgra(premul: [f32; 4]) -> [u8; 4] {
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [to_u8(premul[2]), to_u8(premul[1]), to_u8(premul[0]), to_u8(premul[3])]
}

pub(super) fn rounded_sdf(px: f32, py: f32, frame: RECT, radius: f32) -> f32 {
    let w = (frame.right - frame.left) as f32;
    let h = (frame.bottom - frame.top) as f32;
    let cx = frame.left as f32 + w * 0.5;
    let cy = frame.top as f32 + h * 0.5;
    let r = radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    let qx = (px - cx).abs() - (w * 0.5 - r);
    let qy = (py - cy).abs() - (h * 0.5 - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

pub(super) fn sample_gradient(gradient: ElevationGradient, t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    let stop = gradient.stop.clamp(0.01, 0.99);
    let (a, b, local) = if t <= stop {
        (gradient.top, gradient.mid, t / stop)
    } else {
        (gradient.mid, gradient.bottom, (t - stop) / (1.0 - stop))
    };
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * local)
}

fn paint_dib_u32(
    dc: HDC,
    rect: RECT,
    clear: bool,
    fill: impl FnOnce(HDC, &mut [u32], i32, i32),
) -> bool {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return true;
    }
    with_dib(dc, width, height, |memory, pixels| {
        if clear {
            pixels.fill(0);
        }
        fill(memory, pixels, width, height);
        unsafe { BitBlt(dc, rect.left, rect.top, width, height, memory, 0, 0, SRCCOPY) != 0 }
    })
}

pub(super) fn with_dib(
    dc: HDC,
    width: i32,
    height: i32,
    use_dib: impl FnOnce(HDC, &mut [u32]) -> bool,
) -> bool {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let memory = CreateCompatibleDC(dc);
        if memory.is_null() {
            return false;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(memory);
            return false;
        }
        let previous = SelectObject(memory, bitmap);
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), width as usize * height as usize);
        let painted = use_dib(memory, pixels);
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        DeleteDC(memory);
        painted
    }
}

fn paint_dib(dc: HDC, rect: RECT, fill: impl FnOnce(HDC, &mut [u8], i32, i32)) -> bool {
    paint_dib_u32(dc, rect, true, |memory, pixels, width, height| {
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast::<u8>(), pixels.len() * 4)
        };
        fill(memory, bytes, width, height);
    })
}

fn fill_card_pixels(
    pixels: &mut [u32],
    width: i32,
    height: i32,
    radius: f32,
    stroke: f32,
    fill: [f32; 4],
    border: [f32; 4],
    surface: [f32; 4],
) {
    let w = width as usize;
    let h = height as usize;
    let frame = RECT { left: 0, top: 0, right: width, bottom: height };
    let sample_card = |x: usize, y: usize| -> u32 {
        let d = rounded_sdf(x as f32 + 0.5, y as f32 + 0.5, frame, radius);
        let fill_cov = (0.5 - d).clamp(0.0, 1.0);
        let inner_cov = (0.5 - (d + stroke)).clamp(0.0, 1.0);
        let border_cov = (fill_cov - inner_cov).clamp(0.0, 1.0);
        let mut dst = surface;
        if fill_cov > 0.0 {
            dst = source_over([fill[0], fill[1], fill[2], fill[3] * fill_cov], dst);
        }
        if border_cov > 0.0 {
            dst = source_over([border[0], border[1], border[2], border[3] * border_cov], dst);
        }
        u32::from_le_bytes(encode_bgra(dst))
    };
    let r = radius.clamp(0.0, (width as f32 * 0.5).min(height as f32 * 0.5));
    let stroke_px = stroke.max(0.0);
    let corner = (r.ceil() + stroke_px.ceil()) as usize + 1;
    let edge = stroke_px.ceil() as usize + 1;
    if w <= corner * 2 || h <= corner * 2 {
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                pixels[row + x] = sample_card(x, y);
            }
        }
        return;
    }
    // Fill the entire interior in one pass, then evaluate SDF only on the four
    // small corner blocks and straight edge strips.
    let interior = u32::from_le_bytes(encode_bgra(source_over(fill, surface)));
    pixels.fill(interior);
    for y in (0..corner).chain(h - corner..h) {
        let row = y * w;
        for x in 0..corner {
            pixels[row + x] = sample_card(x, y);
        }
        for x in w - corner..w {
            pixels[row + x] = sample_card(x, y);
        }
    }
    for y in (0..edge).chain(h - edge..h) {
        let row = y * w;
        let px = sample_card(corner, y);
        pixels[row + corner..row + w - corner].fill(px);
    }
    let left_edge: Vec<u32> = (0..edge).map(|x| sample_card(x, corner)).collect();
    let right_edge: Vec<u32> = (w - edge..w).map(|x| sample_card(x, corner)).collect();
    for y in corner..h - corner {
        let row = y * w;
        pixels[row..row + edge].copy_from_slice(&left_edge);
        pixels[row + w - edge..row + w].copy_from_slice(&right_edge);
    }
}

/// Paint an antialiased rounded card with a crisp concentric stroke in exact
/// 32-bit premultiplied BGRA so corners blend cleanly over the supplied surface.
pub(super) fn paint_card(
    dc: HDC,
    rect: RECT,
    radius: f32,
    stroke: f32,
    fill: [f32; 4],
    border: [f32; 4],
    surface: [f32; 4],
) -> bool {
    paint_dib_u32(dc, rect, false, |_, pixels, width, height| {
        fill_card_pixels(pixels, width, height, radius, stroke, fill, border, surface);
    })
}

/// Paint a crisp horizontal divider with exact premultiplied alpha.
pub(super) fn paint_divider(
    dc: HDC,
    rect: RECT,
    color: [f32; 4],
    surface: [f32; 4],
) -> bool {
    let pixel = u32::from_le_bytes(encode_bgra(source_over(color, surface)));
    paint_dib_u32(dc, rect, false, |_, pixels, _, _| {
        pixels.fill(pixel);
    })
}

/// Paint only the outer 1px top-lit rounded frame rim in four small corner patches
/// and four 1px edge strips, preserving exact premultiplied alpha without touching interior content.
pub(super) fn paint_frame_rim(
    dc: HDC,
    frame: RECT,
    radius: f32,
    stroke: f32,
    gradient: ElevationGradient,
    surface_at: impl Fn(i32) -> [f32; 4],
) -> bool {
    let width = frame.right - frame.left;
    let height = frame.bottom - frame.top;
    if width <= 0 || height <= 0 || stroke <= 0.0 {
        return true;
    }
    let cap = (radius.ceil() as i32 + 1).min(width / 2).min(height / 2).max(1);
    let edge = (stroke.ceil() as i32).min(width / 2).min(height / 2).max(1);
    let bands = [
        // Four corner patches
        RECT { left: frame.left, top: frame.top, right: frame.left + cap, bottom: frame.top + cap },
        RECT { left: frame.right - cap, top: frame.top, right: frame.right, bottom: frame.top + cap },
        RECT { left: frame.left, top: frame.bottom - cap, right: frame.left + cap, bottom: frame.bottom },
        RECT { left: frame.right - cap, top: frame.bottom - cap, right: frame.right, bottom: frame.bottom },
        // Four straight edge strips
        RECT { left: frame.left + cap, top: frame.top, right: frame.right - cap, bottom: frame.top + edge },
        RECT { left: frame.left + cap, top: frame.bottom - edge, right: frame.right - cap, bottom: frame.bottom },
        RECT { left: frame.left, top: frame.top + cap, right: frame.left + edge, bottom: frame.bottom - cap },
        RECT { left: frame.right - edge, top: frame.top + cap, right: frame.right, bottom: frame.bottom - cap },
    ];
    let frame_h = height as f32;
    let mut ok = true;
    for band in bands {
        if band.right <= band.left || band.bottom <= band.top {
            continue;
        }
        ok &= paint_dib(dc, band, |_, pixels, bw, bh| {
            for ly in 0..bh as usize {
                let y = band.top + ly as i32;
                let py = y as f32 + 0.5;
                let t = (py - frame.top as f32) / frame_h;
                let rim = sample_gradient(gradient, t);
                let bg = surface_at(y);
                for lx in 0..bw as usize {
                    let px = (band.left + lx as i32) as f32 + 0.5;
                    let d = rounded_sdf(px, py, frame, radius);
                    let fill_cov = (0.5 - d).clamp(0.0, 1.0);
                    let inner_cov = (0.5 - (d + stroke)).clamp(0.0, 1.0);
                    let border_cov = (fill_cov - inner_cov).clamp(0.0, 1.0);
                    let mut dst = bg;
                    if border_cov > 0.0 {
                        dst = source_over([rim[0], rim[1], rim[2], rim[3] * border_cov], dst);
                    }
                    let idx = (ly * bw as usize + lx) * 4;
                    pixels[idx..idx + 4].copy_from_slice(&encode_bgra(dst));
                }
            }
        });
    }
    ok
}

/// Paint the caption close button clipped to the outer dialog corner radius
/// with its centered glyph and continuous 1px top-lit frame rim in one premultiplied DIB.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_close_button(
    dc: HDC,
    rect: RECT,
    frame: RECT,
    radius: f32,
    stroke: f32,
    fill: [f32; 4],
    border: ElevationGradient,
    icon_rgb: u32,
    surface: [f32; 4],
    draw_icon: impl FnOnce(HDC, RECT),
) -> bool {
    let [ib, ig, ir, _] = icon_rgb.to_le_bytes();
    let icon = [f32::from(ir) / 255.0, f32::from(ig) / 255.0, f32::from(ib) / 255.0];
    let frame_h = (frame.bottom - frame.top).max(1) as f32;
    paint_dib(dc, rect, |memory, pixels, width, height| {
        draw_icon(memory, RECT { left: 0, top: 0, right: width, bottom: height });
        unsafe { GdiFlush(); }
        for y in 0..height as usize {
            let py = (rect.top + y as i32) as f32 + 0.5;
            let t = (py - frame.top as f32) / frame_h;
            let rim = sample_gradient(border, t);
            for x in 0..width as usize {
                let idx = (y * width as usize + x) * 4;
                let mask_a = f32::from(*pixels[idx..idx + 3].iter().max().unwrap()) / 255.0;
                let px = (rect.left + x as i32) as f32 + 0.5;
                let d = rounded_sdf(px, py, frame, radius);
                let fill_cov = (0.5 - d).clamp(0.0, 1.0);
                let inner_cov = (0.5 - (d + stroke)).clamp(0.0, 1.0);
                let border_cov = (fill_cov - inner_cov).clamp(0.0, 1.0);
                let mut dst = surface;
                if fill_cov > 0.0 && fill[3] > 0.0 {
                    dst = source_over([fill[0], fill[1], fill[2], fill[3] * fill_cov], dst);
                }
                if mask_a > 0.0 {
                    dst = source_over([icon[0], icon[1], icon[2], mask_a * fill_cov], dst);
                }
                if border_cov > 0.0 {
                    dst = source_over([rim[0], rim[1], rim[2], rim[3] * border_cov], dst);
                }
                pixels[idx..idx + 4].copy_from_slice(&encode_bgra(dst));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_compositing_preserves_opaque_foreground_and_clear_background() {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 2,
                biHeight: -1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
            assert!(!bitmap.is_null());
            let previous = SelectObject(dc, bitmap);
            let selection = CreateSolidBrush(0x00c0_6020);
            let painted = paint_over_backdrop(
                dc,
                RECT { right: 2, bottom: 1, ..RECT::default() },
                [0.0; 4],
                |target, _| {
                    FillRect(target, &RECT { right: 1, bottom: 1, ..RECT::default() }, selection);
                },
            );
            GdiFlush();
            let pixels = *bits.cast::<[u8; 8]>();
            DeleteObject(selection);
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
            assert!(painted);
            assert_eq!(pixels, [0xc0, 0x60, 0x20, 255, 0, 0, 0, 0]);
        }
    }

    #[test]
    fn premultiplied_frame_rim_and_card_keep_one_pixel_edges_and_antialiased_corners() {
        let (width, height) = (48, 36);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
            assert!(!bitmap.is_null());
            let previous = SelectObject(dc, bitmap);
            let len = (width * height * 4) as usize;
            let frame = RECT { left: 0, top: 0, right: width, bottom: height };
            std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
            let grad = crate::control_style::panel_border_gradient(true, 1.0);
            assert!(paint_frame_rim(dc, frame, 8.0, 1.0, grad, |_| [0.0; 4]));
            GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len);
            let px = |x: i32, y: i32| {
                let i = ((y * width + x) * 4) as usize;
                [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
            };
            // Outside the 8px rounded corner is clear; top edge is crisp 1px premultiplied alpha.
            assert_eq!(px(0, 0), [0, 0, 0, 0]);
            let top_edge = px(width / 2, 0);
            assert!(top_edge[3] > 0 && top_edge[0] <= top_edge[3]);
            assert_eq!(px(width / 2, 1), [0, 0, 0, 0]);
            assert_ne!(top_edge, px(width / 2, height - 1));

            // Card corners blend smoothly from clear outside to opaque inside.
            std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
            assert!(paint_card(dc, frame, 8.0, 1.0, [0.18, 0.18, 0.18, 1.0], [1.0, 1.0, 1.0, 0.08], [0.0; 4]));
            GdiFlush();
            let card = std::slice::from_raw_parts(bits.cast::<u8>(), len);
            let cpx = |x: i32, y: i32| {
                let i = ((y * width + x) * 4) as usize;
                [card[i], card[i + 1], card[i + 2], card[i + 3]]
            };
            assert_eq!(cpx(0, 0), [0, 0, 0, 0]);
            assert_eq!(cpx(width / 2, height / 2)[3], 255);
            assert!((0..8).any(|y| (0..8).any(|x| {
                let a = cpx(x, y)[3];
                a > 0 && a < 255
            })));
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
    }

    #[test]
    fn fast_card_fill_matches_full_sdf_pixel_for_pixel() {
        let fill = [0.18, 0.18, 0.18, 1.0];
        let border = [1.0, 1.0, 1.0, 0.08];
        let surface = opaque_surface(0x202020);
        for (width, height, radius, stroke) in [
            (64, 48, 8.0, 1.0),
            (65, 49, 12.0, 1.0),
            (18, 16, 8.0, 1.0),
            (40, 30, 0.0, 1.5),
        ] {
            let mut fast = vec![0u32; (width * height) as usize];
            fill_card_pixels(&mut fast, width, height, radius, stroke, fill, border, surface);
            let frame = RECT { left: 0, top: 0, right: width, bottom: height };
            for y in 0..height as usize {
                for x in 0..width as usize {
                    let d = rounded_sdf(x as f32 + 0.5, y as f32 + 0.5, frame, radius);
                    let fill_cov = (0.5 - d).clamp(0.0, 1.0);
                    let inner_cov = (0.5 - (d + stroke)).clamp(0.0, 1.0);
                    let border_cov = (fill_cov - inner_cov).clamp(0.0, 1.0);
                    let mut dst = surface;
                    if fill_cov > 0.0 {
                        dst = source_over([fill[0], fill[1], fill[2], fill[3] * fill_cov], dst);
                    }
                    if border_cov > 0.0 {
                        dst = source_over([border[0], border[1], border[2], border[3] * border_cov], dst);
                    }
                    let expected = u32::from_le_bytes(encode_bgra(dst));
                    assert_eq!(
                        fast[y * width as usize + x], expected,
                        "mismatch at ({x}, {y}) for {width}x{height} r={radius} s={stroke}"
                    );
                }
            }
        }
    }
}
