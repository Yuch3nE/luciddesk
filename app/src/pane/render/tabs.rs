//! Paint the same tab geometry used by hit testing, without looking up
//! each visible title in the model again.
use super::{
    ColorF, Frame, Glyphs, HEADER, Rect, Result, RoundedRect, Run, canvas_result, header::Header,
    tabview,
};
use crate::pane::{interface_flags::TabStyle, layout, tabs, theme};
use luciddesk_core::RectDip;
use luciddesk_window::{
    control_style::{ElevationKind, Palette},
    controls::motion::Highlight,
};

const TAB_CORNER_RADIUS: f32 = 4.0;
const INDICATOR_BOTTOM: f32 = HEADER - 2.0;

/// Reserve the lifted tab's footprint in the strip. Its translucent fill
/// should reveal the panel material, without a second label behind it.
fn exposed(mut bounds: RectDip, raised: RectDip) -> RectDip {
    let left = bounds.x;
    let right = left + bounds.width;
    let before = raised.x;
    let after = before + raised.width;
    let overlap = right.min(after) - left.max(before);
    if overlap > 0.0 {
        let gap = (overlap * 0.5).min(2.0);
        if before - left > right - after {
            bounds.width = (before - left - gap).max(0.0);
        } else {
            bounds.x = after + gap;
            bounds.width = (right - bounds.x).max(0.0);
        }
    }
    bounds
}

impl Frame<'_, '_> {
    pub(super) fn tabs(&mut self, header: &mut Header) -> Result<()> {
        let model = self.model;
        if !model.merge_preview.is_empty() {
            header.reorder = tabview::Reorder::default();
            return self.merge_preview(header);
        }
        if model.tabs.len() < 2 {
            header.reorder = tabview::Reorder::default();
            header.slide.sample(None, self.now, false);
            return Ok(());
        }
        let mut strip = tabs::visible_strip(model, self.width, model.tab_left_aligned);
        let strip_end = strip.bounds.last().map(|r| r.x + r.width);
        let motion = header.reorder.frame(
            model, &mut strip, self.width, header.lift, self.now, self.animate,
        );
        self.playing |= motion.playing;
        let lifted = motion.raised;
        let buttons = model.tab_style == TabStyle::Button;
        let chrome = buttons.then(|| theme::material_chrome(model.backdrop, model.dark));
        let controls = self.control_palette();
        let palette = tabview::TabListChrome::new(&self.contrast, &controls);
        let mut active_bounds = None;
        let mut edit = None;
        let mut active_hover = 0.0;
        let ink = self.contrast.ink();
        for ((id, text), &original) in strip.tabs.iter().zip(&strip.bounds) {
            let held = lifted.is_some_and(|(tab, _)| tab == *id);
            let bounds = match lifted {
                Some((_, raised)) if !held => exposed(original, raised),
                _ => original,
            };
            if bounds.width <= 0.0 {
                continue;
            }
            let active = *id == model.active_tab;
            if active {
                active_bounds = Some(bounds);
            }
            let editing = model
                .title_editing
                .filter(|e| e.target.unwrap_or(model.active_tab) == *id);
            if let Some(editing) = editing {
                edit = Some((bounds, editing.invalid));
                if buttons {
                    continue;
                }
            }
            let feedback = header.tabs.sample(
                id,
                if header.lift.is_some() { held } else { model.hovered_tab == Some(*id) },
                false,
                active,
                self.now,
                self.animate,
            );
            self.playing |= feedback.playing;
            if active {
                active_hover = feedback.hover;
            }
            if editing.is_some() {
                continue;
            }
            let rect = Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height);
            if !self.intersects(rect) {
                continue;
            }
            if held {
                // Keep the same material, text contrast and selection chrome.
                // Add a light touch of the tab's own tint as it rises.
                let tone = chrome.as_ref().map_or(ink, |c| c.tab_active.r);
                let tint = ColorF::new(tone, tone, tone, 0.045 * motion.elevation);
                let fill = canvas_result(self.target.cached_solid_brush(tint))?;
                let shape = RoundedRect::uniform(
                    self.snapped_bounds(bounds),
                    TAB_CORNER_RADIUS.min(bounds.width * 0.5),
                );
                self.target.fill_rounded_rect(&shape, &*fill);
            }
            let alpha = if let Some(chrome) = &chrome {
                self.button_fill(bounds, chrome, &controls, &feedback)?;
                if active { 1.0 } else { 0.62 + 0.26 * feedback.hover }
            } else {
                self.tab_hover_chrome(bounds, &palette, active, &feedback)?;
                palette.text(feedback.selected, feedback.hover).a
            };
            if !self.needs_text() {
                continue;
            }
            self.tab_caption(bounds, original.width, text, active, alpha)?;
        }
        self.indicator(
            header,
            active_bounds.filter(|_| !buttons),
            palette.indicator(active_hover),
        )?;
        self.ink.restore(self.target);
        if let Some((bounds, invalid)) = edit {
            self.input_chrome(bounds, TAB_CORNER_RADIUS, invalid)?;
        }
        if let Some(end) = strip_end {
            self.overflow(strip.overflow, end)?;
        }
        Ok(())
    }

    fn tab_hover_chrome(
        &self,
        bounds: RectDip,
        palette: &tabview::TabListChrome,
        active: bool,
        feedback: &Highlight,
    ) -> Result<()> {
        if let Some(fill_color) = palette.hover_fill(feedback.hover) {
            let rect = self.snapped_bounds(bounds);
            let radius = TAB_CORNER_RADIUS.min(rect.width() * 0.5);
            let fill = canvas_result(self.target.cached_solid_brush(fill_color))?;
            self.target
                .fill_rounded_rect(&RoundedRect::uniform(rect, radius), &*fill);
        }
        if !active
            && let Some(hint) = palette.hover_indicator(feedback.hover * (1.0 - feedback.selected))
        {
            let (left, right) = tabview::indicator_span(bounds);
            tabview::paint_indicator(
                self.target,
                left,
                INDICATOR_BOTTOM + (bounds.y - layout::HEADER_INSET),
                right,
                self.scale,
                1.0,
                hint,
            )?;
        }
        Ok(())
    }

    fn button_fill(
        &self,
        bounds: RectDip,
        chrome: &theme::MaterialChrome,
        controls: &Palette,
        feedback: &Highlight,
    ) -> Result<()> {
        let target = self.target;
        let rect = self.snapped_bounds(bounds);
        let radius = TAB_CORNER_RADIUS.min(rect.width() * 0.5);
        let shape = RoundedRect::uniform(rect, radius);
        let hover = feedback.hover * (1.0 - feedback.selected);
        if hover > 0.0 || feedback.selected > 0.0 {
            let blend = |active: f32, hovered: f32| {
                let strength = feedback.selected + hover;
                (active * feedback.selected + hovered * hover) / strength
            };
            let fill = canvas_result(target.cached_solid_brush(ColorF::new(
                blend(chrome.tab_active.r, chrome.tab_hover.r),
                blend(chrome.tab_active.g, chrome.tab_hover.g),
                blend(chrome.tab_active.b, chrome.tab_hover.b),
                chrome.tab_active.a * feedback.selected + chrome.tab_hover.a * hover,
            )))?;
            target.fill_rounded_rect(&shape, &*fill);
        }
        if feedback.selected > 0.01 {
            let mut grad = controls.elevation_gradient(ElevationKind::Control, feedback.hover, 0.0);
            let strength = feedback.selected.clamp(0.0, 1.0);
            grad.top[3] *= strength;
            grad.mid[3] *= strength;
            grad.bottom[3] *= strength;
            target.draw_elevation_border(&shape, grad, !feedback.playing, 1.0 / self.scale);
        }

        Ok(())
    }

    fn tab_caption(
        &mut self,
        area: RectDip,
        full_width: f32,
        text: &str,
        bold: bool,
        mut alpha: f32,
    ) -> Result<()> {
        let probe = [area.x, area.y, area.width, area.height];
        let format = if bold {
            &self.formats.tab_title_active
        } else {
            &self.formats.tab_title
        };
        let buttons = self.model.tab_style == TabStyle::Button;
        let width = full_width - 2.0 * tabs::title_padding(full_width, buttons);
        let size = (if buttons { width } else { width.max(1.0) }, area.height);
        if text.is_empty() || size.0 <= 0.0 || size.1 <= 0.0 {
            return Ok(());
        }
        let layout = self.cache.borrow_mut().color_text(text, format, size)?;
        // Keep the same shaped text while a neighbor passes. Shrinking the
        // layout every pixel repeatedly changes the ellipsis and cache key.
        if area.width < full_width {
            let measured = layout.text_width();
            let fade = (full_width - measured).clamp(1.0, 12.0);
            alpha *= ((area.width - measured) / fade).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                return Ok(());
            }
        }
        let rect = Rect::from_xywh(
            area.x + (area.width - size.0) * 0.5,
            area.y + if buttons { 0.0 } else { -1.0 },
            size.0,
            size.1,
        );
        self.run(
            Run {
                probe,
                rect,
                alpha,
                glyphs: Glyphs::Color(layout),
            },
            None,
        )
    }

    fn indicator(
        &mut self,
        header: &mut Header,
        active: Option<RectDip>,
        color: ColorF,
    ) -> Result<()> {
        let target = active.map(tabview::indicator_span);
        let (indicator, sliding) = header.slide.sample(target, self.now, self.animate && !header.reorder.active());
        self.playing |= sliding;
        if let (Some((left, right)), Some(bounds)) = (indicator, active) {
            tabview::paint_indicator(
                self.target,
                left,
                INDICATOR_BOTTOM + (bounds.y - layout::HEADER_INSET),
                right,
                self.scale,
                1.0,
                color,
            )?;
        }
        Ok(())
    }

    fn merge_preview(&mut self, header: &mut Header) -> Result<()> {
        let model = self.model;
        let controls = self.control_palette();
        let palette = tabview::TabListChrome::new(&self.contrast, &controls);
        let chrome = (model.tab_style == TabStyle::Button)
            .then(|| theme::material_chrome(model.backdrop, model.dark));
        let mut indicator = None;
        for (text, incoming, active, bounds) in tabs::merge_strip(model, self.width) {
            let emphasized = active || incoming;
            let (alpha, bold) = if let Some(chrome) = &chrome {
                self.preview_button(bounds, chrome, active, incoming)?;
                (if emphasized { 1.0 } else { 0.85 }, false)
            } else {
                if active {
                    indicator = Some(bounds);
                }
                let color = palette.text(if active { 1.0 } else { 0.0 }, if incoming { 1.0 } else { 0.0 });
                (color.a, active)
            };
            self.tab_caption(bounds, bounds.width, &text, bold, alpha)?;
            if chrome.is_none() && incoming {
                let (left, right) = tabview::indicator_span(bounds);
                tabview::paint_indicator(
                    self.target,
                    left,
                    INDICATOR_BOTTOM,
                    right,
                    self.scale,
                    0.55,
                    palette.indicator(0.0),
                )?;
            }
        }
        self.indicator(header, indicator, palette.indicator(0.0))?;
        self.ink.restore(self.target);
        Ok(())
    }

    fn preview_button(
        &self,
        bounds: RectDip,
        chrome: &theme::MaterialChrome,
        active: bool,
        incoming: bool,
    ) -> Result<()> {
        let (target, scale, ink) = (self.target, self.scale, self.contrast.ink());
        let stroke = 1.0 / scale;
        let inset = stroke * 0.5;
        let snapped = self.snapped_bounds(bounds);
        let rect = Rect::from_xywh(
            snapped.left + inset,
            snapped.top + inset,
            (snapped.width() - stroke).max(1.0),
            (snapped.height() - stroke).max(1.0),
        );
        let radius = TAB_CORNER_RADIUS.min(rect.height() * 0.5);
        let shape = RoundedRect::uniform(rect, radius);
        let fill = canvas_result(target.cached_solid_brush(if incoming {
            chrome.tab_incoming
        } else if active {
            chrome.tab_active
        } else {
            chrome.tab_inactive
        }))?;
        target.fill_rounded_rect(&shape, &*fill);
        if incoming {
            let edge = canvas_result(target.cached_solid_brush(ColorF::new(ink, ink, ink, 0.22)))?;
            target.draw_rounded_rect(&shape, &*edge, stroke);
        }
        Ok(())
    }

    fn overflow(&self, (left, right): (bool, bool), right_edge: f32) -> Result<()> {
        if !left && !right {
            return Ok(());
        }
        let ink = self.contrast.ink();
        let chevron = canvas_result(
            self.target
                .cached_solid_brush(ColorF::new(ink, ink, ink, 0.48)),
        )?;
        let top = layout::HEADER_INSET;
        let height = HEADER - top * 2.0;
        let draw = |x, text| {
            self.target.clipped_icon(
                text,
                &self.formats.sort_icons,
                &Rect::from_xywh(x, top, 10.0, height),
                &chevron,
            );
        };
        if left {
            draw(0.0, "\u{e76b}");
        }
        if right {
            draw((right_edge - 2.0).min(self.width - 10.0), "\u{e76c}");
        }
        Ok(())
    }
}
