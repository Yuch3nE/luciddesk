//! Shared DirectWrite layout for labels, selection geometry and drag previews.
use super::{assets::Pixels, canvas};
use hashlink::LruCache;
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::{Duration, Instant},
};
use windows::canvas::{ColorF, TextAlignment, TextFormat, TextLayout, WordWrapping};
use windows::core::Result;

const LAYOUT_LIMIT: usize = 1024;
const WARM_LAYOUTS: usize = 256;
const PRESSURE_LAYOUTS: usize = 64;
const COLD_AFTER: Duration = Duration::from_secs(120);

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
    last_used: Instant,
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

pub(super) fn trim(now: Instant, pressure: bool) -> usize {
    let keep = if pressure { PRESSURE_LAYOUTS } else { WARM_LAYOUTS };
    let mut retired = Vec::new();
    CACHE.with(|slot| {
        let Ok(mut cache) = slot.try_borrow_mut() else {
            return;
        };
        // Hits move to the back. Stop at the first warm layout.
        while cache.len() > keep && let Some((_, oldest)) = cache.iter().next() {
            if !pressure && now.saturating_duration_since(oldest.last_used) < COLD_AFTER {
                break;
            }
            let Some((_, entry)) = cache.remove_lru() else { break; };
            retired.push(entry.prepared.layout);
        }
    });
    // Release DirectWrite objects outside the TLS borrow.
    retired.len()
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
    let format = TextFormat::new(family, size)?
        .with_alignment(TextAlignment::Center)
        .with_word_wrapping(WordWrapping::Wrap);
    canvas::ellipsis(&format)?;
    let probe = TextLayout::new("A", &format, 1000.0, 1000.0)?;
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
            .get_mut(&key)
            .filter(|v| {
                v.metrics == metrics && v.family.as_ref() == family && v.text.as_ref() == text
            })
            .map(|v| {
                v.last_used = Instant::now();
                v.prepared.clone()
            })
    }) {
        return Ok(hit);
    }
    let style = label_format(family, size)?;
    let scale = dpi.max(48) as f32 / 96.0;
    let max_height = style.line_height * lines as f32;
    let layout = TextLayout::new(
        text,
        &style.format,
        (width as f32 / scale - 4.0).max(1.0),
        max_height,
    )?;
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
                last_used: Instant::now(),
                family: style.family,
                text: text.into(),
                metrics,
                prepared: prepared.clone(),
            },
        );
    });
    Ok(prepared)
}

// Drag images still need pixels, but their glyphs and shadows use the same
// DirectWrite layout and shadow kernel as live panes.
#[cfg(test)]
pub fn raster(text: &str, width: u32, dpi: u32, max_lines: u32) -> Option<Label> {
    raster_scaled(text, width, dpi, max_lines, 1.0, luciddesk_core::TextShadowStyle::default())
}

pub fn raster_scaled(
    text: &str,
    width: u32,
    dpi: u32,
    max_lines: u32,
    font_scale: f32,
    shadow_style: luciddesk_core::TextShadowStyle,
) -> Option<Label> {
    if !(8..=4096).contains(&width) || !(48..=768).contains(&dpi) || !(1..=8).contains(&max_lines) {
        return None;
    }
    let (layout, height) = layout_scaled(text, width, dpi, max_lines, font_scale).ok()?;
    let scale = dpi as f32 / 96.0;
    let padding = (3.0 * scale).ceil() as u32;
    let text_height = height as u32;
    let height = text_height + padding * 2;
    let device = super::native_graphics::gpu_device().ok()?;
    let bitmap = canvas::Offscreen::new(&device, width, height).ok()?;
    let clip = windows::canvas::Rect::from_xywh(
        0.0,
        0.0,
        width as f32 / scale,
        height as f32 / scale,
    );
    canvas::draw(&bitmap.target, scale, |frame| {
        frame.clear(ColorF {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        });
        frame.set_text_shadow(true, 0.6, shadow_style);
        let ink = frame.create_solid_brush(ColorF::WHITE)?;
        frame.layout_with_shadow(&layout, 2.0, padding as f32 / scale, &clip, &ink);
        Ok(())
    })
    .ok()?;
    let data = bitmap.pixels().ok()?;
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
    fn drag_label_shadow_matches_selected_style() {
        use luciddesk_core::TextShadowStyle;
        let width = 96;
        let win = raster_scaled("Design", width, 96, 2, 1.0, TextShadowStyle::Windows).unwrap();
        let soft = raster_scaled("Design", width, 96, 2, 1.0, TextShadowStyle::Soft).unwrap();
        assert_ne!(win.pixels.data, soft.pixels.data);
        for label in [&win, &soft] {
            let pixels = label.pixels.data.as_chunks::<4>().0;
            // Pure shadow pixels exist (dark rgb with positive alpha).
            assert!(pixels.iter().any(|p| p[0] == 0 && p[3] > 0));
            // Premultiplied BGRA invariant holds everywhere.
            assert!(pixels.iter().all(|p| p[0] <= p[3] && p[0] == p[1] && p[1] == p[2]));
        }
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
    fn idle_and_pressure_trimming_keep_the_most_recent_layouts() {
        let _sta = crate::pane::test_support::apartment();
        super::clear_thread_cache();
        let layout = |i| {
            super::layout_scaled(&format!("Warm {i}"), 88, 96, 2, 1.0)
                .unwrap()
                .0
        };
        let hot = layout(0);
        for i in 1..=super::WARM_LAYOUTS {
            layout(i);
        }
        let now = super::Instant::now();
        assert_eq!(super::trim(now, false), 0);
        assert_eq!(layout(0).raw(), hot.raw());
        assert_eq!(super::trim(now + super::COLD_AFTER, false), 1);
        assert_eq!(layout(0).raw(), hot.raw());
        assert_eq!(
            super::trim(now, true),
            super::WARM_LAYOUTS - super::PRESSURE_LAYOUTS
        );
        assert_eq!(layout(0).raw(), hot.raw());
        super::clear_thread_cache();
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
    #[test]
    fn free_hit_only_measures_labels_under_the_pointer() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut m = crate::pane::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        m.fixed_grid = true;
        m.free_layout = true;
        for (i, item) in m.items.iter_mut().enumerate() {
            item.details.free_position = Some(luciddesk_core::PointDip::new(0.0, i as f32 * 200.0));
        }
        let g = m.grid(400.0, 300.0);
        super::clear_thread_cache();
        assert_eq!(m.hit(g, 240.0, g.content_top + 22.0, 1.5), None);
        assert_eq!(CACHE.with_borrow(super::LruCache::len), 0);
        assert_eq!(m.hit(g, 54.0, g.content_top + 22.0, 1.5), Some(0));
        assert_eq!(CACHE.with_borrow(super::LruCache::len), 1);
    }
}
