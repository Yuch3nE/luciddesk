use crate::control_style::ElevationGradient;
use std::{mem::size_of, ptr::null_mut};
use windows::{
    Win32::{Foundation::HWND as Window, Graphics::Gdi as gdi},
    core::Owned,
};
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
    paint_dib(dc, rect, |dib, _, _| dib.pixels().fill(pixel))
}

/// Keep partially covered pixels outside the main HWND when the corner
/// surfaces can blend them with the desktop.
pub(super) fn apply_rounded_region(hwnd: HWND, width: i32, height: i32, radius: f32, antialias: bool) -> bool {
    rounded_region(width, height, radius, antialias)
        .is_some_and(|region| windows::checked::set_window_region(Window(hwnd), region))
}

fn rounded_region(
    width: i32,
    height: i32,
    radius: f32,
    antialias: bool,
) -> Option<Owned<gdi::HRGN>> {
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
                        || gdi::CombineRgn(Some(*region), Some(*region), Some(*row), gdi::RGN_OR).0
                            == 0
                    {
                        return None;
                    }
                }
            }
        }
        Some(region)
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
    let [blue, green, red, _] = rgb.to_le_bytes();
    let fg = [f32::from(red) / 255.0, f32::from(green) / 255.0, f32::from(blue) / 255.0];
    let dark_ink = (u16::from(red) * 77 + u16::from(green) * 150 + u16::from(blue) * 29) < 128 * 256;
    paint_dib(dc, rect, |dib, width, height| {
        dib.pixels().fill(if dark_ink { u32::MAX } else { 0 });
        let local = RECT { right: width, bottom: height, ..RECT::default() };
        dib.draw(|memory| draw(memory, local, if dark_ink { 0x000000 } else { 0xffffff }));
        for pixel in dib.pixels() {
            let [b, g, r, _] = pixel.to_le_bytes();
            // Luminance extracts smooth grayscale coverage from ClearType RGB subpixels
            // while remaining exact for grayscale icon masks (where r == g == b).
            let luma = ((u16::from(r) * 77
                + u16::from(g) * 150
                + u16::from(b) * 29
                + 128)
                >> 8) as u8;
            let alpha = f32::from(if dark_ink { 255 - luma } else { luma }) / 255.0;
            let out = source_over([fg[0], fg[1], fg[2], alpha], surface);
            *pixel = u32::from_le_bytes(encode_bgra(out));
        }
    })
}

/// Recover coverage for native controls painted over black and white, then
/// composite over `surface` so transparent corners match the dialog veil.
pub(super) fn paint_over_backdrop(
    dc: HDC,
    rect: RECT,
    surface: [f32; 4],
    draw: impl Fn(HDC, RECT),
) -> bool {
    paint_dib(dc, rect, |dib, width, height| {
        let local = RECT { right: width, bottom: height, ..RECT::default() };
        dib.pixels().fill(0xff00_0000);
        dib.draw(|memory| draw(memory, local));
        let on_black = dib.pixels().to_vec();
        dib.pixels().fill(u32::MAX);
        dib.draw(|memory| draw(memory, local));
        let [sb, sg, sr, sa] = encode_bgra(surface);
        for (dark, pixel) in on_black.into_iter().zip(dib.pixels()) {
            let dark = dark.to_le_bytes();
            let light = pixel.to_le_bytes();
            let missing = light[0].saturating_sub(dark[0])
                .min(light[1].saturating_sub(dark[1]))
                .min(light[2].saturating_sub(dark[2]));
            let alpha = (255 - missing).max(dark[0]).max(dark[1]).max(dark[2]);
            let inv = u16::from(255 - alpha);
            let blend = |fg: u8, bg: u8| fg.saturating_add(((u16::from(bg) * inv + 127) / 255) as u8);
            *pixel = u32::from_le_bytes([
                blend(dark[0], sb),
                blend(dark[1], sg),
                blend(dark[2], sr),
                blend(alpha, sa),
            ]);
        }
    })
}

/// `RichEdit` fills its own solid background even in `WM_PRINTCLIENT`. Replace that
/// matte in the existing buffer, keeping ink opaque and softening glyph edges.
pub(super) fn paint_notes_control(
    dc: HDC,
    rect: RECT,
    matte: u32,
    surface: [f32; 4],
    draw: impl Fn(HDC, RECT),
) -> bool {
    const FRINGE: u8 = 64;
    paint_dib(dc, rect, |dib, width, height| {
        dib.draw(|memory| draw(memory, RECT { right: width, bottom: height, ..RECT::default() }));
        let bgra = encode_bgra(surface);
        let fill = u32::from_le_bytes(bgra);
        let [mb, mg, mr, _] = matte.to_le_bytes();
        let transparent = u16::from(255 - bgra[3]);
        for pixel in dib.pixels() {
            let rgb = *pixel & 0x00ff_ffff;
            if rgb == matte {
                *pixel = fill;
                continue;
            }
            let [b, g, r, _] = rgb.to_le_bytes();
            let delta = b.abs_diff(mb).max(g.abs_diff(mg)).max(r.abs_diff(mr));
            // Fade only the low-contrast fringe. Subtract the matte's contribution
            // so DWM receives premultiplied color, even for ClearType.
            if delta >= FRINGE {
                *pixel = rgb | 0xff00_0000;
                continue;
            }
            let missing = transparent * u16::from(FRINGE - delta) / u16::from(FRINGE);
            let removed = |base: u8| u8::try_from((u16::from(base) * missing + 127) / 255).unwrap_or(255);
            let alpha = 255 - removed(255);
            let channel = |c: u8, base| c.saturating_sub(removed(base)).min(alpha);
            *pixel = u32::from_le_bytes([channel(b, mb), channel(g, mg), channel(r, mr), alpha]);
        }
    })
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

// GDI writes through the DC. Never hold an exclusive pixel slice across a draw.
pub(super) struct Dib {
    pub(super) dc: HDC,
    bits: *mut [u32],
}

impl Dib {
    pub(super) fn pixels(&mut self) -> &mut [u32] {
        // The selected bitmap lives for the entire with_dib callback.
        unsafe { &mut *self.bits }
    }

    fn draw(&mut self, draw: impl FnOnce(HDC)) {
        draw(self.dc);
        unsafe { GdiFlush(); }
    }
}

fn paint_dib(dc: HDC, rect: RECT, fill: impl FnOnce(&mut Dib, i32, i32)) -> bool {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return true;
    }
    with_dib(dc, width, height, |dib| {
        fill(dib, width, height);
        unsafe { BitBlt(dc, rect.left, rect.top, width, height, dib.dc, 0, 0, SRCCOPY) != 0 }
    })
}

pub(super) fn with_dib(
    dc: HDC,
    width: i32,
    height: i32,
    use_dib: impl FnOnce(&mut Dib) -> bool,
) -> bool {
    let info = BITMAPINFO::top_down_rgb32(width, height);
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
        let bits = std::ptr::slice_from_raw_parts_mut(bits.cast::<u32>(), width as usize * height as usize);
        let painted = use_dib(&mut Dib { dc: memory, bits });
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        DeleteDC(memory);
        painted
    }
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

// Center the visible ink, including the optical weight of asymmetric symbols
// such as the download arrow. Limit optical correction to one output pixel.
fn badge_offset(mask: &[u32], width: i32, height: i32) -> (i32, i32) {
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    let (mut weight, mut mx, mut my) = (0, 0, 0);
    let stride = usize::try_from(width).unwrap();
    for (y, row) in (0..height).zip(mask.chunks_exact(stride)) {
        for (x, &pixel) in (0..width).zip(row) {
            let a = i64::from(pixel.to_le_bytes()[0]);
            if a == 0 { continue; }
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
            weight += a;
            mx += i64::from(2 * x + 1) * a;
            my += i64::from(2 * y + 1) * a;
        }
    }
    if weight == 0 { return (0, 0); }
    let offset = |size: i32, start: i32, end: i32, moment: i64| {
        // Coordinates are doubled. Move a quarter of the way from the
        // bounds center to the ink centroid, then round once to a mask pixel.
        let center = i64::from(start + end);
        let optical = (moment - center * weight).clamp(-16 * weight, 16 * weight);
        let shift = (center - i64::from(size)) * 4 * weight + optical;
        i32::try_from((shift + shift.signum() * 4 * weight) / (8 * weight)).unwrap_or(0)
    };
    (offset(width, left, right, mx), offset(height, top, bottom, my))
}

/// Paint a crisp antialiased circular Fluent 2 status badge with a centered
/// semantic icon glyph in exact 32-bit premultiplied BGRA.
pub(super) fn paint_icon_badge(
    dc: HDC,
    rect: RECT,
    rgb: u32,
    dark: bool,
    surface: [f32; 4],
    draw_icon: impl FnOnce(HDC, RECT, f32),
) -> bool {
    let [blue, green, red, _] = rgb.to_le_bytes();
    let tint = [f32::from(red) / 255.0, f32::from(green) / 255.0, f32::from(blue) / 255.0];
    let fill_alpha = if dark { 0.14 } else { 0.11 };
    let ring_alpha = if dark { 0.24 } else { 0.20 };
    // Rasterize at twice the output resolution so odd-width strokes can sit on
    // half-pixel centers without losing symmetry at fractional Windows scales.
    let w = (rect.right - rect.left) * 2;
    let h = (rect.bottom - rect.top) * 2;
    if w <= 0 || h <= 0 { return true; }
    with_dib(dc, w, h, |mask| {
        mask.pixels().fill(0);
        mask.draw(|memory| draw_icon(memory, RECT { left: 0, top: 0, right: w, bottom: h }, 2.0));
        let mask = mask.pixels();
        let (dx, dy) = badge_offset(mask, w, h);
        let alpha = |x: i32, y: i32| {
            if x < 0 || y < 0 || x >= w || y >= h { return 0; }
            u16::from(mask[usize::try_from(y * w + x).unwrap()].to_le_bytes()[0])
        };
        paint_dib(dc, rect, |dib, width, height| {
            let cx = width as f32 * 0.5;
            let cy = height as f32 * 0.5;
            let radius = cx.min(cy) - 0.5;
            let pixels = dib.pixels();
            let stride = usize::try_from(width).unwrap();
            for (y, row) in (0..height).zip(pixels.chunks_exact_mut(stride)) {
                let py = y as f32 + 0.5;
                for (x, pixel) in (0..width).zip(row) {
                    let px = x as f32 + 0.5;
                    let (sx, sy) = (2 * x + dx, 2 * y + dy);
                    let coverage = alpha(sx, sy) + alpha(sx + 1, sy)
                        + alpha(sx, sy + 1) + alpha(sx + 1, sy + 1);
                    let glyph_a = f32::from(coverage) / (4.0 * 255.0);
                    let d = (px - cx).hypot(py - cy) - radius;
                    let fill_cov = (0.5 - d).clamp(0.0, 1.0);
                    let inner_cov = (0.5 - (d + 1.0)).clamp(0.0, 1.0);
                    let ring_cov = (fill_cov - inner_cov).clamp(0.0, 1.0);
                    let mut dst = surface;
                    if fill_cov > 0.0 {
                        dst = source_over([tint[0], tint[1], tint[2], fill_alpha * fill_cov], dst);
                    }
                    if ring_cov > 0.0 {
                        dst = source_over([tint[0], tint[1], tint[2], ring_alpha * ring_cov], dst);
                    }
                    if glyph_a > 0.0 {
                        dst = source_over([tint[0], tint[1], tint[2], glyph_a], dst);
                    }
                    *pixel = u32::from_le_bytes(encode_bgra(dst));
                }
            }
        })
    })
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
    paint_dib(dc, rect, |dib, width, height| {
        fill_card_pixels(dib.pixels(), width, height, radius, stroke, fill, border, surface);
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
    paint_dib(dc, rect, |dib, _, _| dib.pixels().fill(pixel))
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
        ok &= paint_dib(dc, band, |dib, bw, bh| {
            let pixels = dib.pixels();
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
                    pixels[ly * bw as usize + lx] = u32::from_le_bytes(encode_bgra(dst));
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
    paint_dib(dc, rect, |dib, width, height| {
        dib.pixels().fill(0);
        dib.draw(|memory| draw_icon(memory, RECT { left: 0, top: 0, right: width, bottom: height }));
        let pixels = dib.pixels();
        for y in 0..height as usize {
            let py = (rect.top + y as i32) as f32 + 0.5;
            let t = (py - frame.top as f32) / frame_h;
            let rim = sample_gradient(border, t);
            for x in 0..width as usize {
                let idx = y * width as usize + x;
                let [b, g, r, _] = pixels[idx].to_le_bytes();
                let mask_a = f32::from(b.max(g).max(r)) / 255.0;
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
                pixels[idx] = u32::from_le_bytes(encode_bgra(dst));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_region_matches_the_painted_corners() {
        let (width, height) = (49u16, 32u16);
        let frame = RECT {
            left: 0,
            top: 0,
            right: i32::from(width),
            bottom: i32::from(height),
        };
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

    #[test]
    fn icon_badge_paints_antialiased_circle_with_transparent_corners() {
        let mut pixels = Vec::new();
        let size = 24;
        assert!(with_dib(null_mut(), size, size, |dib| {
            dib.pixels().fill(0);
            let rect = RECT { left: 0, top: 0, right: size, bottom: size };
            assert!(paint_icon_badge(dib.dc, rect, 0x4f_b3_f6, true, [0.0; 4], |dc, local, _| {
                let brush = unsafe { CreateSolidBrush(0x00ff_ffff) };
                let inner = RECT {
                    left: local.right / 2 - 2,
                    top: local.bottom / 2 - 2,
                    right: local.right / 2 + 2,
                    bottom: local.bottom / 2 + 2,
                };
                unsafe {
                    FillRect(dc, &inner, brush);
                    DeleteObject(brush);
                }
            }));
            pixels = dib.pixels().to_vec();
            true
        }));
        // Outer corner outside circle remains transparent over live backdrop.
        assert_eq!(pixels[0], 0);
        // Interior ring/fill has partial alpha; center glyph is fully opaque.
        let fill_px = pixels[(4 * size + size / 2) as usize].to_le_bytes();
        assert!(fill_px[3] > 10 && fill_px[3] < 120);
        let center_px = pixels[((size / 2) * size + size / 2) as usize].to_le_bytes();
        assert_eq!(center_px[3], 255);
    }

    #[test]
    fn mask_preserves_dark_and_light_ink_and_transparent_background() {
        assert!(with_dib(null_mut(), 2, 1, |dib| {
            let bounds = RECT { right: 2, bottom: 1, ..RECT::default() };
            for rgb in [0x123456, 0xabcdef] {
                let ok = paint_mask(dib.dc, bounds, rgb, [0.0; 4], |target, local, ink| unsafe {
                    let brush = CreateSolidBrush(ink);
                    FillRect(target, &RECT { right: 1, ..local }, brush);
                    DeleteObject(brush);
                });
                unsafe { GdiFlush(); }
                assert!(ok);
                assert_eq!(dib.pixels(), &[0xff00_0000 | rgb, 0]);
            }
            true
        }));
    }

    #[test]
    fn notes_veil_keeps_ink_opaque_and_edges_premultiplied() {
        assert!(with_dib(null_mut(), 3, 1, |dib| {
            let bounds = RECT { right: 3, bottom: 1, ..RECT::default() };
            for (matte, edge, ink) in [(0x0020_2020, 0x0040_4040, 0x00ff_ffff), (0x00ff_ffff, 0x00df_dfdf, 0)] {
                let surface = opaque_surface(matte).map(|channel| channel * 0.5);
                assert!(paint_notes_control(dib.dc, bounds, matte, surface, |dc, _| unsafe {
                    for (left, color) in [(0, matte), (1, edge), (2, ink)] {
                        let brush = CreateSolidBrush(color);
                        let rect = RECT { left, right: left + 1, ..bounds };
                        FillRect(dc, &raw const rect, brush);
                        DeleteObject(brush);
                    }
                }));
                unsafe { GdiFlush(); }
                let pixels = dib.pixels();
                assert_eq!(pixels[0].to_le_bytes(), encode_bgra(surface));
                let [b, g, r, a] = pixels[1].to_le_bytes();
                assert!(a > 128 && a < 255 && b.max(g).max(r) <= a);
                assert_eq!(pixels[2], ink | 0xff00_0000);
            }
            true
        }));
    }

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
