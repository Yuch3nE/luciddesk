//! Draw the search bar, status, results and footer inside the pane's active clip.
use super::*;
use crate::pane::canvas::{inside_edge, snap_rect};
use windows::canvas::{Brush, ColorF, Rect, RoundedRect};

impl Frame<'_, '_> {
    pub(super) fn paint(&mut self) -> windows::core::Result<()> {
        self.input()?;
        if self.state.query.is_empty() {
            return Ok(());
        }
        self.divider(TOP);
        if self.state.entries.is_empty() {
            self.empty()?;
        } else {
            self.rows()?;
            self.footer()?;
            self.scrollbar();
        }
        Ok(())
    }

    fn snap(&self, y: f32) -> f32 {
        (y * self.scale).round() / self.scale
    }

    fn divider(&self, y: f32) {
        self.target.fill_rect(
            &Rect::from_xywh(6.0, self.snap(y), (self.width - 12.0).max(0.0), self.pixel),
            self.style.line,
        );
    }

    fn select_ink(&mut self, bounds: [f32; 4], alpha: f32, secondary: bool) -> f32 {
        let base = if secondary { alpha } else { 1.0 };
        let style = &self.style;
        let (shadow, adjusted) = self.wallpaper.style(bounds, base, style.auto_shadow && style.light_text);
        let alpha = if secondary { adjusted } else { alpha };
        let local = shadow.or_else(|| (style.auto_shadow && style.is_glass).then_some(style.default_shadow));
        self.target.select_text_shadow_scaled(style.ink, local, alpha);
        alpha
    }

    fn label(&mut self, bounds: [f32; 4], alpha: f32) -> windows::core::Result<Rc<Brush>> {
        let alpha = self.select_ink(bounds, alpha, true);
        let ink = self.style.ink;
        self.target.cached_solid_brush(ColorF::new(ink, ink, ink, alpha))
    }

    fn paint_action(
        &self,
        r: RectDip,
        pressed: bool,
        hover: f32,
        alpha: f32,
        icon: &str,
        format: &TextFormat,
    ) -> windows::core::Result<()> {
        let target = self.target;
        target.fill_highlight(
            &RoundedRect::uniform(
                Rect::from_xywh(r.x, r.y, r.width, r.height),
                self.style.action_radius.min(r.height * 0.5),
            ),
            self.style.action_hover,
            hover,
        );
        let glyph =
            target.cached_solid_brush(ColorF::new(self.style.ink, self.style.ink, self.style.ink, alpha))?;
        let icon_rect = Rect::from_xywh(r.x, r.y + if pressed { 0.5 } else { 0.0 }, r.width, r.height);
        target.clipped_icon(icon, format, &icon_rect, &glyph);
        Ok(())
    }

    fn input(&mut self) -> windows::core::Result<()> {
        let w = self.width;
        let state = self.state;
        let target = self.target;
        let hwnd = self.hwnd;
        let search_icon_rect = Rect::from_xywh(14.0, 0.0, 24.0, TOP);
        let search_icon_alpha = if self.input_focused {
            if self.style.is_glass { 0.94 } else { 0.84 }
        } else if self.style.is_glass {
            if self.style.light_text { 0.82 } else { 0.76 }
        } else if self.style.light_text {
            0.62
        } else {
            self.style.subtle_alpha
        };
        let search_icon_brush = target.cached_solid_brush(ColorF::new(
            self.style.ink,
            self.style.ink,
            self.style.ink,
            search_icon_alpha,
        ))?;
        // Keep placeholder and icon shadows proportional to their glyph alpha
        // and sampled locally over the search input bar.
        self.select_ink([14., 0., 24., TOP], search_icon_alpha, false);
        if let Some(angle) = self.activity {
            target.rotated_icon(
                motion::ACTIVITY_GLYPH,
                &self.content.search_icon,
                &search_icon_rect,
                &search_icon_brush,
                angle,
            );
        } else {
            target.clipped_icon(
                crate::pane::control_style::SEARCH_ICON,
                &self.content.search_icon,
                &search_icon_rect,
                &search_icon_brush,
            );
        }
        let input_len = unsafe { GetWindowTextLengthW(edit(hwnd)) };
        if input_len == 0 {
            let area = [44., 0., (w - 90.).max(1.), TOP];
            let placeholder = self.label(area, self.style.subtle_alpha)?;
            target.clipped_text(
                crate::i18n::text("ui-search-local-files"),
                &self.content.text.placeholder,
                &Rect::from_xywh(44.0, 0.0, (w - 90.0).max(0.0), TOP),
                &placeholder,
            );
        } else if let Some(r) = action_rect(Action::Clear, w) {
            let hot = state.hovered_action == Some(Action::Clear);
            let pressed = hot && self.pointer_down;
            let feedback =
                self.content.buttons.sample(&Action::Clear, hot, pressed, false, self.now, self.animate);
            self.playing |= feedback.playing;
            let alpha = (0.56 + 0.40 * feedback.hover - if pressed { 0.16 } else { 0.0 }).clamp(0.4, 1.0);
            self.select_ink([r.x, r.y, r.width, r.height], alpha, false);
            self.paint_action(
                r,
                pressed,
                feedback.hover,
                alpha,
                crate::pane::control_style::CLEAR_ICON,
                &self.content.clear_icon,
            )?;
        }
        Ok(())
    }

    fn empty(&mut self) -> windows::core::Result<()> {
        let w = self.width;
        let state = self.state;
        let target = self.target;
        let title = if state.failed {
            crate::i18n::text("ui-search-unavailable")
        } else if state.busy {
            crate::i18n::text("ui-searching")
        } else {
            crate::i18n::text("ui-no-matching-files")
        };
        let detail = if state.failed {
            state.status.as_deref().unwrap_or(crate::i18n::text("ui-please-try-again"))
        } else if state.busy {
            crate::i18n::text("ui-searching-the-local-file-index")
        } else {
            crate::i18n::text("ui-try-shorter-keywords-or-check-your-filters")
        };
        if state.failed {
            let status_area = [18.0, TOP + 12.0, (w - 36.0).max(1.0), 42.0];
            self.select_ink(status_area, 1., false);
            target.clipped_icon(
                crate::pane::control_style::WARNING,
                &self.content.search_icon,
                &Rect::from_xywh(18.0, TOP + 12.0, 18.0, 22.0),
                self.style.warning,
            );
            target.clipped_text(
                title,
                &self.content.text.status_title,
                &Rect::from_xywh(42.0, TOP + 12.0, (w - 60.0).max(0.0), 22.0),
                self.style.text,
            );
            let detail_brush = self.label(status_area, self.style.dim_alpha)?;
            target.clipped_text(
                detail,
                &self.content.text.path,
                &Rect::from_xywh(18.0, TOP + 35.0, (w - 36.0).max(0.0), 19.0),
                &detail_brush,
            );
            let action = Action::Retry;
            if let Some(r) = action_rect(action, w) {
                let rect = Rect::from_xywh(r.x, r.y, r.width, r.height);
                let hot = state.hovered_action == Some(action);
                let feedback = self.content.buttons.sample(
                    &action,
                    hot,
                    hot && self.pointer_down,
                    false,
                    self.now,
                    self.animate,
                );
                self.playing |= feedback.playing;
                let shape = RoundedRect::uniform(rect, self.style.action_radius.min(rect.height() * 0.5));
                target.fill_highlight(&shape, self.style.hovered, 1.0 - feedback.hover);
                target.fill_highlight(&shape, self.style.selected, feedback.hover);
                let grad = self.style.palette.elevation_gradient(
                    luciddesk_ui::control_style::ElevationKind::Control,
                    feedback.hover,
                    if hot && self.pointer_down { 1.0 } else { 0.0 },
                );
                target.draw_elevation_border(&shape, grad, matches!(feedback.hover, 0.0 | 1.0), self.pixel);
                self.select_ink([r.x, r.y, r.width, r.height], 1., false);
                target.clipped_text(
                    crate::i18n::text("ui-retry-f5"),
                    &self.content.text.button,
                    &Rect::from_xywh(r.x + 6.0, r.y, (r.width - 12.0).max(0.0), r.height),
                    self.style.text,
                );
            }
        } else {
            let empty_area = [18.0, TOP + 27.0, (w - 36.0).max(1.0), 42.0];
            let badge = Rect::from_xywh(18.0, TOP + 31.0, 34.0, 34.0);
            target.fill_rounded_rect(&RoundedRect::uniform(badge, 17.0), self.style.hovered);
            self.select_ink(
                [badge.left, badge.top, badge.width(), badge.height()],
                self.style.dim_alpha * 0.75,
                false,
            );
            if let Some(angle) = self.activity {
                target.rotated_icon(
                    motion::ACTIVITY_GLYPH,
                    &self.content.search_icon,
                    &badge,
                    self.style.dim,
                    angle,
                );
            } else {
                target.clipped_icon(
                    crate::pane::control_style::SEARCH_ICON,
                    &self.content.search_icon,
                    &badge,
                    self.style.dim,
                );
            }
            self.select_ink(empty_area, 1., false);
            target.clipped_text(
                title,
                &self.content.text.status_title,
                &Rect::from_xywh(62.0, TOP + 27.0, (w - 80.0).max(0.0), 21.0),
                self.style.text,
            );
            let detail_brush = self.label(empty_area, self.style.dim_alpha)?;
            target.clipped_text(
                detail,
                &self.content.text.path,
                &Rect::from_xywh(62.0, TOP + 49.0, (w - 80.0).max(0.0), 19.0),
                &detail_brush,
            );
        }
        Ok(())
    }

    fn rows(&mut self) -> windows::core::Result<()> {
        let w = self.width;
        let state = self.state;
        let target = self.target;
        let hwnd = self.hwnd;
        let item_menu = crate::pane::shell_menu::owns_item_menu(hwnd);
        let animate_rows = self.animate && crate::pane::shell_menu::animate_item_highlights();
        let has_scrollbar = state.entries.len() > state.visible_rows;
        let row_width = (w - if has_scrollbar { 16.0 } else { 12.0 }).max(0.0);
        for (row, entry) in state.entries.iter().enumerate().skip(state.scroll).take(state.visible_rows) {
            let y = row_top(row, state.scroll);
            let is_selected = state.selection.contains(&row);
            let is_focused = state.focused == Some(row);
            let feedback = self.content.rows.sample(
                &entry.path,
                state.hovered == Some(row) && !(is_selected && item_menu),
                false,
                is_selected,
                self.now,
                animate_rows,
            );
            self.playing |= feedback.playing;
            let card_rect = snap_rect(Rect::from_xywh(6.0, y + 1.0, row_width, ROW - 2.0), self.scale);
            let row_r = self.style.row_radius.min(card_rect.height() * 0.5);
            let shape = RoundedRect::uniform(card_rect, row_r);
            let hot = if is_selected && !item_menu { feedback.hover } else { 0.0 };
            target.fill_highlight(&shape, self.style.hovered, feedback.hover * (1.0 - feedback.selected));
            target.fill_highlight(&shape, self.style.selected, feedback.selected * (1.0 - hot));
            target.fill_highlight(&shape, self.style.hot_selected, feedback.selected * hot);
            let border_color = if is_focused && is_selected && self.list_focused {
                Some(ColorF::new(
                    self.style.ink,
                    self.style.ink,
                    self.style.ink,
                    if self.style.light_text { 0.18 } else { 0.15 },
                ))
            } else if feedback.selected > 0.01 {
                self.style.border.map(|c| ColorF::new(c.r, c.g, c.b, c.a * feedback.selected))
            } else {
                None
            };
            if let Some(color) = border_color {
                let rim_brush = target.cached_solid_brush(color)?;
                let inset = self.pixel * 0.5;
                target.draw_rounded_rect(
                    &RoundedRect::uniform(
                        Rect::from_xywh(
                            card_rect.left + inset,
                            card_rect.top + inset,
                            (row_width - self.pixel).max(0.0),
                            (ROW - 2.0 - self.pixel).max(0.0),
                        ),
                        (row_r - inset).max(0.0),
                    ),
                    &*rim_brush,
                    self.pixel,
                );
            }
            if is_focused && is_selected {
                if feedback.selected > 0.0 {
                    target.fill_highlight(
                        &RoundedRect::uniform(Rect::from_xywh(8.0, y + 14.0, 3.0, 20.0), 1.5),
                        self.style.accent,
                        feedback.selected,
                    );
                }
            } else if is_focused && !is_selected && self.list_focused {
                // Ctrl+navigation moves focus without changing selection.
                // Keep that keyboard target clearly visible on unselected rows.
                target.draw_rounded_rect(
                    &inside_edge(card_rect, row_r, self.pixel),
                    self.style.accent,
                    self.pixel,
                );
            }
            let show_actions = !state.replacing && (state.hovered == Some(row) || is_focused);
            if show_actions {
                self.row_actions(row, entry, y, animate_rows)?;
            }
            let name = entry.path.file_name().unwrap_or(entry.path.as_os_str()).to_string_lossy();
            let parent = entry.path.parent().unwrap_or(&entry.path).to_string_lossy();
            let path = parent;
            let slot = Rect::from_xywh(17.0, y + 12.0, 24.0, 24.0);
            if let Some(bitmap) = self.content.file_icons.bitmap(entry, self.icon_size, |pixels| {
                target.create_bitmap(&pixels.data, pixels.width, pixels.height)
            })? {
                target.draw_bitmap(bitmap, &slot, 1.0);
            } else {
                target.clipped_icon(
                    if entry.folder {
                        crate::pane::control_style::FOLDER
                    } else {
                        crate::pane::control_style::DOCUMENT
                    },
                    &self.content.fallback_icon,
                    &slot,
                    if entry.folder { self.style.folder_icon } else { self.style.accent },
                );
            }
            if self.shortcut_arrows && !entry.folder && crate::pane::shortcut::has_extension(&entry.path) {
                self.content.arrow.draw(target, slot, self.scale, false)?;
            }
            let right_pad = if show_actions {
                if w >= 400.0 { 84.0 } else { 50.0 }
            } else if has_scrollbar {
                20.0
            } else {
                16.0
            };
            let text_width = (w - 50.0 - right_pad).max(0.0);
            let title_alpha = if state.replacing { self.style.dim_alpha } else { 1.0 };
            let title = self.label([50., y + 5., text_width.max(1.), 20.], title_alpha)?;
            target.clipped_cached_text(
                &name,
                &self.content.text.name,
                &Rect::from_xywh(50.0, y + 5.0, text_width, 20.0),
                &title,
            );
            let path_brush = self.label([50., y + 25., text_width.max(1.), 17.], self.style.dim_alpha)?;
            target.clipped_cached_text(
                &path,
                &self.content.text.path,
                &Rect::from_xywh(50.0, y + 25.0, text_width, 17.0),
                &path_brush,
            );
        }
        Ok(())
    }

    fn row_actions(&mut self, row: usize, entry: &Entry, y: f32, animate_rows: bool) -> windows::core::Result<()> {
        let w = self.width;
        let state = self.state;
        for (index, button) in [RowAction::Location, RowAction::More].into_iter().enumerate() {
            let Some(r) = row_action_rect(button, w, y) else {
                continue;
            };
            let hot = state.hovered_row_action == Some((row, button));
            let pressed = hot && self.pointer_down;
            let feedback =
                self.content.row_buttons[index].sample(&entry.path, hot, pressed, false, self.now, animate_rows);
            self.playing |= feedback.playing;
            let alpha = (0.54 + 0.42 * feedback.hover - if pressed { 0.16 } else { 0.0 }).clamp(0.38, 1.0);
            let icon = if button == RowAction::More {
                crate::pane::control_style::MORE_ICON
            } else {
                crate::pane::control_style::FOLDER
            };
            self.select_ink([r.x, r.y, r.width, r.height], alpha, false);
            self.paint_action(r, pressed, feedback.hover, alpha, icon, &self.content.action_icon)?;
        }
        Ok(())
    }

    fn footer(&mut self) -> windows::core::Result<()> {
        let w = self.width;
        let state = self.state;
        let target = self.target;
        let y = self.height - FOOTER;
        let footer_area = [14.0, y + 1.0, (w - 28.0).max(1.0), FOOTER - 2.0];
        self.divider(y);
        let hint = if w >= 420.0 && !state.replacing && state.selection.len() == 1 {
            let preview = crate::pane::peek::settings();
            if preview.enabled {
                crate::i18n::format(
                    "search-footer-open-preview",
                    &[
                        ("open_key", "Enter".to_owned()),
                        ("preview_key", crate::pane::peek::shortcut_label(&preview)),
                    ],
                )
            } else {
                crate::i18n::format("search-footer-open", &[("open_key", "Enter".to_owned())])
            }
        } else {
            String::new()
        };
        let estimated = hint.chars().map(|c| if u32::from(c) >= 0x2E80 { 16.0 } else { 8.5 }).sum::<f32>() + 16.0;
        let hint_width = if hint.is_empty() { 0.0 } else { estimated.clamp(200.0, (w * 0.5).min(360.0)) };
        if hint_width > 0.0 {
            let area = [w - hint_width - 14., y + 1., hint_width, FOOTER - 2.];
            let hint_brush = self.label(area, self.style.subtle_alpha)?;
            target.clipped_text(
                &hint,
                &self.content.text.footer_hint,
                &Rect::from_xywh(w - hint_width - 14.0, y + 1.0, hint_width, FOOTER - 2.0),
                &hint_brush,
            );
        }
        let footer = self.label(footer_area, if state.failed { 1. } else { self.style.dim_alpha })?;
        target.clipped_tabular_text(
            &state.footer(),
            &self.content.text.footer,
            &Rect::from_xywh(
                14.0,
                y + 1.0,
                (w - 28.0 - if hint_width > 0.0 { hint_width + 8.0 } else { 0.0 }).max(0.0),
                FOOTER - 2.0,
            ),
            if state.failed { self.style.accent_ink } else { &footer },
        );
        Ok(())
    }

    fn scrollbar(&self) {
        let w = self.width;
        let state = self.state;
        let target = self.target;
        if let Some(track) = luciddesk_ui::controls::ScrollTrack::for_items(
            TOP + 6.0,
            self.height - TOP - FOOTER - 12.0,
            state.visible_rows,
            state.entries.len().saturating_sub(state.visible_rows),
            state.scroll as f32,
            24.0,
        ) {
            target.fill_rounded_rect(
                &RoundedRect::uniform(Rect::from_xywh(w - 6.5, track.thumb_start, 3.0, track.thumb_length), 1.5),
                self.style.scrollbar,
            );
        }
    }
}
