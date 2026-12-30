//! A nonactivating, per-pixel-alpha overlay follows the pointer across windows.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::wildcard_imports
)]
use crate::pane::assets::Pixels;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

pub struct DragImage {
    hwnd: HWND,
    hotspot: POINT,
}

// The grid centers in an integer pixel buffer, while the list snaps its DIP
// origin. Use the same rounding for the base image and the Shell overlay.
fn icon_bounds(
    image: &Pixels, grid: crate::pane::layout::Grid, scale: f32, list: bool,
) -> (u32, u32, u32, u32) {
    let (w, h) = image.icon_dimensions(grid.icon_size * scale);
    let (x, y) = if list {
        let (x, y) = grid.icon_origin(true, w as f32 / scale, h as f32 / scale);
        ((x * scale).round() as u32, (y * scale).round() as u32)
    } else {
        let width = (grid.cell_width * scale).round() as u32;
        let y = grid.icon_top() * scale + (grid.icon_size * scale - h as f32) / 2.0;
        (width.saturating_sub(w) / 2, y.round() as u32)
    };
    (x, y, w, h)
}

pub fn add_shortcut_arrow(
    preview: &mut Pixels, image: &Pixels, grid: crate::pane::layout::Grid, scale: f32, list: bool,
) {
    let (x, y, w, h) = icon_bounds(image, grid, scale, list);
    if let Some(badge) = crate::pane::shortcut::pixels(w.min(h)) {
        overlay(preview, &badge, x, y + h - badge.height);
    }
}

/// A list drag preview keeps the icon and name aligned with the source row.
pub fn list_item_pixels(
    image: &Pixels,
    name: &str,
    grid: crate::pane::layout::Grid,
    scale: f32,
    name_left: f32,
    shadow_style: luciddesk_core::TextShadowStyle,
) -> Option<Pixels> {
    use crate::pane::{canvas, native_graphics::gpu_device};
    use windows::canvas::{ColorF, Rect, TextAlignment, TextLayout, WordWrapping};
    let width = (grid.cell_width * scale).round().max(1.0) as u32;
    let height = (grid.cell_height * scale).round().max(1.0) as u32;
    if !fits(width, height) { return None; }
    let device = gpu_device().ok()?;
    let bitmap = canvas::Offscreen::new(&device, width, height).ok()?;
    let format = canvas::label_format(
        &crate::pane::fonts::family(), 12.0, 400,
        TextAlignment::Leading, WordWrapping::NoWrap, None,
    ).ok()?;
    let name_width = (grid.cell_width - name_left - 8.0).max(1.0);
    let layout = TextLayout::new(name, &format, name_width, grid.cell_height).ok()?;
    canvas::draw(&bitmap.target, scale, |frame| {
        frame.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
        if image.width > 0 && image.height > 0 {
            let (x, y, w, h) = icon_bounds(image, grid, scale, true);
            let dip = |px: u32| px as f32 / scale;
            let icon = frame.create_bitmap(&image.data, image.width, image.height)?;
            frame.draw_bitmap(&icon, &Rect::from_xywh(dip(x), dip(y), dip(w), dip(h)), 1.0);
        }
        frame.set_text_shadow(true, 0.6, shadow_style);
        let ink = frame.create_solid_brush(ColorF::WHITE)?;
        let text_rect = Rect::from_xywh(name_left, 0.0, name_width, grid.cell_height);
        frame.clipped_layout_in(&layout, &text_rect, &ink);
        Ok(())
    }).ok()?;
    Some(Pixels { width, height, data: bitmap.pixels().ok()? })
}

/// Keep the drag preview in cell coordinates so dragging by the label does not jump.
pub fn item_pixels(
    image: &Pixels,
    name: &str,
    grid: crate::pane::layout::Grid,
    scale: f32,
    shadow_style: luciddesk_core::TextShadowStyle,
) -> Option<Pixels> {
    if image.width == 0 || image.height == 0 {
        return None;
    }
    let width = (grid.cell_width * scale).round().max(1.0) as u32;
    let label = if grid.icon_only {
        None
    } else {
        Some(crate::pane::label::raster_scaled(
            name,
            width,
            (96.0 * scale).round() as u32,
            2,
            grid.text_scale,
            shadow_style,
        )?)
    };
    let label_y = ((grid.icon_size + crate::pane::layout::LABEL_OFFSET) * scale).round() as u32
        - label.as_ref().map_or(0, |label| label.padding);
    let height = label.as_ref().map_or_else(
        || (grid.cell_height * scale).ceil() as u32,
        |label| label_y + label.pixels.height,
    );
    if !fits(width, height) { return None; }
    let mut data = vec![0; (width * height * 4) as usize];
    let (left, top, iw, ih) = icon_bounds(image, grid, scale, false);
    let icon = resize(image, iw, ih);
    for y in 0..ih {
        let start = (((top + y) * width + left) * 4) as usize;
        let source = (y * iw * 4) as usize;
        data[start..start + (iw * 4) as usize]
            .copy_from_slice(&icon[source..source + (iw * 4) as usize]);
    }
    let mut cell = Pixels { width, height, data };
    if let Some(label) = label {
        overlay(&mut cell, &label.pixels, 0, label_y);
    }
    Some(cell)
}

// Bound both the space between icons and the sum of all rasterized cells.
const MAX_PREVIEW_EDGE: u32 = 4096;
const MAX_PREVIEW_PIXELS: u64 = 2 * 1024 * 1024; // 8 MiB for one BGRA surface

fn fits(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width.max(height) <= MAX_PREVIEW_EDGE
        && u64::from(width) * u64::from(height) <= MAX_PREVIEW_PIXELS
}

pub fn preview_bounds(cells: impl Iterator<Item = (POINT, u32, u32)>) -> Option<(POINT, u32, u32)> {
    let (mut left, mut top) = (i32::MAX, i32::MAX);
    let (mut right, mut bottom) = (i64::MIN, i64::MIN);
    let mut remaining = MAX_PREVIEW_PIXELS;
    let mut bounds = None;
    for (p, width, height) in cells {
        remaining = remaining.checked_sub(u64::from(width) * u64::from(height))?;
        left = left.min(p.x);
        top = top.min(p.y);
        right = right.max(i64::from(p.x) + i64::from(width));
        bottom = bottom.max(i64::from(p.y) + i64::from(height));
        let width = u32::try_from(right - i64::from(left)).ok()?;
        let height = u32::try_from(bottom - i64::from(top)).ok()?;
        if !fits(width, height) { return None; }
        bounds = Some((POINT { x: left, y: top }, width, height));
    }
    bounds
}

/// The compact preview preserves the original cell origin and mouse hotspot.
pub fn add_selection_count(cell: &mut Pixels, count: usize, scale: f32) -> Option<()> {
    use crate::pane::{canvas, native_graphics::gpu_device};
    use windows::canvas::{ColorF, Rect, RoundedRect, TextAlignment, WordWrapping};
    let text = count.to_string();
    let width = ((12.0 + 7.5 * text.len() as f32) * scale).ceil() as u32;
    let width = width.min(cell.width);
    let height = ((20.0 * scale).ceil() as u32).min(cell.height);
    let bitmap = canvas::Offscreen::new(&gpu_device().ok()?, width, height).ok()?;
    let format = canvas::label_format(
        &crate::pane::fonts::family(), 12.0, 600,
        TextAlignment::Center, WordWrapping::NoWrap, None,
    ).ok()?;
    canvas::draw(&bitmap.target, scale, |frame| {
        frame.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
        let bounds = Rect::from_xywh(0.0, 0.0, width as f32 / scale, height as f32 / scale);
        let fill = frame.create_solid_brush(ColorF::new(0.0, 0.38, 0.74, 1.0))?;
        frame.fill_rounded_rect(&RoundedRect::uniform(bounds, 10.0), &fill);
        let ink = frame.create_solid_brush(ColorF::WHITE)?;
        frame.clipped_text(&text, &format, &bounds, &ink);
        Ok(())
    }).ok()?;
    let badge = Pixels { width, height, data: bitmap.pixels().ok()? };
    overlay(cell, &badge, cell.width - width, 0);
    Some(())
}

/// Merge selected cells in client-pixel coordinates, including gaps and rows.
/// The returned origin keeps the pointer anchored to the cell actually grabbed.
pub fn selection_pixels(cells: &[(Pixels, POINT)]) -> Option<(Pixels, POINT)> {
    let (origin, width, height) = preview_bounds(cells.iter().map(|(image, p)| (*p, image.width, image.height)))?;
    let size = usize::try_from(width)
        .ok()?
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let mut data = Vec::new();
    data.try_reserve_exact(size).ok()?;
    data.resize(size, 0);
    let mut selection = Pixels { width, height, data };
    for (image, point) in cells {
        let x = point.x.abs_diff(origin.x);
        let y = point.y.abs_diff(origin.y);
        overlay(&mut selection, image, x, y);
    }
    Some((selection, origin))
}

pub fn overlay(base: &mut Pixels, image: &Pixels, x: u32, y: u32) {
    if x.saturating_add(image.width) > base.width || y.saturating_add(image.height) > base.height {
        return;
    }
    let stride = image.width as usize * 4;
    for row in 0..image.height as usize {
        let source = row * stride;
        let destination = ((y as usize + row) * base.width as usize + x as usize) * 4;
        let src_row = image.data[source..source + stride].as_chunks::<4>().0;
        let dst_row = base.data[destination..destination + stride].as_chunks_mut::<4>().0;
        for (src, dst) in src_row.iter().zip(dst_row) {
            let remaining = 255 - u16::from(src[3]);
            for c in 0..4 {
                dst[c] = (u16::from(src[c]) + (u16::from(dst[c]) * remaining + 127) / 255) as u8;
            }
        }
    }
}

// Interpolate premultiplied BGRA without losing edge alpha.
fn resize(source: &Pixels, width: u32, height: u32) -> Vec<u8> {
    let mut output = vec![0; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let sx = ((x as f32 + 0.5) * source.width as f32 / width as f32 - 0.5)
                .clamp(0.0, (source.width - 1) as f32);
            let sy = ((y as f32 + 0.5) * source.height as f32 / height as f32 - 0.5)
                .clamp(0.0, (source.height - 1) as f32);
            let (x0, y0) = (sx as u32, sy as u32);
            let (x1, y1) = (
                (x0 + 1).min(source.width - 1),
                (y0 + 1).min(source.height - 1),
            );
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            for c in 0..4 {
                let sample =
                    |x, y| f32::from(source.data[((y * source.width + x) * 4 + c) as usize]);
                let top = sample(x0, y0) * (1.0 - fx) + sample(x1, y0) * fx;
                let bottom = sample(x0, y1) * (1.0 - fx) + sample(x1, y1) * fx;
                output[((y * width + x) * 4 + c) as usize] =
                    (top * (1.0 - fy) + bottom * fy).round() as u8;
            }
        }
    }
    output
}

impl DragImage {
    pub fn new(
        owner: HWND,
        pixels: &Pixels,
        point: POINT,
        hotspot: POINT,
    ) -> Option<Self> {
        let (width, height) = (pixels.width, pixels.height);
        if !fits(width, height) || pixels.data.len() != width as usize * height as usize * 4
        {
            return None;
        }
        let size = SIZE { cx: width as i32, cy: height as i32 };
        let data = &pixels.data;
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                size.cx,
                size.cy,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let overlay = Self { hwnd, hotspot };
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.cx,
                    biHeight: -size.cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), bits.cast(), data.len());
            let old = SelectObject(dc, bitmap);
            let destination = POINT {
                x: point.x - hotspot.x,
                y: point.y - hotspot.y,
            };
            let origin = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 210,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                hwnd,
                std::ptr::null_mut(),
                &raw const destination,
                &raw const size,
                dc,
                &raw const origin,
                0,
                &raw const blend,
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            if ok == 0 {
                return None;
            }
            // Present alpha pixels before making the window visible to avoid a black flash.
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(overlay)
        }
    }
    pub fn move_to(&self, point: POINT) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                point.x - self.hotspot.x,
                point.y - self.hotspot.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}
impl Drop for DragImage {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_arrows_keep_transparent_edges_in_drag_previews() {
        let _sta = crate::pane::test_support::apartment();
        crate::pane::shortcut::load_for_test();
        let source = Pixels { width: 1, height: 1, data: vec![40, 80, 120, 255] };
        let shadow = luciddesk_core::TextShadowStyle::Windows;
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for list in [false, true] {
                let size = if list { 20.0 } else { 48.0 };
                let mut grid = crate::pane::layout::Grid::system(400.0, 300.0, size, (89.0, 96.0));
                grid.icon_only = true;
                grid.cell_width = 89.0; // odd spare pixel at 100% and 125%
                let mut cell = if list {
                    list_item_pixels(&source, "", grid, scale, 40.0, shadow)
                } else {
                    item_pixels(&source, "", grid, scale, shadow)
                }.unwrap();
                let mut visible = cell.data.as_chunks::<4>().0.iter().enumerate()
                    .filter_map(|(i, p)| (p[3] != 0).then_some(i as u32));
                let left = visible.next().unwrap() % cell.width;
                let bottom = visible.next_back().unwrap() / cell.width + 1;
                let badge = crate::pane::shortcut::pixels((grid.icon_size * scale).round() as u32).unwrap();
                let mut expected = cell.clone();
                overlay(&mut expected, &badge, left, bottom - badge.height);
                add_shortcut_arrow(&mut cell, &source, grid, scale, list);
                assert!(cell.data == expected.data, "misaligned link on list={list} scale={scale}");
            }
        }
    }

    #[test]
    fn drag_preview_includes_label_at_each_dpi() {
        for scale in [1.0, 1.5, 2.0] {
            {
                let grid = crate::pane::layout::Grid::system(400.0, 300.0, 48.0, (88.0, 96.0));
                for (width, height) in [(16, 16), (32, 16), (16, 32)] {
                    let source = Pixels {
                        width,
                        height,
                        data: [60, 120, 240, 255].repeat((width * height) as usize),
                    };
                    let preview = item_pixels(
                        &source,
                        "微信 Music",
                        grid,
                        scale,
                        luciddesk_core::TextShadowStyle::Windows,
                    )
                    .expect("icon and label preview");
                    let label_start = ((grid.icon_size + crate::pane::layout::LABEL_OFFSET) * scale)
                        .ceil() as u32;
                    assert!(
                        preview.data[(label_start * preview.width * 4) as usize..]
                            .chunks_exact(4)
                            .any(|p| p[0] > 200 && p[1] > 200 && p[2] > 200),
                        "the dragged name must remain visible below the icon"
                    );
                    assert!(
                        preview
                            .data
                            .chunks_exact(4)
                            .any(|p| p == [60, 120, 240, 255])
                    );
                    assert_eq!(&preview.data[..4], &[0, 0, 0, 0]);
                    assert!(
                        preview
                            .data
                            .chunks_exact(4)
                            .all(|p| p[..3].iter().all(|c| *c <= p[3]))
                    );
                }
            }
        }
    }

    #[test]
    fn multi_selection_keeps_cells_gaps_and_pointer_anchor_at_each_dpi() {
        for scale in [1.0, 1.5, 2.0] {
            let grid = crate::pane::layout::Grid::system(400.0, 300.0, 48.0, (88.0, 96.0));
            let icon = |color: [u8; 4]| Pixels {
                width: 16,
                height: 16,
                data: color.repeat(256),
            };
            let style = luciddesk_core::TextShadowStyle::Windows;
            let first = item_pixels(&icon([0, 0, 255, 255]), "First", grid, scale, style).unwrap();
            let second = item_pixels(&icon([0, 255, 0, 255]), "Second", grid, scale, style).unwrap();
            let third = item_pixels(&icon([255, 0, 0, 255]), "Third", grid, scale, style).unwrap();
            let origin = POINT {
                x: (12.0 * scale) as i32,
                y: (-40.0 * scale) as i32,
            };
            let right = POINT {
                x: origin.x + (grid.cell_width * scale * 2.0).round() as i32,
                y: origin.y,
            };
            let below = POINT {
                x: origin.x,
                y: origin.y + (140.0 * scale) as i32,
            };
            let (one, one_origin) = selection_pixels(&[(first.clone(), origin)]).unwrap();
            assert_eq!(one.data, first.data);
            assert_eq!((one_origin.x, one_origin.y), (origin.x, origin.y));
            let (all, all_origin) =
                selection_pixels(&[(first, origin), (second, right), (third, below)]).unwrap();
            assert_eq!((all_origin.x, all_origin.y), (origin.x, origin.y));
            for color in [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255]] {
                assert!(all.data.chunks_exact(4).any(|pixel| pixel == color));
            }
            let gap = ((grid.cell_width * scale * 1.5).round() as u32 * 4) as usize;
            assert_eq!(&all.data[gap..gap + 4], &[0, 0, 0, 0]);
            // Grabbing the right cell keeps its exact offset within the group.
            let grabbed = POINT {
                x: right.x + 15,
                y: right.y + 20,
            };
            let hotspot = POINT {
                x: grabbed.x - all_origin.x,
                y: grabbed.y - all_origin.y,
            };
            assert_eq!(grabbed.x - hotspot.x + right.x - all_origin.x, right.x);
            assert_eq!(grabbed.y - hotspot.y + right.y - all_origin.y, right.y);
            assert!(
                all.data
                    .chunks_exact(4)
                    .all(|p| p[..3].iter().all(|v| *v <= p[3]))
            );
        }
        assert!(selection_pixels(&[]).is_none());
    }

    #[test]
    fn scaling_preserves_transparent_pixels_and_premultiplied_edges() {
        let source = Pixels {
            width: 2,
            height: 1,
            data: vec![0, 0, 0, 0, 60, 120, 240, 255],
        };
        let output = resize(&source, 4, 2);
        assert_eq!(&output[..4], &[0, 0, 0, 0]);
        assert_eq!(&output[12..16], &[60, 120, 240, 255]);
        assert_eq!(&output[4..8], &[15, 30, 60, 64]);
        assert_eq!(&output[..16], &output[16..]);
    }

    #[test]
    fn preview_limits_bound_both_overlapping_cells_and_their_outer_edges() {
        let cell = (POINT::default(), 1024, 1024);
        assert!(preview_bounds([cell; 2].into_iter()).is_some());
        assert!(preview_bounds([cell; 3].into_iter()).is_none());
        assert!(preview_bounds([(POINT::default(), MAX_PREVIEW_EDGE + 1, 1)].into_iter()).is_none());
        let extreme = [i32::MIN, i32::MAX].map(|x| (POINT { x, y: 0 }, 1, 1));
        assert!(preview_bounds(extreme.into_iter()).is_none());
    }

    #[test]
    fn sparse_selection_refuses_an_oversized_bitmap_even_for_two_pixels() {
        let dot = Pixels { width: 1, height: 1, data: vec![255; 4] };
        let cells = [(dot.clone(), POINT::default()), (dot, POINT { x: 2200, y: 2200 })];
        assert!(selection_pixels(&cells).is_none());
    }
}
