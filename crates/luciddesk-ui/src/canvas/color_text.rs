//! DirectWrite keeps shaping and trimming in a single layout. Only the
//! horizontal spans covering emoji in a mixed, single-line title move.
use super::{DrawPass, c, native_brush};
use windows::{
    Win32::Graphics::{
        Direct2D::{D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE},
        DirectWrite::{
            DWRITE_CLUSTER_METRICS, DWRITE_FACTORY_TYPE_SHARED, DWRITE_HIT_TEST_METRICS,
            DWRITE_LINE_METRICS, DWRITE_LINE_SPACING_METHOD_UNIFORM, DWriteCreateFactory,
            IDWriteFactory,
        },
    },
    core::Result,
};

#[derive(Clone, Copy)]
struct Span {
    left: f32,
    right: f32,
    offset: f32,
}

pub struct ColorLayout {
    layout: c::TextLayout,
    size: (f32, f32),
    spans: Vec<Span>,
}

impl ColorLayout {
    /// Preserve native line baselines while aligning emoji in single-line mixed text.
    ///
    /// # Errors
    /// Returns an error for invalid scale, oversized UTF-16 ranges or failed DirectWrite metrics.
    pub fn new(text: &str, layout: &c::TextLayout, scale: f32) -> Result<Self> {
        if !scale.is_finite() || scale <= 0.0 {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let size = layout.max_size();
        let spans = if text.chars().any(emoji_character) {
            aligned_spans(layout, text, size, scale)?
        } else {
            Vec::new()
        };
        Ok(Self {
            layout: layout.clone(),
            size,
            spans,
        })
    }
}

fn aligned_spans(
    layout: &c::TextLayout,
    text: &str,
    (width, height): (f32, f32),
    scale: f32,
) -> Result<Vec<Span>> {
    let native = layout.raw();
    let wide: Vec<_> = text.encode_utf16().collect();
    let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); wide.len()];
    let mut count = 0;
    unsafe { native.GetClusterMetrics(Some(&mut clusters), &raw mut count)? };
    let mut plain = Vec::with_capacity(wide.len());
    let mut emoji = Vec::new();
    let mut at = 0;
    for cluster in &clusters[..count as usize] {
        let end = at + cluster.length as usize;
        let Some(units) = wide.get(at..end) else {
            return Ok(Vec::new());
        };
        if emoji_cluster(units) {
            emoji.push(at..end);
        } else {
            plain.extend_from_slice(units);
        }
        at = end;
    }
    if emoji.is_empty()
        || plain
            .iter()
            .all(|ch| matches!(*ch, 9 | 10 | 13 | 32 | 0x200d | 0xfe0e | 0xfe0f))
    {
        return Ok(Vec::new());
    }

    // Horizontal clips cannot distinguish two lines at the same x. Keep
    // native baselines when DirectWrite reports more than one line.
    let mut line = [DWRITE_LINE_METRICS::default(); 1];
    let mut lines = 0;
    let result = unsafe { native.GetLineMetrics(Some(&mut line), &raw mut lines) };
    if lines > 1 {
        return Ok(Vec::new());
    }
    result?;

    let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
    let ink_center = |units: &[u16]| -> Result<f32> {
        // Measure both runs with the baseline of the original mixed layout.
        let ink = unsafe {
            let probe = factory.CreateTextLayout(units, native, 1_000_000.0, height)?;
            probe.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                line[0].height,
                line[0].baseline,
            )?;
            probe.GetOverhangMetrics()?
        };
        Ok((height + ink.bottom - ink.top) * 0.5)
    };
    let reference = ink_center(&plain)?;
    let mut spans = Vec::with_capacity(emoji.len());
    for range in emoji {
        let mut hit = [DWRITE_HIT_TEST_METRICS::default(); 2];
        let mut hits = 0;
        unsafe {
            native.HitTestTextRange(
                u32::try_from(range.start).map_err(|_| windows::Win32::Foundation::E_INVALIDARG)?,
                u32::try_from(range.len()).map_err(|_| windows::Win32::Foundation::E_INVALIDARG)?,
                0.0,
                0.0,
                Some(&mut hit),
                &raw mut hits,
            )?;
        }
        let mut visible = hit[..hits as usize]
            .iter()
            .filter(|b| b.isText.as_bool() && b.width > 0.0)
            .peekable();
        if visible.peek().is_none() {
            continue;
        }
        let offset = ((ink_center(&wide[range])? - reference) * scale).round() / scale;
        for bounds in visible {
            let left = bounds.left.clamp(0.0, width);
            let right = (bounds.left + bounds.width).clamp(left, width);
            spans.push(Span {
                left,
                right,
                offset,
            });
        }
    }
    Ok(merge_spans(spans, width))
}

// Bidi text can return clusters in a different order from the visible spans.
// Cover gaps with unshifted text and draw neighboring equal offsets just once.
fn merge_spans(mut emoji: Vec<Span>, width: f32) -> Vec<Span> {
    if emoji.iter().all(|span| span.offset == 0.0) {
        return Vec::new();
    }
    emoji.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut spans: Vec<Span> = Vec::new();
    let mut add = |left, right, offset| {
        if right <= left {
            return;
        }
        if let Some(last) = spans.last_mut()
            && (last.right, last.offset) == (left, offset)
        {
            last.right = right;
        } else {
            spans.push(Span {
                left,
                right,
                offset,
            });
        }
    };
    let mut cursor = 0.0;
    for span in emoji {
        add(cursor, span.left, 0.0);
        add(cursor.max(span.left), span.right, span.offset);
        cursor = cursor.max(span.right);
    }
    add(cursor, width, 0.0);
    spans
}

pub fn emoji_cluster(wide: &[u16]) -> bool {
    !wide.contains(&0xfe0e)
        && char::decode_utf16(wide.iter().copied())
            .filter_map(std::result::Result::ok)
            .any(emoji_character)
}

#[must_use]
pub fn emoji_character(ch: char) -> bool {
    matches!(ch as u32, 0x1f000..=0x1faff | 0x2600..=0x27bf | 0x20e3)
}

impl DrawPass<'_> {
    /// Fade the complete shaped title, including emoji and shadow, only when
    /// the edge reaches its ink. Reuse the same mask brush in either direction.
    pub fn text_edge_fade(
        &self,
        layout: &ColorLayout,
        rect: c::Rect,
        clear: f32,
        opaque: f32,
    ) -> Option<super::OpacityLayer<'_>> {
        use std::mem::ManuallyDrop;
        use windows::Win32::Graphics::Direct2D::{
            Common::D2D_RECT_F, D2D1_LAYER_PARAMETERS1, ID2D1Layer,
        };
        let metrics = layout.layout.metrics();
        let left = (rect.left + metrics.left).max(rect.left);
        let right = (rect.left + metrics.left + metrics.width).min(rect.right);
        if right <= clear.min(opaque) || left >= clear.max(opaque) {
            return None;
        }
        // Once the last fragment fits inside the fade, soften it further so
        // the tail of a single glyph cannot linger as an isolated stroke.
        let remaining = if opaque > clear {
            right - clear
        } else {
            clear - left
        };
        let fraction = (remaining / (opaque - clear).abs()).min(1.0);
        let stops = super::ElevationGradient {
            top: [1.0, 1.0, 1.0, 0.0],
            mid: [1.0, 1.0, 1.0, 0.0],
            bottom: [1.0; 4],
            stop: 0.25,
        };
        let brush = match self.cache {
            Some(cache) => cache.borrow_mut().gradient(self.native, stops),
            None => super::create_elevation_gradient(self.native, stops),
        }
        .ok()?;
        unsafe {
            brush.SetStartPoint(windows_numerics::Vector2::new(clear, rect.top));
            brush.SetEndPoint(windows_numerics::Vector2::new(opaque, rect.top));
        }
        let parameters = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            },
            opacityBrush: ManuallyDrop::new(Some(brush.into())),
            maskTransform: windows_numerics::Matrix3x2 {
                m11: 1.0,
                m22: 1.0,
                ..Default::default()
            },
            opacity: fraction * fraction,
            ..Default::default()
        };
        unsafe {
            self.native
                .PushLayer(&raw const parameters, None::<&ID2D1Layer>);
        };
        ManuallyDrop::into_inner(parameters.opacityBrush);
        Some(super::OpacityLayer(self.native))
    }

    pub fn draw_color_layout(
        &self,
        prepared: &ColorLayout,
        x: f32,
        y: f32,
        brush: &c::Brush,
        color_fonts: bool,
    ) {
        let layout = prepared.layout.raw();
        let brush = native_brush(brush);
        let options = if color_fonts {
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
        } else {
            D2D1_DRAW_TEXT_OPTIONS_NONE
        };
        let draw = |y| {
            self.shadow_layout(&prepared.layout, x, y);
            unsafe {
                self.native.DrawTextLayout(
                    windows_numerics::Vector2::new(x, y),
                    layout,
                    brush,
                    options,
                );
            }
        };
        let (width, height) = prepared.size;
        self.with_clip(&c::Rect::from_xywh(x, y, width, height), || {
            if prepared.spans.is_empty() {
                draw(y);
            } else {
                for &Span {
                    left,
                    right,
                    offset,
                } in &prepared.spans
                {
                    let clip = c::Rect::from_xywh(x + left, y, right - left, height);
                    self.with_clip(&clip, || draw(y - offset));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{ColorLayout, c};

    #[test]
    fn multiline_color_text_keeps_native_line_baselines() {
        let _sta = luciddesk_window::composition::ComApartment::enter();
        let text = "Project 📁\n第二行";
        let format = c::TextFormat::new("Segoe UI", 16.0)
            .unwrap()
            .with_word_wrapping(c::WordWrapping::Wrap);
        let layout = c::TextLayout::new(text, &format, 180.0, 80.0).unwrap();
        assert!(layout.metrics().line_count > 1);
        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(ColorLayout::new(text, &layout, scale).is_err());
        }
        let prepared = ColorLayout::new(text, &layout, 1.5).unwrap();
        assert!(prepared.spans.is_empty());
    }
}
