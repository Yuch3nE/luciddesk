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

impl Frame<'_, '_> {
    pub(super) fn tabs(&mut self, header: &mut Header) -> Result<()> {
        let model = self.model;
        if !model.merge_preview.is_empty() {
            return self.merge_preview(header);
        }
        if model.tabs.len() < 2 {
            header.slide.sample(None, self.now, false);
            return Ok(());
        }
        let strip = tabs::visible_strip(model, self.width, model.tab_left_aligned);
        let buttons = model.tab_style == TabStyle::Button;
        let chrome = buttons.then(|| theme::material_chrome(model.backdrop, model.dark));
        let controls = self.control_palette();
        let palette = tabview::TabListChrome::new(&self.contrast, &controls);
        let mut active_bounds = None;
        let mut edit = None;
        let mut active_hover = 0.0;
        let ink = self.contrast.ink();
        for ((id, text), &bounds) in strip.tabs.iter().zip(&strip.bounds) {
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
                model.hovered_tab == Some(*id),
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
            let (color, y_offset) = if let Some(chrome) = &chrome {
                self.button_fill(bounds, chrome, &controls, &feedback)?;
                let alpha = if active {
                    1.0
                } else {
                    0.62 + 0.26 * feedback.hover
                };
                (ColorF::new(ink, ink, ink, alpha), 0.0)
            } else {
                self.tab_hover_chrome(bounds, &palette, active, &feedback)?;
                let color = palette.text(feedback.selected, feedback.hover);
                (color, -1.0)
            };
            if !self.needs_text() {
                continue;
            }
            let padding = tabs::title_padding(bounds.width, buttons);
            let text_width = bounds.width - padding * 2.0;
            let text_rect = Rect::from_xywh(
                rect.left + padding,
                rect.top + y_offset,
                if buttons {
                    text_width
                } else {
                    text_width.max(1.0)
                },
                bounds.height,
            );
            self.tab_caption(bounds, text_rect, text, active, color)?;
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
        if let Some(last) = strip.bounds.last() {
            self.overflow(strip.overflow, last.x + last.width)?;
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
                INDICATOR_BOTTOM,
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
        rect: Rect,
        text: &str,
        bold: bool,
        color: ColorF,
    ) -> Result<()> {
        let probe = [area.x, area.y, area.width, area.height];
        let format = if bold {
            &self.formats.tab_title_active
        } else {
            &self.formats.tab_title
        };
        let size = (rect.width(), rect.height());
        if text.is_empty() || size.0 <= 0.0 || size.1 <= 0.0 {
            return Ok(());
        }
        let layout = self.cache.borrow_mut().color_text(text, format, size)?;
        self.run(
            Run {
                probe,
                rect,
                alpha: color.a,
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
        let (indicator, sliding) = header.slide.sample(target, self.now, self.animate);
        self.playing |= sliding;
        if let (Some((left, right)), Some(_)) = (indicator, active) {
            tabview::paint_indicator(
                self.target,
                left,
                INDICATOR_BOTTOM,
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
            let padding = tabs::title_padding(bounds.width, chrome.is_some());
            let (color, bold, y_offset) = if let Some(chrome) = &chrome {
                self.preview_button(bounds, chrome, active, incoming)?;
                let ink = self.contrast.ink();
                let color = ColorF::new(ink, ink, ink, if emphasized { 1.0 } else { 0.85 });
                (color, false, 0.0)
            } else {
                if active {
                    indicator = Some(bounds);
                }
                let color = palette.text(if active { 1.0 } else { 0.0 }, if incoming { 1.0 } else { 0.0 });
                (color, active, -1.0)
            };
            let rect = Rect::from_xywh(
                bounds.x + padding,
                bounds.y + y_offset,
                (bounds.width - padding * 2.0).max(1.0),
                bounds.height,
            );
            self.tab_caption(bounds, rect, &text, bold, color)?;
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
