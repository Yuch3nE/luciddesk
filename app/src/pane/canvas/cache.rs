//! Renderer-owned, bounded scratch resources. No process/thread-global COM cache.
use super::{ColorLayout, c, canvas_result, text_ink_center_offset};
use luciddesk_window::control_style::ElevationGradient;
use std::collections::{HashMap, VecDeque, hash_map::Entry};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Geometry, ID2D1LinearGradientBrush,
};

const BRUSH_LIMIT: usize = 64;
const ICON_LIMIT: usize = 64;
const GRADIENT_LIMIT: usize = 16;
const TEXT_LIMIT: usize = 512;
const STALE_TEXT_THRESHOLD: usize = 128;
const STALE_TEXT_FRAMES: u64 = 2;

struct Icon {
    text: String,
    format: c::TextFormat,
    size: (f32, f32),
    layout: c::TextLayout,
    offset: f32,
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
    used: u64,
    frame: u64,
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
    text: HashMap<TextKey, TextEntry>,
    text_clock: u64,
    #[cfg(test)]
    creations: (usize, usize),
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
            self.context = Some(context.clone());
        }
        if context_changed || self.scale.to_bits() != scale.to_bits() {
            self.svg = None;
            self.rounded_clip = None;
            self.icons.clear();
            self.clear_text();
            self.scale = scale;
        } else if self.text.len() > STALE_TEXT_THRESHOLD {
            let frame = self.frame;
            self.text
                .retain(|_, entry| frame.wrapping_sub(entry.frame) <= STALE_TEXT_FRAMES);
        }
    }

    pub fn clear_text(&mut self) {
        self.text.clear();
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
        self.text_clock = self.text_clock.wrapping_add(1);
        let clock = self.text_clock;
        let frame = self.frame;
        // Leave the common hit path at one table lookup. Check capacity before
        // borrowing an entry so a collision replaces only its own layout.
        if self.text.len() >= TEXT_LIMIT
            && !self.text.contains_key(&key)
            && let Some(oldest) = self
                .text
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(k, _)| *k)
        {
            self.text.remove(&oldest);
        }
        let slot = match self.text.entry(key) {
            Entry::Occupied(entry) if entry.get().text == text => {
                let cached = entry.into_mut();
                cached.used = clock;
                cached.frame = frame;
                return Ok(cached);
            }
            slot => slot,
        };
        let layout = c::TextLayout::new(text, format, size.0, size.1)?;
        if tabular {
            if self.typography.is_none() {
                self.typography = super::create_tabular_typography().ok();
            }
            if let Some(typography) = &self.typography {
                let _ = super::apply_tabular_figures(&layout, typography);
            }
        }
        Ok(slot
            .insert_entry(TextEntry {
                text: text.into(),
                _format: format.clone(),
                layout,
                color: None,
                used: clock,
                frame,
            })
            .into_mut())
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
        let entry = canvas_result(self.text_entry(text, format, size, false))?;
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
    ) -> windows_core::Result<(c::TextLayout, f32)> {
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
        let offset = text_ink_center_offset(&layout).unwrap_or(0.0);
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
}
