//! Paint the same tab geometry used by hit testing, without looking up
//! each visible title in the model again.
use super::{
    ColorF, Frame, HEADER, Rect, Result, RoundedRect, canvas_result, chrome::paint_input_chrome,
    header::Header, tabview,
};
use crate::pane::{interface_flags::TabStyle, layout, tabs, theme};
use luciddesk_core::RectDip;
use luciddesk_window::controls::motion::Highlight;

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
        let palette = tabview::TabListChrome::new(&self.contrast);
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
            let (padding, color) = if let Some(chrome) = &chrome {
                self.button_fill(rect, chrome, &feedback)?;
                let alpha = if active {
                    1.0
                } else {
                    0.62 + 0.23 * feedback.hover
                };
                (
                    8.0_f32.min(bounds.width * 0.15),
                    ColorF::new(ink, ink, ink, alpha),
                )
            } else {
                let color = palette.text(feedback.selected.max(feedback.hover));
                (6.0_f32.min(bounds.width * 0.2), color)
            };
            if !self.needs_text() {
                continue;
            }
            let text_width = bounds.width - padding * 2.0;
            let text_rect = Rect::from_xywh(
                rect.left + padding,
                rect.top,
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
            paint_input_chrome(
                self.target,
                bounds,
                if buttons { 5.0 } else { 4.0 },
                self.scale,
                self.contrast.light_text,
                invalid,
            )?;
        }
        if let Some(last) = strip.bounds.last() {
            self.overflow(strip.overflow, last.x + last.width)?;
        }
        Ok(())
    }

    fn button_fill(
        &self,
        rect: Rect,
        chrome: &theme::MaterialChrome,
        feedback: &Highlight,
    ) -> Result<()> {
        let target = self.target;
        let radius = 5.0_f32.min(rect.width() * 0.5);
        let shape = RoundedRect {
            rect,
            radius_x: radius,
            radius_y: radius,
        };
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
        if let Some(scene) = &mut self.scene {
            return scene.tab(self.cache, probe, rect, color.a, text, format);
        }
        let caption = canvas_result(self.target.cached_solid_brush(color))?;
        self.ink
            .draw(self.target, probe, color.a, &caption, |brush| {
                self.target.clipped_color_text(text, format, &rect, brush)
            })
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
        if let (Some((left, right)), Some(bounds)) = (indicator, active) {
            tabview::paint_indicator(
                self.target,
                left,
                bounds.y + bounds.height,
                right,
                1.0,
                color,
            )?;
        }
        Ok(())
    }

    fn merge_preview(&mut self, header: &mut Header) -> Result<()> {
        let model = self.model;
        let palette = tabview::TabListChrome::new(&self.contrast);
        let chrome = (model.tab_style == TabStyle::Button)
            .then(|| theme::material_chrome(model.backdrop, model.dark));
        let mut indicator = None;
        for (text, incoming, active, bounds) in tabs::merge_strip(model, self.width) {
            let emphasized = active || incoming;
            let (padding, color, bold) = if let Some(chrome) = &chrome {
                self.preview_button(bounds, chrome, active, incoming)?;
                let ink = self.contrast.ink();
                let color = ColorF::new(ink, ink, ink, if emphasized { 1.0 } else { 0.85 });
                (12.0, color, false)
            } else {
                if active {
                    indicator = Some(bounds);
                }
                let color = palette.text(if emphasized { 1.0 } else { 0.0 });
                (6.0_f32.min(bounds.width * 0.2), color, active)
            };
            let rect = Rect::from_xywh(
                bounds.x + padding,
                bounds.y,
                (bounds.width - padding * 2.0).max(1.0),
                bounds.height,
            );
            self.tab_caption(bounds, rect, &text, bold, color)?;
            if chrome.is_none() && incoming {
                let (left, right) = tabview::indicator_span(bounds);
                tabview::paint_indicator(
                    self.target,
                    left,
                    bounds.y + bounds.height,
                    right,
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
        let snap = |v: f32| (v * scale).round() / scale;
        let left = snap(bounds.x);
        let top = snap(bounds.y);
        let right = snap(bounds.x + bounds.width);
        let bottom = snap(bounds.y + bounds.height);
        let rect = Rect::from_xywh(
            left + inset,
            top + inset,
            ((right - left) - stroke).max(1.0),
            ((bottom - top) - stroke).max(1.0),
        );
        let radius = 5.0_f32.min(rect.height() * 0.5);
        let shape = RoundedRect {
            rect,
            radius_x: radius,
            radius_y: radius,
        };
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
