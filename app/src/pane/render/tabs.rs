//! Paint the same tab geometry used by hit testing, without looking up
//! each visible title in the model again.
use super::{
    ColorF, Frame, Glyphs, HEADER, Rect, Result, RoundedRect, Run, canvas_result, header::Header,
    tabview,
};
use crate::pane::{interface_flags::TabStyle, layout, tabs};
use luciddesk_core::RectDip;
use luciddesk_window::control_style::Palette;

const INDICATOR_BOTTOM: f32 = HEADER - 3.0;
const LIFT_GAP: f32 = 2.0;
const TEXT_FADE: f32 = 8.0;

fn tab_probe(bounds: RectDip) -> [f32; 4] {
    [bounds.x, bounds.y, bounds.width, bounds.height]
}

impl Frame<'_, '_> {
    /// Only the background gets new rounded ends. The caption and ink probe
    /// keep their original geometry, even when both sides remain visible.
    fn behind_lift(
        &mut self,
        bounds: RectDip,
        cover: Option<Rect>,
        mut paint: impl FnMut(&mut Self, RectDip, Option<(f32, f32)>) -> Result<()>,
    ) -> Result<()> {
        let Some(cover) = cover else {
            return paint(self, bounds, None);
        };
        let tab = self.snapped_bounds(bounds);
        if tab.right <= cover.left || tab.left >= cover.right {
            return paint(self, bounds, None);
        }
        for (left, right, fade) in [
            (tab.left, cover.left, (cover.left, cover.left - TEXT_FADE)),
            (cover.right, tab.right, (cover.right, cover.right + TEXT_FADE)),
        ] {
            if left >= right {
                continue;
            }
            let clip = Rect { left, right, top: 0.0, bottom: HEADER };
            let _clip = self.target.clip(&clip);
            // Retained wallpaper text is replayed on a separate surface.
            let previous = self.scene.as_mut().and_then(|scene| scene.clip.replace(clip));
            let visible = RectDip { x: left, width: right - left, ..bounds };
            let result = paint(self, visible, Some(fade));
            if let Some(scene) = &mut self.scene {
                scene.clip = previous;
            }
            result?;
        }
        Ok(())
    }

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
        // Never cut into a resting neighbor on a densely packed strip.
        let gap = match strip.bounds.as_slice() {
            [first, second, ..] => (second.x - first.x - first.width).clamp(0.0, LIFT_GAP),
            _ => 0.0,
        };
        let motion = header.reorder.frame(
            model, &mut strip, self.width, header.lift, self.now, self.animate,
        );
        self.playing |= motion.playing;
        let lifted = motion.raised;
        let cover = lifted.map(|(_, bounds)| self.snapped_bounds(RectDip {
            x: bounds.x - gap,
            width: bounds.width + 2.0 * gap,
            ..bounds
        }));
        let chrome = self.tab_chrome();
        let mut active_bounds = None;
        let mut indicator_mask = None;
        let mut edit = None;
        let mut active_hover = 0.0;
        for ((id, text), &bounds) in strip.tabs.iter().zip(&strip.bounds) {
            let held = lifted.is_some_and(|(tab, _)| tab == *id);
            let cover = if held { None } else { cover };
            if bounds.width <= 0.0 {
                continue;
            }
            let active = *id == model.active_tab;
            let editing = model
                .title_editing
                .filter(|e| e.target.unwrap_or(model.active_tab) == *id);
            if let Some(editing) = editing {
                edit = Some((bounds, editing.invalid, cover));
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
                indicator_mask = cover;
                active_hover = feedback.hover;
            }
            let rect = Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height);
            if !self.intersects(rect) {
                continue;
            }
            let lift = if held { motion.elevation } else { 0.0 };
            self.behind_lift(bounds, cover, |frame, visible, fade| {
                let mut fill = chrome.fill(feedback.selected, feedback.hover, lift);
                if fade.is_some() {
                    // Dissolve a sliver before it turns into a detached dot.
                    let end = (4.0 * tabview::TAB_RADIUS).min(bounds.width);
                    fill.a *= (2.0 * visible.width / end - 1.0).clamp(0.0, 1.0);
                }
                frame.tab_surface(visible, &chrome, fill)?;
                if frame.needs_text() {
                    let alpha = chrome.text_alpha(feedback.selected, feedback.hover);
                    frame.tab_caption(bounds, text, active, alpha, fade)?;
                }
                Ok(())
            })?;
        }
        self.indicator(
            header,
            active_bounds.filter(|_| !chrome.buttons),
            &chrome,
            active_hover,
            indicator_mask,
        )?;
        self.ink.restore(self.target);
        if let Some((bounds, invalid, cover)) = edit {
            self.behind_lift(bounds, cover, |frame, visible, _| {
                frame.input_chrome_with_focus(visible, tabview::TAB_RADIUS, invalid, Some(chrome.indicator(1.0)))
            })?;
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
        tint: ColorF,
    ) -> Result<()> {
        if tint.a <= 0.0 {
            return Ok(());
        }
        let rect = self.snapped_bounds(chrome.surface_bounds(bounds));
        let radius = tabview::TAB_RADIUS.min(rect.width() * 0.5).min(rect.height() * 0.5);
        let brush = canvas_result(self.target.cached_solid_brush(tint))?;
        self.target.fill_rounded_rect(&RoundedRect::uniform(rect, radius), &*brush);
        Ok(())
    }

    fn tab_caption(
        &mut self,
        area: RectDip,
        text: &str,
        bold: bool,
        alpha: f32,
        fade: Option<(f32, f32)>,
    ) -> Result<()> {
        let format = if bold {
            &self.formats.tab_title_active
        } else {
            &self.formats.tab_title
        };
        let buttons = self.model.tab_style == TabStyle::Button;
        let width = area.width - 2.0 * tabs::title_padding(area.width, buttons);
        let size = (if buttons { width } else { width.max(1.0) }, area.height);
        if text.is_empty() || size.0 <= 0.0 || size.1 <= 0.0 {
            return Ok(());
        }
        let layout = self.cache.borrow_mut().color_text(text, format, size)?;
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
                glyphs: Glyphs::Color { layout, fade },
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
        cover: Option<Rect>,
    ) -> Result<()> {
        let target = active.map(|bounds| tabview::indicator_span(bounds, chrome.glass));
        let (indicator, sliding) = header.slide.sample(target, self.now, self.animate && !header.reorder.active());
        self.playing |= sliding;
        if let (Some(span), Some(bounds)) = (indicator, active) {
            self.behind_lift(bounds, cover, |frame, visible, fade| {
                let mut alpha = chrome.indicator(hover).a;
                let mut span = span;
                if fade.is_some() {
                    let width = (span.1 - span.0).clamp(1.0, TEXT_FADE);
                    span = (span.0.max(visible.x), span.1.min(visible.x + visible.width));
                    alpha *= ((span.1 - span.0) / width).clamp(0.0, 1.0);
                }
                frame.tab_mark(chrome, span, bounds, alpha)
            })?;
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
        // Both color modes share the sliding indicator's pixel-aligned geometry.
        let snap = |x: f32| (x * self.scale).round() / self.scale;
        let x = snap(left);
        let end = snap(right).max(x + 1.0 / self.scale);
        let rect = tabview::indicator_rect(x, bottom, end, self.scale);
        if self.model.tab_underline_accent {
            // The retained ink layer recolors its masks from the wallpaper.
            // Keep a themed underline with the other colored panel controls.
            let [r, g, b] = Palette::unpack_rgb(self.control_palette().accent);
            return tabview::paint_indicator(self.target, rect, ColorF::new(r, g, b, alpha));
        }
        // Neutral indicators follow the destination caption through ink transitions.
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
            if active && !chrome.buttons {
                indicator = Some(bounds);
            }
            if incoming && !chrome.buttons {
                let span = tabview::indicator_span(bounds, chrome.glass);
                self.tab_mark(&chrome, span, bounds, chrome.indicator(0.0).a * 0.48)?;
            }
            self.tab_surface(bounds, &chrome, chrome.preview_fill(active, incoming))?;
            let alpha = chrome.text_alpha(f32::from(active), f32::from(incoming));
            self.tab_caption(bounds, &text, active, alpha, None)?;
        }
        self.indicator(header, indicator, &chrome, 0.0, None)?;
        self.ink.restore(self.target);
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
