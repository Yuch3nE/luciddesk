//! Paint the same tab geometry used by hit testing, without looking up
//! each visible title in the model again.
use super::{
    ColorF, Frame, Glyphs, HEADER, Rect, Result, RoundedRect, Run, canvas_result, header::Header,
    tabview,
};
use crate::pane::{interface_flags::TabStyle, layout, tabs};
use luciddesk_core::RectDip;
use luciddesk_window::controls::motion::Highlight;

const INDICATOR_BOTTOM: f32 = HEADER - 3.0;

fn tab_probe(bounds: RectDip) -> [f32; 4] {
    [bounds.x, bounds.y, bounds.width, bounds.height]
}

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
        let chrome = self.tab_chrome();
        let mut active_bounds = None;
        let mut edit = None;
        let mut active_hover = 0.0;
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
            let editing = model
                .title_editing
                .filter(|e| e.target.unwrap_or(model.active_tab) == *id);
            if let Some(editing) = editing {
                edit = Some((bounds, editing.invalid));
                continue;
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
                active_bounds = Some(bounds);
                active_hover = feedback.hover;
            }
            let rect = Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height);
            if !self.intersects(rect) {
                continue;
            }
            let lift = if held { motion.elevation } else { 0.0 };
            self.tab_surface(bounds, &chrome, &feedback, lift)?;
            let alpha = chrome.text_alpha(feedback.selected, feedback.hover);
            if !self.needs_text() {
                continue;
            }
            self.tab_caption(bounds, original.width, text, active, alpha)?;
        }
        self.indicator(
            header,
            active_bounds.filter(|_| !chrome.buttons),
            &chrome,
            active_hover,
        )?;
        self.ink.restore(self.target);
        if let Some((bounds, invalid)) = edit {
            self.input_chrome_with_focus(bounds, chrome.radius, invalid, Some(chrome.indicator(1.0)))?;
        }
        if let Some(end) = strip_end {
            self.overflow(strip.overflow, end)?;
        }
        Ok(())
    }

    fn tab_chrome(&self) -> tabview::TabChrome {
        tabview::TabChrome::new(
            &self.contrast,
            self.model.backdrop,
            self.model.dark,
            self.model.tab_style == TabStyle::Button,
        )
    }

    fn tab_surface(
        &self,
        bounds: RectDip,
        chrome: &tabview::TabChrome,
        feedback: &Highlight,
        lift: f32,
    ) -> Result<()> {
        let tint = chrome.fill(feedback.selected, feedback.hover, lift);
        if tint.a <= 0.0 {
            return Ok(());
        }
        let bounds = if chrome.buttons {
            bounds
        } else {
            RectDip { y: bounds.y + 1.0, height: bounds.height - 3.0, ..bounds }
        };
        let rect = self.snapped_bounds(bounds);
        let radius = chrome.radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
        let shape = RoundedRect::uniform(rect, radius);
        chrome.paint_fill(self.target, &shape, tint)?;
        if chrome.buttons && feedback.selected > 0.01 {
            self.target.draw_elevation_border(
                &shape,
                chrome.border(feedback.selected, feedback.hover),
                !feedback.playing,
                1.0 / self.scale,
            );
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
                probe: tab_probe(area),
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
        chrome: &tabview::TabChrome,
        hover: f32,
    ) -> Result<()> {
        let target = active.map(|bounds| tabview::indicator_span(bounds, chrome.glass));
        let (indicator, sliding) = header.slide.sample(target, self.now, self.animate && !header.reorder.active());
        self.playing |= sliding;
        if let (Some(span), Some(bounds)) = (indicator, active) {
            self.tab_mark(chrome, span, bounds, chrome.indicator(hover).a)?;
        }
        Ok(())
    }

    fn tab_mark(
        &mut self,
        chrome: &tabview::TabChrome,
        (left, right): (f32, f32),
        bounds: RectDip,
        alpha: f32,
    ) -> Result<()> {
        if right <= left || alpha <= 0.0 {
            return Ok(());
        }
        let rise = bounds.y - layout::HEADER_INSET;
        let bottom = INDICATOR_BOTTOM + rise - if chrome.glass { 1.5 } else { 0.0 };
        // The sliding mask has its own geometry, but its color belongs to
        // the destination caption, including during a wallpaper transition.
        let snap = |x: f32| (x * self.scale).round() / self.scale;
        let x = snap(left);
        let end = snap(right).max(x + 1.0 / self.scale);
        let rect = tabview::indicator_rect(x, bottom, end, self.scale);
        self.run(Run {
            probe: tab_probe(bounds),
            rect,
            alpha,
            glyphs: Glyphs::TabIndicator,
        }, None)
    }

    fn merge_preview(&mut self, header: &mut Header) -> Result<()> {
        let model = self.model;
        let chrome = self.tab_chrome();
        let mut indicator = None;
        for (text, incoming, active, bounds) in tabs::merge_strip(model, self.width) {
            let selected = if active { 1.0 } else { 0.0 };
            let hover = if incoming { 1.0 } else { 0.0 };
            if active && !chrome.buttons {
                indicator = Some(bounds);
            }
            if incoming && !chrome.buttons {
                let span = tabview::indicator_span(bounds, chrome.glass);
                self.tab_mark(&chrome, span, bounds, chrome.indicator(0.0).a * 0.48)?;
            }
            if active || !chrome.buttons {
                self.tab_surface(bounds, &chrome, &Highlight { selected, hover, playing: false }, 0.0)?;
            } else {
                self.preview_button(bounds, &chrome, incoming)?;
            }
            self.tab_caption(bounds, bounds.width, &text, active, chrome.text_alpha(selected, hover))?;
        }
        self.indicator(header, indicator, &chrome, 0.0)?;
        self.ink.restore(self.target);
        Ok(())
    }

    fn preview_button(
        &self,
        bounds: RectDip,
        chrome: &tabview::TabChrome,
        incoming: bool,
    ) -> Result<()> {
        let stroke = 1.0 / self.scale;
        let inset = stroke * 0.5;
        let snapped = self.snapped_bounds(bounds);
        let rect = Rect::from_xywh(
            snapped.left + inset,
            snapped.top + inset,
            (snapped.width() - stroke).max(1.0),
            (snapped.height() - stroke).max(1.0),
        );
        let radius = chrome.radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
        let shape = RoundedRect::uniform(rect, radius);
        let tint = if incoming {
            chrome.material.tab_incoming
        } else {
            chrome.material.tab_inactive
        };
        chrome.paint_fill(self.target, &shape, tint)?;
        if incoming {
            let ink = self.contrast.ink();
            let edge = canvas_result(self.target.cached_solid_brush(ColorF::new(ink, ink, ink, 0.28)))?;
            self.target.draw_rounded_rect(&shape, &*edge, stroke);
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
