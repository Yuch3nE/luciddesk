//! Panel background, outlines and control chrome. Fixed brushes are reused
//! across frames; the dynamic scrollbar and input colors use the frame cache.
use super::{Brush, ColorF, Frame, Rect, Result, RoundedRect};
use crate::pane::{
    GroupModel,
    canvas::{inside_edge, snap_rect},
    interface_flags, layout,
    scrollbar::Bar,
    theme::{self, PanelContrast},
};

use luciddesk_ui::control_style::{Palette, RADIUS};
use luciddesk_ui::controls::Tone;

pub(super) const BRUSH_COUNT: usize = 15;

pub(super) struct Colors<'a> {
    pub background: &'a Brush,
    pub text: &'a Brush,
    pub dim: &'a Brush,
    pub meta: &'a Brush,
    pub divider: &'a Brush,
    pub placeholder_fill: &'a Brush,
    pub placeholder_edge: &'a Brush,
    pub hidden_text: &'a Brush,
    pub hidden_fill: &'a Brush,
    pub hidden_edge: &'a Brush,
    pub hover: &'a Brush,
    pub selected: &'a Brush,
    pub inactive: &'a Brush,
    pub hot_selected: &'a Brush,
    pub focus: &'a Brush,
}

impl<'a> Colors<'a> {
    pub fn new(brushes: &'a [Brush; BRUSH_COUNT]) -> Self {
        let [
            background,
            text,
            dim,
            meta,
            divider,
            placeholder_fill,
            placeholder_edge,
            hidden_text,
            hidden_fill,
            hidden_edge,
            hover,
            selected,
            inactive,
            hot_selected,
            focus,
        ] = brushes;
        Self {
            background,
            text,
            dim,
            meta,
            divider,
            placeholder_fill,
            placeholder_edge,
            hidden_text,
            hidden_fill,
            hidden_edge,
            hover,
            selected,
            inactive,
            hot_selected,
            focus,
        }
    }
}

fn background(model: &GroupModel, contrast: &PanelContrast) -> ColorF {
    if !model.show_background {
        return ColorF::new(0.0, 0.0, 0.0, 0.0);
    }
    let base = contrast.base();
    if model.native_material {
        return ColorF::new(base, base, base, contrast.scrim);
    }
    if let Some(fallback) = theme::mica_fallback(model.backdrop, model.dark) {
        return fallback;
    }
    if model.monitor.is_some()
        && matches!(model.backdrop, luciddesk_core::Backdrop::Translucent { .. })
    {
        return if model.dark {
            ColorF::new(0.075, 0.082, 0.10, 1.0)
        } else {
            ColorF::new(0.985, 0.987, 0.99, 1.0)
        };
    }
    ColorF::new(base, base, base, 1.0)
}

pub(super) fn palette(model: &GroupModel, contrast: &PanelContrast, material: luciddesk_core::Backdrop) -> [ColorF; BRUSH_COUNT] {
    let ink = contrast.ink();
    let solid = |alpha| ColorF::new(ink, ink, ink, alpha);
    let is_glass = material.base() == luciddesk_core::Backdrop::LiquidGlass;
    let selection = theme::item_selection(
        material,
        model.dark,
        contrast.light_text,
        model.is_list(),
        model.show_background && model.native_material,
    );
    [
        background(model, contrast),
        solid(1.0),
        solid(0.85),
        solid(contrast.detail_alpha(is_glass)),
        theme::panel_divider(contrast.light_text, material),
        solid(0.08),
        solid(0.48),
        solid(0.68),
        solid(0.04),
        solid(0.24),
        selection.hover,
        selection.selected,
        selection.inactive,
        selection.hot_selected,
        solid(if contrast.light_text { 0.72 } else { 0.65 }),
    ]
}

impl Frame<'_, '_> {
    /// Return the mask needed by header controls outside a composition clip.
    pub(super) fn background(&self, composition_clip: bool) -> Option<RoundedRect> {
        let target = self.target;
        let (model, scale, w, h) = (self.model, self.scale, self.width, self.height);
        let background = self.colors.background;
        let contrast = &self.contrast;
        // Clear and redraw every pixel submitted to Present1, including
        // transparent background. Back buffers rotate between frames.
        target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
        let corner_radius = interface_flags::pane_corner_radius(model.options.corner_radius)
            .min(w * 0.5)
            .min(h * 0.5);
        let rounded = RoundedRect::uniform(Rect::from_xywh(0.0, 0.0, w, h), corner_radius);
        // Damage confined to the flat interior touches neither the rim nor the
        // corner antialiasing. The existing axis-aligned clip bounds this fill.
        let inset = corner_radius + 2.0 / scale;
        if self.clip.is_some_and(|r| {
            r.left >= inset && r.right <= w - inset && r.top >= inset && r.bottom <= h - inset
        }) {
            target.fill_rect(&rounded.rect, background);
            return None;
        }
        let clipped = composition_clip && corner_radius > 0.0;
        if clipped {
            target.fill_rect(&rounded.rect, background);
        } else {
            target.fill_rounded_rect(&rounded, background);
        }
        if model.options.border && !interface_flags::effective_panel_shadow() {
            // One physical pixel specular rim, fully inside the client bounds at every DPI.
            let grad = theme::panel_border_gradient(contrast.light_text, self.material);
            if clipped {
                target.draw_clipped_elevation_border(&rounded, grad, 1.0 / scale);
            } else {
                target.draw_elevation_border(&rounded, grad, true, 1.0 / scale);
            }
        }
        (!clipped && corner_radius > 0.0).then_some(rounded)
    }

    pub(super) fn divider(&self, top: f32) {
        let inset = layout::HEADER_INSET;
        let y = ((top * self.scale).round() - 1.0).max(0.0) / self.scale;
        let bounds = Rect::from_xywh(
            inset,
            y,
            (self.width - inset * 2.0).max(0.0),
            1.0 / self.scale,
        );
        if self.intersects(bounds) {
            self.target.fill_rect(&bounds, self.colors.divider);
        }
    }

    pub(super) fn scrollbar(&self, bar: Bar) -> Result<()> {
        let (x, y, w, h) = bar.rect(bar.left, bar.track.start, Bar::WIDTH, bar.track.length);
        if !self.intersects(Rect::from_xywh(x, y, w, h)) {
            return Ok(());
        }
        let ink = self.contrast.ink();
        let expansion = self.model.scrollbar.expansion.clamp(0.0, 1.0);
        let center = bar.left + Bar::WIDTH * 0.5;
        let fill = |top, height, width: f32, alpha| -> Result<()> {
            let radius = width * 0.5;
            let (x, y, w, h) = bar.rect(center - radius, top, width, height);
            let shape = RoundedRect::uniform(Rect::from_xywh(x, y, w, h), radius);
            let brush = self.target.cached_solid_brush(ColorF::new(ink, ink, ink, alpha))?;
            self.target.fill_rounded_rect(&shape, &*brush);
            Ok(())
        };
        if expansion > 0.0 {
            fill(bar.track.start, bar.track.length, 3.0 + 4.0 * expansion, 0.06 * expansion)?;
        }
        let (rest, hover) = if self.contrast.light_text {
            (0.28, 0.56)
        } else {
            (0.22, 0.46)
        };
        fill(
            bar.track.thumb_start,
            bar.track.thumb_length,
            2.5 + 2.5 * expansion,
            rest + (hover - rest) * expansion,
        )
    }

    pub(super) fn snapped_bounds(&self, bounds: luciddesk_core::RectDip) -> Rect {
        let rect = Rect::from_xywh(
            bounds.x,
            bounds.y,
            bounds.width.max(0.0),
            bounds.height.max(0.0),
        );
        snap_rect(rect, self.scale)
    }

    pub(super) fn control_palette(&self) -> Palette {
        let visible = self.model.show_background && self.model.native_material;
        self.contrast.control_palette(visible.then_some(self.material))
    }

    pub(super) fn marquee(&self, bounds: luciddesk_core::RectDip) -> Result<()> {
        let target = self.target;
        let palette = self.control_palette();
        let [ar, ag, ab] = Palette::unpack_rgb(palette.accent);
        let stroke = 1.0 / self.scale;
        let rect = self.snapped_bounds(bounds);
        let radius = 3.0_f32.min(rect.width() * 0.5).min(rect.height() * 0.5);
        let fill = target.cached_solid_brush(ColorF::new(ar, ag, ab, 0.16))?;
        target.fill_rounded_rect(&RoundedRect::uniform(rect, radius), &*fill);
        if rect.width() > stroke && rect.height() > stroke {
            let border = target.cached_solid_brush(ColorF::new(ar, ag, ab, 0.78))?;
            target.draw_rounded_rect(&inside_edge(rect, radius, stroke), &*border, stroke);
        }
        Ok(())
    }

    pub(super) fn input_chrome(&self, bounds: luciddesk_core::RectDip, invalid: bool) -> Result<()> {
        let rect = self.snapped_bounds(bounds);
        let radius = RADIUS.min(rect.width() * 0.5).min(rect.height() * 0.5);
        let palette = self.control_palette();
        let glass = self.model.show_background && self.model.native_material;
        let [r, g, b, a] = Tone::Surface.rgba(&palette, glass);
        let fill = self.target.cached_solid_brush(ColorF::new(r, g, b, a))?;
        self.target.fill_rounded_rect(&RoundedRect::uniform(rect, radius), &*fill);
        let [r, g, b] = Palette::unpack_rgb(if invalid { palette.danger } else { palette.accent });
        let edge = self.target.cached_solid_brush(ColorF::new(r, g, b, 1.0))?;
        self.target.draw_control_outline(rect, radius, &edge, self.scale);
        Ok(())
    }
}
