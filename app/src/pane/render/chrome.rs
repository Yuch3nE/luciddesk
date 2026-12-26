//! Panel background, outlines and control chrome. Fixed brushes are reused
//! across frames; the dynamic scrollbar and input colors use the frame cache.
use super::{Brush, ColorF, Frame, Rect, Result, RoundedRect, canvas, canvas_result};
use crate::pane::{
    GroupModel, interface_flags, layout,
    scrollbar::Bar,
    theme::{self, PanelContrast},
};

use luciddesk_window::control_style::Palette;

pub(super) const BRUSH_COUNT: usize = 13;

pub(super) struct Colors<'a> {
    pub background: &'a Brush,
    pub text: &'a Brush,
    pub dim: &'a Brush,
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
        let scrim = if model.options.text_protection {
            contrast.scrim
        } else {
            0.0
        };
        return ColorF::new(base, base, base, scrim);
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

pub(super) fn palette(model: &GroupModel, contrast: &PanelContrast) -> [ColorF; BRUSH_COUNT] {
    let ink = contrast.ink();
    let solid = |alpha| ColorF::new(ink, ink, ink, alpha);
    let highlight =
        |light: f32, dark: f32| solid((if contrast.light_text { light } else { dark }) / 255.0);
    [
        background(model, contrast),
        solid(1.0),
        solid(0.85),
        solid(0.08),
        solid(0.48),
        solid(0.68),
        solid(0.04),
        solid(0.24),
        highlight(26.0, 16.0),
        highlight(54.0, 32.0),
        highlight(43.0, 22.0),
        highlight(61.0, 40.0),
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
        if let Some(rect) = &self.clip {
            target.push_clip(rect);
        }
        target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
        let corner_radius = interface_flags::pane_corner_radius(model.options.corner_radius)
            .min(w * 0.5)
            .min(h * 0.5);
        let rounded = RoundedRect {
            rect: Rect::from_xywh(0.0, 0.0, w, h),
            radius_x: corner_radius,
            radius_y: corner_radius,
        };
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
            let grad = theme::panel_border_gradient(contrast.light_text, model.backdrop);
            if clipped {
                target.draw_clipped_elevation_border(&rounded, grad, 1.0 / scale);
            } else {
                target.draw_elevation_border(&rounded, grad, true, 1.0 / scale);
            }
        }
        (!clipped && corner_radius > 0.0).then_some(rounded)
    }

    pub(super) fn divider(&self, top: f32) -> Result<()> {
        let inset = layout::HEADER_INSET;
        let y = ((top * self.scale).round() - 1.0).max(0.0) / self.scale;
        let bounds = Rect::from_xywh(
            inset,
            y,
            (self.width - inset * 2.0).max(0.0),
            1.0 / self.scale,
        );
        if self.intersects(bounds) {
            let color = theme::panel_divider(self.contrast.light_text, self.model.backdrop);
            let brush = canvas_result(self.target.cached_solid_brush(color))?;
            self.target.fill_rect(&bounds, &*brush);
        }
        Ok(())
    }

    pub(super) fn scrollbar(&self, bar: Bar) -> Result<()> {
        let (x, y, w, h) = bar.rect(bar.left, bar.top, Bar::WIDTH, bar.height);
        if !self.intersects(Rect::from_xywh(x, y, w, h)) {
            return Ok(());
        }
        let ink = self.contrast.ink();
        let expansion = self.model.scrollbar.expansion.clamp(0.0, 1.0);
        let center = bar.left + Bar::WIDTH * 0.5;
        let fill = |top, height, width: f32, alpha| -> Result<()> {
            let radius = width * 0.5;
            let (x, y, w, h) = bar.rect(center - radius, top, width, height);
            let shape = RoundedRect {
                rect: Rect::from_xywh(x, y, w, h),
                radius_x: radius,
                radius_y: radius,
            };
            let brush = canvas_result(
                self.target
                    .cached_solid_brush(ColorF::new(ink, ink, ink, alpha)),
            )?;
            self.target.fill_rounded_rect(&shape, &*brush);
            Ok(())
        };
        if expansion > 0.0 {
            fill(bar.top, bar.height, 3.0 + 4.0 * expansion, 0.06 * expansion)?;
        }
        let (rest, hover) = if self.contrast.light_text {
            (0.28, 0.56)
        } else {
            (0.22, 0.46)
        };
        fill(
            bar.thumb_top,
            bar.thumb_height,
            2.5 + 2.5 * expansion,
            rest + (hover - rest) * expansion,
        )
    }

    pub(super) fn marquee(&self, rect: luciddesk_core::RectDip) -> Result<()> {
        let target = self.target;
        let scale = self.scale;
        let contrast = &self.contrast;
        let palette = Palette::for_theme(contrast.light_text);
        let [ar, ag, ab] = Palette::unpack_rgb(palette.accent);
        let stroke = 1.0 / scale;
        let inset = stroke * 0.5;
        let snap = |v: f32| (v * scale).round() / scale;
        let left = snap(rect.x);
        let top = snap(rect.y);
        let right = snap(rect.x + rect.width);
        let bottom = snap(rect.y + rect.height);
        let mw = (right - left).max(0.0);
        let mh = (bottom - top).max(0.0);
        let radius = 3.0_f32.min(mw * 0.5).min(mh * 0.5);
        let fill = canvas_result(target.cached_solid_brush(ColorF::new(ar, ag, ab, 0.16)))?;
        let border = canvas_result(target.cached_solid_brush(ColorF::new(ar, ag, ab, 0.78)))?;
        target.fill_rounded_rect(
            &RoundedRect {
                rect: Rect::from_xywh(left, top, mw, mh),
                radius_x: radius,
                radius_y: radius,
            },
            &*fill,
        );
        if mw > stroke && mh > stroke {
            let edge_radius = (radius - inset).max(0.0);
            target.draw_rounded_rect(
                &RoundedRect {
                    rect: Rect::from_xywh(left + inset, top + inset, mw - stroke, mh - stroke),
                    radius_x: edge_radius,
                    radius_y: edge_radius,
                },
                &*border,
                stroke,
            );
        }

        Ok(())
    }
}

pub(super) fn paint_input_chrome(
    target: &canvas::DrawPass<'_>,
    bounds: luciddesk_core::RectDip,
    control_radius: f32,
    scale: f32,
    light_text: bool,
    invalid: bool,
) -> Result<()> {
    use luciddesk_window::control_style::Palette;
    let snap = |v: f32| (v * scale).round() / scale;
    let left = snap(bounds.x);
    let top = snap(bounds.y);
    let right = snap(bounds.x + bounds.width);
    let bottom = snap(bounds.y + bounds.height);
    let rect = Rect::from_xywh(left, top, (right - left).max(0.0), (bottom - top).max(0.0));
    let radius = control_radius
        .min(bounds.width * 0.5)
        .min(bounds.height * 0.5);
    let outer = RoundedRect {
        rect,
        radius_x: radius,
        radius_y: radius,
    };
    let fill = canvas_result(target.cached_solid_brush(if light_text {
        ColorF::new(1.0, 1.0, 1.0, 0.06)
    } else {
        ColorF::new(1.0, 1.0, 1.0, 0.70)
    }))?;
    target.fill_rounded_rect(&outer, &*fill);
    let stroke = 1.0 / scale;
    let inset = stroke * 0.5;
    let edge_radius = (radius - inset).max(0.0);
    let edge_color = if invalid {
        let [r, g, b] = Palette::unpack_rgb(Palette::for_theme(light_text).danger);
        ColorF::new(r, g, b, 0.88)
    } else if light_text {
        ColorF::new(1.0, 1.0, 1.0, 0.10)
    } else {
        ColorF::new(0.0, 0.0, 0.0, 0.10)
    };
    let edge = canvas_result(target.cached_solid_brush(edge_color))?;
    target.draw_rounded_rect(
        &RoundedRect {
            rect: Rect::from_xywh(
                rect.left + inset,
                rect.top + inset,
                (rect.right - rect.left - stroke).max(0.0),
                (rect.bottom - rect.top - stroke).max(0.0),
            ),
            radius_x: edge_radius,
            radius_y: edge_radius,
        },
        &*edge,
        stroke,
    );
    Ok(())
}
