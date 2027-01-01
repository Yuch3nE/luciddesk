//! Renderer-owned, bounded scratch resources. No process/thread-global COM cache.
use super::{ColorLayout, c, ink_center_offset};
use crate::control_style::ElevationGradient;
use hashlink::{LinkedHashMap, linked_hash_map::Entry};
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use windows::Win32::Graphics::Direct2D::{
    Common::{D2D_SIZE_U, D2D1_COLOR_F},
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext,
    ID2D1Geometry, ID2D1LinearGradientBrush, ID2D1SolidColorBrush,
};

const BRUSH_LIMIT: usize = 64;
const ICON_LIMIT: usize = 64;
const GRADIENT_LIMIT: usize = 16;
const TEXT_LIMIT: usize = 512;
const STALE_TEXT_FRAMES: u64 = 2;
const SHADOW_LIMIT: usize = 192;
// Physical BGRA pixels grow with the square of the display scale. A count
// limit alone can leave a few large glyph runs occupying tens of MiB.
const SHADOW_BYTES: usize = 8 * 1024 * 1024;
const STALE_SHADOW_FRAMES: u64 = 2;
const MAX_SHADOW_BITMAP_W: u16 = 2048;
const MAX_SHADOW_BITMAP_H: u16 = 512;

struct Icon {
    text: String,
    format: c::TextFormat,
    size: (f32, f32),
    layout: c::TextLayout,
    offset: c::Vector2,
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
struct TextKey {
    format: usize,
    width: u32,
    height: u32,
    text_hash: u64,
    tabular: bool,
}

struct TextEntry {
    text: String,
    // Retain the immutable format to keep its COM identity from being recycled.
    _format: c::TextFormat,
    layout: c::TextLayout,
    color: Option<Rc<ColorLayout>>,
    frame: u64,
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
struct ShadowKey {
    layout: usize,
    max_size: [u32; 2],
    tone: u32,
    opacity: u32,
    style: u8,
}

#[derive(Clone)]
pub(super) struct CachedShadow {
    pub(super) bitmap: ID2D1Bitmap1,
    pub(super) offset_x: f32,
    pub(super) offset_y: f32,
    pub(super) width_dip: f32,
    pub(super) height_dip: f32,
}

struct ShadowEntry {
    // Retain the layout COM object so its raw address cannot be recycled while cached.
    _layout: c::TextLayout,
    shadow: CachedShadow,
    bytes: usize,
    frame: u64,
}

struct ShadowScratch {
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
}

/// A tight, pixel-aligned bounding box for the cached multi-tap shadow.
struct ShadowBounds {
    offset_x: f32,
    offset_y: f32,
    px_w: u16,
    px_h: u16,
}

impl ShadowBounds {
    fn measure(layout: &c::TextLayout, scale: f32) -> Option<Self> {
        let metrics = layout.metrics();
        let fallback = (
            metrics.left,
            metrics.top,
            metrics.left + metrics.width_including_trailing_whitespace,
            metrics.top + metrics.height,
        );
        let (ink_left, ink_top, ink_right, ink_bottom) =
            unsafe { layout.raw().GetOverhangMetrics() }
                .ok()
                .map(|ink| {
                    (
                        -ink.left,
                        -ink.top,
                        metrics.layout_width + ink.right,
                        metrics.layout_height + ink.bottom,
                    )
                })
                .filter(|&(left, top, right, bottom)| right > left && bottom > top)
                .unwrap_or(fallback);
        if ink_right <= ink_left || ink_bottom <= ink_top {
            return None;
        }
        // Align the padded bounds to physical pixels to blit the bitmap 1:1.
        let offset_px_x = ((ink_left - 3.5) * scale).floor();
        let offset_px_y = ((ink_top - 3.5) * scale).floor();
        let end_px_x = ((ink_right + 4.0) * scale).ceil();
        let end_px_y = ((ink_bottom + 4.5) * scale).ceil();
        let offset_x = offset_px_x / scale;
        let offset_y = offset_px_y / scale;
        let width = end_px_x - offset_px_x;
        let height = end_px_y - offset_px_y;
        if !(1.0..=f32::from(MAX_SHADOW_BITMAP_W)).contains(&width)
            || !(1.0..=f32::from(MAX_SHADOW_BITMAP_H)).contains(&height)
        {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Aligned pixel spans are positive integers bounded by the texture limits above."
        )]
        let (px_w, px_h) = (width as u16, height as u16);
        Some(Self {
            offset_x,
            offset_y,
            px_w,
            px_h,
        })
    }
}

impl ShadowScratch {
    fn draw_taps(
        &self,
        layout: &c::TextLayout,
        (origin_x, origin_y): (f32, f32),
        tone: f32,
        opacity: f32,
        style: luciddesk_core::TextShadowStyle,
    ) {
        let weights = super::shadow_weights(opacity, style);
        unsafe {
            // Same-color premultiplied source-over is commutative, so batch by ring
            // (3-4 SetColor calls total instead of 13-16).
            let raw_layout = layout.raw();
            for (ring, &alpha) in weights.iter().enumerate() {
                if alpha <= 0.0 {
                    continue;
                }
                self.brush.SetColor(&D2D1_COLOR_F {
                    r: tone,
                    g: tone,
                    b: tone,
                    a: alpha,
                });
                super::for_each_shadow_tap(origin_x, origin_y, style, |tap_ring, tx, ty| {
                    if tap_ring == ring {
                        self.context.DrawTextLayout(
                            windows_numerics::Vector2::new(tx, ty),
                            raw_layout,
                            &self.brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                });
            }
        }
    }

    fn new(main: &ID2D1DeviceContext) -> Option<Self> {
        unsafe {
            let device = main.GetDevice().ok()?;
            let ctx = device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .ok()?;
            let brush = ctx
                .CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    },
                    None,
                )
                .ok()?;

            Some(Self {
                context: ctx,
                brush,
            })
        }
    }
}

#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct FrameCache {
    context: Option<ID2D1DeviceContext>,
    scale: f32,
    frame: u64,
    brushes: VecDeque<(c::ColorF, Rc<c::Brush>)>,
    icons: VecDeque<Icon>,
    gradients: VecDeque<(ElevationGradient, ID2D1LinearGradientBrush)>,
    rounded_clip: Option<(D2D1_ROUNDED_RECT, ID2D1Geometry)>,
    pub(super) svg: Option<Box<super::svg::Cache>>,
    typography: Option<windows::Win32::Graphics::DirectWrite::IDWriteTypography>,
    text: LinkedHashMap<TextKey, TextEntry>,
    shadow_scratch: Option<ShadowScratch>,
    shadows: LinkedHashMap<ShadowKey, ShadowEntry>,
    shadow_bytes: usize,
    #[cfg(test)]
    creations: (usize, usize),
    #[cfg(test)]
    pub(super) shadow_bakes: usize,
}

impl FrameCache {
    /// Number of retained elevation brushes in this render context.
    #[must_use]
    pub fn gradient_count(&self) -> usize {
        self.gradients.len()
    }
    #[must_use]
    pub fn matches_context(&self, context: &ID2D1DeviceContext) -> bool {
        self.context.as_ref() == Some(context)
    }

    pub fn begin(&mut self, context: &ID2D1DeviceContext, scale: f32) {
        self.frame = self.frame.wrapping_add(1);
        let context_changed = !self.matches_context(context);
        if context_changed {
            self.brushes.clear();
            self.gradients.clear();
            self.shadow_scratch = None;
            self.context = Some(context.clone());
        }
        if context_changed || self.scale.to_bits() != scale.to_bits() {
            self.svg = None;
            self.rounded_clip = None;
            self.icons.clear();
            self.clear_text();
            self.scale = scale;
            return;
        }
        // Hits move to the back, so all stale entries form a prefix.
        if self.text.len() > TEXT_LIMIT / 4 {
            while let Some((_, entry)) = self.text.front()
                && self.frame.wrapping_sub(entry.frame) > STALE_TEXT_FRAMES
            {
                self.text.pop_front();
            }
        }
        if self.shadows.len() > SHADOW_LIMIT / 4 || self.shadow_bytes > SHADOW_BYTES / 4 {
            while let Some((_, entry)) = self.shadows.front()
                && self.frame.wrapping_sub(entry.frame) > STALE_SHADOW_FRAMES
            {
                self.evict_shadow();
            }
        }
    }

    pub fn clear_text(&mut self) {
        self.text.clear();
        self.shadows.clear();
        self.shadow_bytes = 0;
    }

    fn evict_shadow(&mut self) {
        if let Some((_, entry)) = self.shadows.pop_front() {
            self.shadow_bytes -= entry.bytes;
        }
    }

    fn reserve_shadow(&mut self, bytes: usize) -> bool {
        while self.shadows.len() >= SHADOW_LIMIT || self.shadow_bytes + bytes > SHADOW_BYTES {
            // Keep this frame's working set. Subsequent misses can draw the
            // original DirectWrite taps without re-baking every hit next frame.
            if self
                .shadows
                .front()
                .is_none_or(|(_, entry)| entry.frame == self.frame)
            {
                return false;
            }
            self.evict_shadow();
        }
        true
    }

    fn text_entry(
        &mut self,
        text: &str,
        format: &c::TextFormat,
        size: (f32, f32),
        tabular: bool,
    ) -> windows::core::Result<&mut TextEntry> {
        use windows::core::Interface as _;
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let key = TextKey {
            format: format.raw().as_raw() as usize,
            width: size.0.to_bits(),
            height: size.1.to_bits(),
            text_hash: hasher.finish(),
            tabular,
        };
        if self.text.len() >= TEXT_LIMIT && !self.text.contains_key(&key) {
            self.text.pop_front();
        }
        let mut create = || -> windows::core::Result<_> {
            let layout = c::TextLayout::new(text, format, size.0, size.1)?;
            if tabular {
                if self.typography.is_none() {
                    self.typography = super::create_tabular_typography().ok();
                }
                if let Some(typography) = &self.typography {
                    let _ = super::apply_tabular_figures(&layout, typography);
                }
            }
            Ok(TextEntry {
                text: text.into(),
                _format: format.clone(),
                layout,
                color: None,
                frame: self.frame,
            })
        };
        match self.text.entry(key) {
            Entry::Occupied(mut slot) => {
                slot.to_back();
                let cached = slot.into_mut();
                // A hash collision must not reuse another string's layout.
                if cached.text != text {
                    *cached = create()?;
                }
                cached.frame = self.frame;
                Ok(cached)
            }
            Entry::Vacant(slot) => Ok(slot.insert(create()?)),
        }
    }

    /// Retrieve a text layout for the current scale and immutable format.
    ///
    /// # Errors
    /// Returns an error if layout or tabular typography creation fails.
    pub fn text_layout(
        &mut self,
        text: &str,
        format: &c::TextFormat,
        size: (f32, f32),
        tabular: bool,
    ) -> windows::core::Result<c::TextLayout> {
        Ok(self.text_entry(text, format, size, tabular)?.layout.clone())
    }

    /// Retrieve the layout and color glyph spans for a row.
    ///
    /// # Errors
    /// Returns an error if layout or color glyph alignment fails.
    pub fn color_text(
        &mut self,
        text: &str,
        format: &c::TextFormat,
        size: (f32, f32),
    ) -> windows::core::Result<Rc<ColorLayout>> {
        let scale = self.scale;
        let entry = self.text_entry(text, format, size, false)?;
        if let Some(prepared) = &entry.color {
            return Ok(prepared.clone());
        }
        let prepared = Rc::new(ColorLayout::new(text, &entry.layout, scale)?);
        entry.color = Some(prepared.clone());
        Ok(prepared)
    }

    // A panel normally uses one mask until its bounds or corner radius change.
    pub(super) fn rounded_clip(
        &mut self,
        shape: D2D1_ROUNDED_RECT,
        create: impl FnOnce() -> Option<ID2D1Geometry>,
    ) -> Option<ID2D1Geometry> {
        if let Some((key, geometry)) = &self.rounded_clip
            && *key == shape
        {
            return Some(geometry.clone());
        }
        let geometry = create()?;
        self.rounded_clip = Some((shape, geometry.clone()));
        Some(geometry)
    }

    pub(super) fn gradient(
        &mut self,
        context: &ID2D1DeviceContext,
        stops: ElevationGradient,
    ) -> windows::core::Result<ID2D1LinearGradientBrush> {
        if let Some((_, brush)) = self.gradients.iter().find(|(key, _)| *key == stops) {
            return Ok(brush.clone());
        }
        let brush = super::create_elevation_gradient(context, stops)?;
        if self.gradients.len() == GRADIENT_LIMIT {
            self.gradients.pop_front();
        }
        self.gradients.push_back((stops, brush.clone()));
        Ok(brush)
    }

    // Deduplicate solid brushes by color. At capacity, recolor only an idle LRU
    // brush (strong_count == 1) so live brushes in the current pass never change.
    pub(super) fn brush(
        &mut self,
        session: &c::DrawingSession<'_>,
        color: c::ColorF,
    ) -> windows::core::Result<Rc<c::Brush>> {
        if let Some(index) = self
            .brushes
            .iter()
            .rposition(|(cached, _)| *cached == color)
        {
            if index + 1 == self.brushes.len() {
                return Ok(self.brushes[index].1.clone());
            }
            let entry = self.brushes.remove(index).unwrap();
            let brush = entry.1.clone();
            self.brushes.push_back(entry);
            return Ok(brush);
        }
        if self.brushes.len() < BRUSH_LIMIT {
            let brush = Rc::new(session.create_solid_brush(color)?);
            #[cfg(test)]
            {
                self.creations.0 += 1;
            }
            self.brushes.push_back((color, brush.clone()));
            return Ok(brush);
        }
        if let Some(index) = self
            .brushes
            .iter()
            .position(|(_, brush)| Rc::strong_count(brush) == 1)
        {
            let (_, brush) = self.brushes.remove(index).unwrap();
            brush.set_color(color);
            self.brushes.push_back((color, brush.clone()));
            return Ok(brush);
        }
        #[cfg(test)]
        {
            self.creations.0 += 1;
        }
        session.create_solid_brush(color).map(Rc::new)
    }

    // Only immutable icon formats are passed here. Retain the format itself so
    // a released COM pointer cannot be recycled into a false cache hit.
    pub(super) fn icon(
        &mut self,
        text: &str,
        format: &c::TextFormat,
        size: (f32, f32),
    ) -> windows::core::Result<(c::TextLayout, c::Vector2)> {
        let matches = |entry: &Icon| {
            entry.text == text && entry.format.raw() == format.raw() && entry.size == size
        };
        if let Some(index) = self.icons.iter().rposition(matches) {
            if index + 1 == self.icons.len() {
                let entry = &self.icons[index];
                return Ok((entry.layout.clone(), entry.offset));
            }
            let entry = self.icons.remove(index).unwrap();
            let result = (entry.layout.clone(), entry.offset);
            self.icons.push_back(entry);
            return Ok(result);
        }
        let layout = c::TextLayout::new(text, format, size.0, size.1)?;
        let offset = ink_center_offset(layout.raw()).unwrap_or_default();
        #[cfg(test)]
        {
            self.creations.1 += 1;
        }
        if self.icons.len() == ICON_LIMIT {
            self.icons.pop_front();
        }
        self.icons.push_back(Icon {
            text: text.into(),
            format: format.clone(),
            size,
            layout: layout.clone(),
            offset,
        });
        Ok((layout, offset))
    }

    /// Return a cached GPU bitmap containing the pre-rendered multi-tap shadow
    /// for `layout`, baking it once onto an offscreen target on cache miss so
    /// subsequent frames replace 13-16 DirectWrite draws with a single `DrawBitmap`.
    pub(super) fn shadow_bitmap(
        &mut self,
        main: &ID2D1DeviceContext,
        layout: &c::TextLayout,
        (x, y): (f32, f32),
        tone: f32,
        opacity: f32,
        style: luciddesk_core::TextShadowStyle,
    ) -> Option<CachedShadow> {
        use windows::core::Interface as _;
        let scale = self.scale;
        // A fractional destination resamples the bitmap and can shift snapped
        // glyphs. Keep DirectWrite's own positioning for these origins.
        if scale <= 0.0 || (x * scale).fract() != 0.0 || (y * scale).fract() != 0.0 {
            return None;
        }
        // DirectWrite snaps text differently under a world transform, even for
        // a translation. Draw animation frames directly until it is removed.
        let mut transform = windows_numerics::Matrix3x2::default();
        unsafe { main.GetTransform(&raw mut transform) };
        if transform != windows_numerics::Matrix3x2::identity() {
            return None;
        }
        // Header resizing mutates the same DirectWrite layout in place.
        let (width, height) = layout.max_size();
        let key = ShadowKey {
            layout: layout.raw().as_raw() as usize,
            max_size: [width.to_bits(), height.to_bits()],
            tone: tone.to_bits(),
            opacity: opacity.to_bits(),
            style: match style {
                luciddesk_core::TextShadowStyle::Windows => 0,
                luciddesk_core::TextShadowStyle::Soft => 1,
            },
        };
        if let Some(entry) = self.shadows.to_back(&key) {
            entry.frame = self.frame;
            return Some(entry.shadow.clone());
        }

        let ShadowBounds {
            offset_x,
            offset_y,
            px_w,
            px_h,
        } = ShadowBounds::measure(layout, scale)?;
        let bytes = usize::from(px_w) * usize::from(px_h) * 4;
        if !self.reserve_shadow(bytes) {
            return None;
        }
        if self.shadow_scratch.is_none() {
            self.shadow_scratch = ShadowScratch::new(main);
        }
        let scratch = self.shadow_scratch.as_ref()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            dpiX: scale * 96.0,
            dpiY: scale * 96.0,
            ..luciddesk_window::composition::bitmap_properties(D2D1_BITMAP_OPTIONS_TARGET)
        };
        let bitmap = unsafe {
            let bmp = scratch
                .context
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: u32::from(px_w),
                        height: u32::from(px_h),
                    },
                    None,
                    0,
                    &raw const props,
                )
                .ok()?;
            scratch.context.SetDpi(scale * 96.0, scale * 96.0);
            scratch
                .context
                .SetTextAntialiasMode(main.GetTextAntialiasMode());
            scratch.context.SetTarget(&bmp);
            scratch.context.BeginDraw();
            scratch.context.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            scratch.draw_taps(layout, (-offset_x, -offset_y), tone, opacity, style);
            let ended = scratch.context.EndDraw(None, None);
            scratch.context.SetTarget(None);
            ended.ok()?;
            bmp
        };

        #[cfg(test)]
        {
            self.shadow_bakes += 1;
        }
        let shadow = CachedShadow {
            bitmap,
            offset_x,
            offset_y,
            width_dip: f32::from(px_w) / scale,
            height_dip: f32::from(px_h) / scale,
        };
        self.shadow_bytes += bytes;
        self.shadows.insert(
            key,
            ShadowEntry {
                _layout: layout.clone(),
                shadow: shadow.clone(),
                bytes,
                frame: self.frame,
            },
        );
        Some(shadow)
    }
}
