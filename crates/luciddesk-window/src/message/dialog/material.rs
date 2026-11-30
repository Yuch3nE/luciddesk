use luciddesk_core::BackdropKind;
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::Controls::MARGINS,
};

pub(super) fn system_backdrop(kind: BackdropKind) -> DWM_SYSTEMBACKDROP_TYPE {
    match kind {
        BackdropKind::Acrylic => DWMSBT_TRANSIENTWINDOW,
        BackdropKind::Mica => DWMSBT_MAINWINDOW,
        BackdropKind::MicaAlt => DWMSBT_TABBEDWINDOW,
        BackdropKind::Solid | BackdropKind::Translucent => DWMSBT_NONE,
    }
}

pub(super) fn enable(hwnd: HWND, kind: BackdropKind) -> bool {
    let kind = system_backdrop(kind);
    if kind == DWMSBT_NONE {
        return false;
    }
    let set_kind = |kind: i32| unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&raw const kind).cast(),
            size_of::<i32>() as u32,
        )
    };
    if set_kind(kind) < 0 {
        return false;
    }
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    if unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) } < 0 {
        set_kind(DWMSBT_NONE);
        return false;
    }
    true
}

/// Draw GDI text or an icon into a premultiplied mask so DWM keeps the material
/// visible between glyphs. Uses dark-on-white or light-on-black mask polarity
/// matching `rgb` so ClearType applies the right contrast gamma for both themes.
pub(super) fn paint_mask(dc: HDC, rect: RECT, rgb: u32, draw: impl FnOnce(HDC, RECT, u32)) -> bool {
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
            let alpha = if dark_ink { 255 - luma } else { luma };
            let premultiply =
                |component| ((u16::from(component) * u16::from(alpha) + 127) / 255) as u8;
            pixel.copy_from_slice(&[
                premultiply(blue),
                premultiply(green),
                premultiply(red),
                alpha,
            ]);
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

/// Fill an opaque solid rectangle with `alpha = 255` so DWM glass does not
/// additively blend the backdrop through GDI-filled solid regions (such as the footer).
pub(super) fn fill_opaque(dc: HDC, rect: RECT, rgb: u32) -> bool {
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
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(memory);
            return false;
        }
        let previous = SelectObject(memory, bitmap);
        let [blue, green, red, _] = rgb.to_le_bytes();
        let pixel = u32::from_le_bytes([blue, green, red, 255]);
        std::slice::from_raw_parts_mut(bits.cast::<u32>(), width as usize * height as usize)
            .fill(pixel);
        let painted = BitBlt(
            dc,
            rect.left,
            rect.top,
            width,
            height,
            memory,
            0,
            0,
            SRCCOPY,
        ) != 0;
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        DeleteDC(memory);
        painted
    }
}

/// Paint an antialiased rounded icon badge with a centered glyph into one 32-bit
/// premultiplied DIB so it renders crisply on both DWM Mica/Acrylic and solid surfaces.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_badge(
    dc: HDC,
    rect: RECT,
    radius: f32,
    stroke: f32,
    fill: [f32; 4],
    border: [f32; 4],
    icon_rgb: u32,
    backdrop_rgb: Option<u32>,
    draw_icon: impl FnOnce(HDC, RECT),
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
        std::ptr::write_bytes(bits.cast::<u8>(), 0, length);
        draw_icon(
            memory,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
        );
        GdiFlush();
        let [ib, ig, ir, _] = icon_rgb.to_le_bytes();
        let icon = [f32::from(ir) / 255.0, f32::from(ig) / 255.0, f32::from(ib) / 255.0];
        let bg = backdrop_rgb.map(|rgb| {
            let [b, g, r, _] = rgb.to_le_bytes();
            [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0]
        });
        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.5;
        let r = radius.min(cx).min(cy);
        let hx = cx - r;
        let hy = cy - r;
        let over = |src: [f32; 4], dst: [f32; 4]| -> [f32; 4] {
            let inv = 1.0 - src[3];
            [
                src[0] * src[3] + dst[0] * inv,
                src[1] * src[3] + dst[1] * inv,
                src[2] * src[3] + dst[2] * inv,
                src[3] + dst[3] * inv,
            ]
        };
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), length);
        for y in 0..height as usize {
            let py = y as f32 + 0.5;
            let qy = (py - cy).abs() - hy;
            for x in 0..width as usize {
                let idx = (y * width as usize + x) * 4;
                let mask_a = f32::from(*pixels[idx..idx + 3].iter().max().unwrap()) / 255.0;
                let px = x as f32 + 0.5;
                let qx = (px - cx).abs() - hx;
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                let fill_cov = (0.5 - d).clamp(0.0, 1.0);
                let border_cov = fill_cov * (d + stroke + 0.5).clamp(0.0, 1.0);
                let mut dst = bg.map_or([0.0; 4], |[r, g, b]| [r, g, b, 1.0]);
                if fill_cov > 0.0 {
                    dst = over([fill[0], fill[1], fill[2], fill[3] * fill_cov], dst);
                }
                if border_cov > 0.0 {
                    dst = over([border[0], border[1], border[2], border[3] * border_cov], dst);
                }
                if mask_a > 0.0 {
                    dst = over([icon[0], icon[1], icon[2], mask_a], dst);
                }
                pixels[idx..idx + 4].copy_from_slice(&[
                    to_u8(dst[2]),
                    to_u8(dst[1]),
                    to_u8(dst[0]),
                    to_u8(dst[3]),
                ]);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_backdrop_matches_the_settings_material_kind() {
        assert_eq!(
            system_backdrop(BackdropKind::Acrylic),
            DWMSBT_TRANSIENTWINDOW
        );
        assert_eq!(system_backdrop(BackdropKind::Mica), DWMSBT_MAINWINDOW);
        assert_eq!(system_backdrop(BackdropKind::MicaAlt), DWMSBT_TABBEDWINDOW);
        assert_eq!(system_backdrop(BackdropKind::Solid), DWMSBT_NONE);
    }
}
