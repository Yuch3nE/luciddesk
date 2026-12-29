//! Renderer-owned, bounded scratch resources. No process/thread-global COM cache.
use super::{ColorLayout, c, ink_center_offset};
use hashlink::{LinkedHashMap, linked_hash_map::Entry};
use luciddesk_window::control_style::ElevationGradient;
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use windows::Win32::Graphics::Direct2D::{
    Common::{D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT},
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext,
    ID2D1Geometry, ID2D1LinearGradientBrush, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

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
const MAX_SHADOW_BITMAP_W: u32 = 2048;
const MAX_SHADOW_BITMAP_H: u32 = 512;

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

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct FrameCache {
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
    pub(in crate::pane) fn matches_context(&self, context: &ID2D1DeviceContext) -> bool {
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
            if self.shadows.front().is_none_or(|(_, entry)| entry.frame == self.frame) {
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
    ) -> windows_core::Result<&mut TextEntry> {
        use windows_core::Interface as _;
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
        let mut create = || -> windows_core::Result<_> {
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

    pub fn text_layout(
        &mut self,
        text: &str,
        format: &c::TextFormat,
        size: (f32, f32),
        tabular: bool,
    ) -> windows_core::Result<c::TextLayout> {
        Ok(self.text_entry(text, format, size, tabular)?.layout.clone())
    }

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

    pub fn gradient(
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
    pub fn brush(
        &mut self,
        session: &c::DrawingSession<'_>,
        color: c::ColorF,
    ) -> windows_core::Result<Rc<c::Brush>> {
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
    pub fn icon(
        &mut self,
        text: &str,
        format: &c::TextFormat,
        size: (f32, f32),
    ) -> windows_core::Result<(c::TextLayout, c::Vector2)> {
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
        use windows_core::Interface as _;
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

        // Compute tight glyph ink bounds (including overhanging glyphs) plus shadow reach.
        let metrics = layout.metrics();
        let (ink_left, ink_top, ink_right, ink_bottom) =
            if let Ok(overhang) = unsafe { layout.raw().GetOverhangMetrics() } {
                let left = -overhang.left;
                let top = -overhang.top;
                let right = metrics.layout_width + overhang.right;
                let bottom = metrics.layout_height + overhang.bottom;
                if right > left && bottom > top {
                    (left, top, right, bottom)
                } else {
                    (
                        metrics.left,
                        metrics.top,
                        metrics.left + metrics.width_including_trailing_whitespace,
                        metrics.top + metrics.height,
                    )
                }
            } else {
                (
                    metrics.left,
                    metrics.top,
                    metrics.left + metrics.width_including_trailing_whitespace,
                    metrics.top + metrics.height,
                )
            };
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
        let px_w = (end_px_x - offset_px_x).max(0.0) as u32;
        let px_h = (end_px_y - offset_px_y).max(0.0) as u32;
        if px_w == 0 || px_h == 0 || px_w > MAX_SHADOW_BITMAP_W || px_h > MAX_SHADOW_BITMAP_H {
            return None;
        }
        let bytes = px_w as usize * px_h as usize * 4;
        if !self.reserve_shadow(bytes) {
            return None;
        }

        if self.shadow_scratch.is_none() {
            let scratch = unsafe {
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
                ShadowScratch { context: ctx, brush }
            };
            self.shadow_scratch = Some(scratch);
        }
        let scratch = self.shadow_scratch.as_ref()?;
        let weights = super::shadow_weights(opacity, style);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: scale * 96.0,
            dpiY: scale * 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
            ..Default::default()
        };
        let bitmap = unsafe {
            let bmp = scratch
                .context
                .CreateBitmap(D2D_SIZE_U { width: px_w, height: px_h }, None, 0, &props)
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
            // Same-color premultiplied source-over is commutative, so batch by ring
            // (3-4 SetColor calls total instead of 13-16).
            let raw_layout = layout.raw();
            let origin_x = -offset_x;
            let origin_y = -offset_y;
            for (ring, &alpha) in weights.iter().enumerate() {
                if alpha <= 0.0 {
                    continue;
                }
                scratch.brush.SetColor(&D2D1_COLOR_F {
                    r: tone,
                    g: tone,
                    b: tone,
                    a: alpha,
                });
                super::for_each_shadow_tap(origin_x, origin_y, style, |tap_ring, tx, ty| {
                    if tap_ring == ring {
                        scratch.context.DrawTextLayout(
                            windows_numerics::Vector2::new(tx, ty),
                            raw_layout,
                            &scratch.brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                });
            }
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
            width_dip: px_w as f32 / scale,
            height_dip: px_h as f32 / scale,
        };
        self.shadow_bytes += bytes;
        self.shadows.insert(key, ShadowEntry {
            _layout: layout.clone(),
            shadow: shadow.clone(),
            bytes,
            frame: self.frame,
        });
        Some(shadow)
    }
}
