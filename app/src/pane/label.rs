//! Shared DirectWrite layout for labels, selection geometry and drag previews.
use super::{assets::Pixels, canvas, native_graphics::canvas_result};
use hashlink::LruCache;
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};
use windows::canvas::{ColorF, TextAlignment, TextFormat, TextLayout, WordWrapping};
use windows::core::Result;

const LAYOUT_LIMIT: usize = 1024;

pub struct Label {
    pub pixels: Pixels,
    #[cfg(test)]
    pub text_height: u32,
    pub padding: u32,
}

#[derive(Clone)]
struct LabelFormat {
    family: Rc<str>,
    size_bits: u32,
    format: TextFormat,
    line_height: f32,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Metrics {
    width: u32,
    dpi: u32,
    lines: u32,
    size_bits: u32,
}

struct CachedLayout {
    family: Rc<str>,
    text: Box<str>,
    metrics: Metrics,
    prepared: PreparedLabel,
}

thread_local! {
    static CACHE: RefCell<LruCache<u64, CachedLayout>> = RefCell::new(LruCache::new(LAYOUT_LIMIT));
    static FORMAT: RefCell<Option<LabelFormat>> = const { RefCell::new(None) };
}

pub(super) fn clear_thread_cache() {
    CACHE.replace(LruCache::new(LAYOUT_LIMIT));
    FORMAT.take();
}

// Layouts in different panes can share a font. Keep DirectWrite calls outside
// the cache borrow and allocate the family name once per format.
fn label_format(family: &str, size: f32) -> Result<LabelFormat> {
    let size_bits = size.to_bits();
    if let Some(hit) = FORMAT.with_borrow(|slot| {
        slot.as_ref()
            .filter(|f| f.size_bits == size_bits && f.family.as_ref() == family)
            .cloned()
    }) {
        return Ok(hit);
    }
    let format = canvas_result(TextFormat::new(family, size))?
        .with_alignment(TextAlignment::Center)
        .with_word_wrapping(WordWrapping::Wrap);
    canvas::ellipsis(&format)?;
    let probe = canvas_result(TextLayout::new("A", &format, 1000.0, 1000.0))?;
    let current = LabelFormat {
        family: Rc::from(family),
        size_bits,
        format,
        line_height: probe.metrics().height,
    };
    FORMAT.replace(Some(current.clone()));
    Ok(current)
}

#[derive(Clone)]
pub(super) struct PreparedLabel {
    pub(super) layout: TextLayout,
    pub(super) clip_size: (f32, f32),
    pub(super) text_bounds: [f32; 4],
    pub(super) height: f32,
}

pub fn layout_scaled(
    text: &str,
    width: u32,
    dpi: u32,
    lines: u32,
    font_scale: f32,
) -> Result<(TextLayout, f32)> {
    let prepared = super::assets::with_font(|family, size| {
        layout_with_font(text, width, dpi, lines, font_scale, family, size)
    })?;
    Ok((prepared.layout, prepared.height))
}

pub(super) fn layout_with_font(
    text: &str,
    width: u32,
    dpi: u32,
    lines: u32,
    font_scale: f32,
    family: &str,
    size: f32,
) -> Result<PreparedLabel> {
    let size = size * font_scale;
    let metrics = Metrics {
        width,
        dpi,
        lines,
        size_bits: size.to_bits(),
    };
    let mut hash = DefaultHasher::new();
    (family, text, metrics).hash(&mut hash);
    let key = hash.finish();
    // A digest alone must never select the wrong label or font.
    if let Some(hit) = CACHE.with_borrow_mut(|cache| {
        cache
            .get(&key)
            .filter(|v| {
                v.metrics == metrics && v.family.as_ref() == family && v.text.as_ref() == text
            })
            .map(|v| v.prepared.clone())
    }) {
        return Ok(hit);
    }
    let style = label_format(family, size)?;
    let scale = dpi.max(48) as f32 / 96.0;
    let max_height = style.line_height * lines as f32;
    let layout = canvas_result(TextLayout::new(
        text,
        &style.format,
        (width as f32 / scale - 4.0).max(1.0),
        max_height,
    ))?;
    let bounds = layout.metrics();
    let height = bounds.height.min(max_height);
    let prepared = PreparedLabel {
        layout,
        clip_size: (bounds.layout_width, bounds.layout_height),
        text_bounds: [
            bounds.left,
            bounds.top,
            bounds.width.min(bounds.layout_width),
            height,
        ],
        height: (height * scale).ceil(),
    };
    CACHE.with_borrow_mut(|cache| {
        cache.insert(
            key,
            CachedLayout {
                family: style.family,
                text: text.into(),
                metrics,
                prepared: prepared.clone(),
            },
        );
    });
    Ok(prepared)
}

// Drag images still need pixels, but their glyphs use the same DirectWrite
// layout as live panes. Transparent drag bitmaps always use grayscale.
#[cfg(test)]
pub fn raster(text: &str, width: u32, dpi: u32, max_lines: u32) -> Option<Label> {
    raster_scaled(text, width, dpi, max_lines, 1.0)
}

pub fn raster_scaled(
    text: &str,
    width: u32,
    dpi: u32,
    max_lines: u32,
    font_scale: f32,
) -> Option<Label> {
    if !(8..=4096).contains(&width) || !(48..=768).contains(&dpi) || !(1..=8).contains(&max_lines) {
        return None;
    }
    let (layout, height) = layout_scaled(text, width, dpi, max_lines, font_scale).ok()?;
    let scale = dpi as f32 / 96.0;
    let padding = (2.0 * scale).ceil() as u32;
    let text_height = height as u32;
    let height = text_height + padding * 2;
    let device = super::native_graphics::gpu_device().ok()?;
    let bitmap = canvas::Offscreen::new(&device, width, height).ok()?;
    canvas::draw(&bitmap.target, scale, |frame| {
        frame.clear(ColorF {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        });
        let ink = canvas_result(frame.create_solid_brush(ColorF::WHITE))?;
        frame.clipped_layout(&layout, 2.0, padding as f32 / scale, &ink);
        frame.finish()
    })
    .ok()?;
    let mut data = bitmap.pixels().ok()?;
    compose_shadow(
        data.as_chunks_mut::<4>().0,
        width as usize,
        padding as usize,
    );
    Some(Label {
        pixels: Pixels {
            width,
            height,
            data,
        },
        #[cfg(test)]
        text_height,
        padding,
    })
}

// Blur only the coverage. A zero border keeps the nine samples in bounds,
// including corners. Both buffers are reused across all passes.
fn compose_shadow(pixels: &mut [[u8; 4]], width: usize, radius: usize) {
    let height = pixels.len() / width;
    let stride = width + 2;
    let mut shadow = vec![0.0; (height + 2) * stride];
    let mut scratch = vec![0.0; shadow.len()];
    for (row, output) in pixels
        .chunks_exact(width)
        .zip(shadow.chunks_exact_mut(stride).skip(1))
    {
        for (p, a) in row.iter().zip(&mut output[1..]) {
            *a = f32::from(p[3]);
        }
    }
    for _ in 0..radius {
        for y in 1..=height {
            let start = y * stride;
            let above = &shadow[start - stride..start];
            let center = &shadow[start..start + stride];
            let below = &shadow[start + stride..start + 2 * stride];
            let output = &mut scratch[start..start + stride];
            for x in 1..=width {
                output[x] = (center[x] * 4.0
                    + center[x - 1] * 2.0
                    + center[x + 1] * 2.0
                    + above[x] * 2.0
                    + below[x] * 2.0
                    + above[x - 1]
                    + above[x + 1]
                    + below[x - 1]
                    + below[x + 1])
                    / 16.0;
            }
        }
        std::mem::swap(&mut shadow, &mut scratch);
    }

    // Preserve white glyph coverage, adding the faint black halo behind it.
    for (row, blurred) in pixels
        .chunks_exact_mut(width)
        .zip(shadow.chunks_exact(stride).skip(1))
    {
        for (p, &shade) in row.iter_mut().zip(&blurred[1..]) {
            let coverage = p[3];
            let ink = f32::from(coverage);
            let alpha = ink + shade * 0.4 * (1.0 - ink / 255.0);
            *p = [coverage, coverage, coverage, alpha.round() as u8];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_font_wraps_at_each_dpi_without_an_opaque_background() {
        for dpi in [96, 144, 192] {
            let width = 75 * dpi / 96;
            let single = raster("同花顺", width, dpi, 2).expect("system icon font");
            let wrapped = raster("桌面图标文字换行测试", width, dpi, 2).expect("wrapped label");
            assert!(wrapped.text_height > single.text_height);
            // DirectWrite retains fractional line heights; rounding two lines
            // together may differ by one pixel from twice a rounded line.
            assert!(wrapped.text_height.abs_diff(single.text_height * 2) <= 1);
            for label in [single, wrapped] {
                assert_eq!(
                    label.pixels.data.len(),
                    (width * label.pixels.height * 4) as usize
                );
                let pixels = label.pixels.data.as_chunks::<4>().0;
                assert!(pixels.iter().any(|p| p[3] == 0));
                assert!(pixels.iter().any(|p| p[0] > 200));
                assert!(
                    pixels
                        .iter()
                        .all(|p| p[0] <= p[3] && p[0] == p[1] && p[1] == p[2])
                );
            }
        }
    }

    #[test]
    fn soft_shadow_preserves_glyph_alpha_and_centered_edges() {
        let mut pixels = [[0; 4]; 81];
        pixels[40][3] = 255;
        compose_shadow(&mut pixels, 9, 2);
        for y in 0..9 {
            for x in 0..9 {
                let at = y * 9 + x;
                let p = pixels[at];
                assert_eq!(p[0], if at == 40 { 255 } else { 0 });
                assert_eq!(p[3], pixels[(8 - y) * 9 + x][3]);
                assert_eq!(p[3], pixels[y * 9 + 8 - x][3]);
                if at != 40 {
                    assert!(p[3] <= 102);
                }
            }
        }
        assert_eq!(pixels[40], [255; 4]);
        assert_eq!(pixels[0], [0; 4]);
        assert!(pixels.iter().any(|p| p[0] == 0 && p[3] > 0));
        assert!(pixels.iter().all(|p| p[0] <= p[3]));
    }

    #[test]
    fn drag_shadow_does_not_wrap_at_row_boundaries() {
        let mut pixels = [[0; 4]; 12];
        pixels[3][3] = 255;
        compose_shadow(&mut pixels, 4, 1);
        assert_eq!(
            pixels.map(|p| p[3]),
            [0, 0, 13, 255, 0, 0, 6, 13, 0, 0, 0, 0]
        );
    }
}

// Measurement is cached separately from GPU uploads; resizing/hit testing never
// repeatedly rasterizes labels. The same wrapping routine supplies paint metrics.
pub fn scaled_content_height(text: &str, width: u32, dpi: u32, font_scale: f32) -> f32 {
    layout_scaled(text, width, dpi, 2, font_scale)
        .map_or(16.0 * font_scale * dpi as f32 / 96.0, |(_, height)| height)
}

#[cfg(test)]
mod cache_tests {
    use super::{CACHE, LAYOUT_LIMIT};

    #[test]
    fn shutdown_releases_cached_formats_and_layouts() {
        let _sta = crate::pane::test_support::apartment();
        let first = super::layout_scaled("Release", 80, 96, 2, 1.0).unwrap().0;
        let family = super::FORMAT
            .with_borrow(|slot| std::rc::Rc::downgrade(&slot.as_ref().unwrap().family));
        super::clear_thread_cache();
        assert!(family.upgrade().is_none());
        let next = super::layout_scaled("Release", 80, 96, 2, 1.0).unwrap().0;
        assert_ne!(first.raw(), next.raw());
    }

    #[test]
    fn layout_cache_reuses_identical_inputs_and_separates_every_metric() {
        let _sta = crate::pane::test_support::apartment();
        let layout = |text, width, dpi, lines, scale, family, size| {
            super::layout_with_font(text, width, dpi, lines, scale, family, size)
                .unwrap()
                .layout
        };
        let first = layout("Cache 测试", 88, 96, 2, 1.0, "Segoe UI", 12.0);
        let again = layout("Cache 测试", 88, 96, 2, 1.0, "Segoe UI", 12.0);
        assert_eq!(first.raw(), again.raw());
        for changed in [
            layout("Different", 88, 96, 2, 1.0, "Segoe UI", 12.0),
            layout("Cache 测试", 89, 96, 2, 1.0, "Segoe UI", 12.0),
            layout("Cache 测试", 88, 120, 2, 1.0, "Segoe UI", 12.0),
            layout("Cache 测试", 88, 96, 3, 1.0, "Segoe UI", 12.0),
            layout("Cache 测试", 88, 96, 2, 1.25, "Segoe UI", 12.0),
            layout("Cache 测试", 88, 96, 2, 1.0, "Arial", 12.0),
            layout("Cache 测试", 88, 96, 2, 1.0, "Segoe UI", 13.0),
        ] {
            assert_ne!(first.raw(), changed.raw());
        }
        assert_eq!(
            first.raw(),
            layout("Cache 测试", 88, 96, 2, 1.0, "Segoe UI", 12.0).raw()
        );
    }

    #[test]
    fn capacity_updates_preserve_hot_entries_and_evict_only_the_oldest() {
        let _sta = crate::pane::test_support::apartment();
        super::clear_thread_cache();
        let layout = |i| {
            super::layout_scaled(&format!("Item {i}"), 88, 96, 2, 1.0)
                .unwrap()
                .0
        };
        let hot = layout(0);
        let oldest = layout(1);
        for i in 2..LAYOUT_LIMIT {
            layout(i);
        }
        assert_eq!(layout(0).raw(), hot.raw());
        layout(LAYOUT_LIMIT);
        assert_eq!(CACHE.with_borrow(super::LruCache::len), LAYOUT_LIMIT);
        assert_eq!(layout(0).raw(), hot.raw());
        assert_ne!(layout(1).raw(), oldest.raw());
        super::clear_thread_cache();
    }
}
