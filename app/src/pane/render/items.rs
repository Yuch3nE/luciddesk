//! Visible item feedback, rows, grid labels, empty-state and scrollbars.
use super::{
    Caption, ColorF, Frame, Glyphs, Rect, Result, RoundedRect, Run, canvas_result, list::List,
    viewport::Viewport,
};
use crate::pane::{Item, label, layout, scrollbar::Bar, shell_menu};
use luciddesk_window::controls::motion::{Highlight, Highlights};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Items {
    highlights: Highlights<luciddesk_core::ShellIdentity>,
    columns: Highlights<usize>,
    sizes: HashMap<u64, String>,
}

impl Items {
    pub fn finish_frame(&mut self, header_visible: bool) {
        self.highlights.finish_frame();
        if header_visible {
            self.columns.finish_frame();
        }
    }
}

impl Frame<'_, '_> {
    pub(super) fn items(
        &mut self,
        view: &mut Viewport,
        state: &mut Items,
        budget: usize,
        animate_items: bool,
        menu: bool,
    ) -> Result<()> {
        let (model, grid, target) = (self.model, self.grid, self.target);
        let (w, h) = (self.width, self.height);
        let body = Rect::from_xywh(
            6.0,
            model.content_header(),
            w - 12.0,
            (h - model.horizontal_inset(w) - model.content_header() - 6.0).max(0.0),
        );
        let vertical = Bar::for_grid_at(model, grid, w, h, self.scroll);
        let list = model
            .is_list()
            .then(|| List::new(model, grid.cell_width, vertical.is_some()));
        target.push_clip(&body);
        self.text_clip(body);
        if let Some(list) = &list {
            if model.folder.is_some() && self.clip.is_none_or(|r| r.top <= grid.content_top) {
                self.list_header(list, &mut state.columns)?;
            }
            self.text_clip(Rect {
                top: grid.content_top,
                ..body
            });
            target.push_clip(&Rect::from_xywh(
                0.0,
                grid.content_top,
                w,
                (h - grid.content_top - 6.0).max(0.0),
            ));
        }
        self.visible_items(view, state, list.as_ref(), budget, animate_items, menu)?;
        if list.is_some() {
            self.text_clip(body);
            target.pop_clip();
        }
        if model.items.is_empty() {
            self.empty_state()?;
        }
        self.ink.restore(target);
        target.pop_clip();
        for bar in [vertical, Bar::horizontal(model, w, h)]
            .into_iter()
            .flatten()
        {
            self.scrollbar(bar)?;
        }
        Ok(())
    }

    fn visible_items(
        &mut self,
        view: &mut Viewport,
        state: &mut Items,
        list: Option<&List>,
        mut budget: usize,
        animate_items: bool,
        menu: bool,
    ) -> Result<()> {
        let (model, grid, target) = (self.model, self.grid, self.target);
        let draw_text = self.needs_text();
        let ink = self.contrast.ink();
        let meta = if list.is_some() && model.folder.is_some() && self.scene.is_none() {
            Some(canvas_result(
                target.cached_solid_brush(ColorF::new(ink, ink, ink, 0.64)),
            )?)
        } else {
            None
        };
        let animate_items = animate_items && shell_menu::animate_item_highlights();
        let pad = 3.0 / self.scale;
        let width = (grid.cell_width * self.scale).round() as u32;
        let dpi = (96.0 * self.scale).round() as u32;
        for slot in 0..view.visible_items.len() {
            let (index, x, y) = view.visible_items[slot];
            let y = y + self.content_dy;
            let item = &model.items[index];
            // Animated tracks outside the damage still need to advance. With
            // motion off, finish_frame drops inactive tracks without hashing
            // a Shell path for every unselected item.
            let selected = model.selection.contains(&index);
            let hovered = model.hovered_item == Some(index) && !(selected && menu);
            let feedback = if animate_items || selected || hovered {
                state.highlights.sample(
                    &item.identity,
                    hovered,
                    false,
                    selected,
                    self.now,
                    animate_items,
                )
            } else {
                Highlight::default()
            };
            if feedback.playing {
                self.next.include(grid, x, y, self.scale);
            }
            if self.clip.is_some_and(|r| {
                x > r.right + pad
                    || x + grid.cell_width < r.left - pad
                    || y > r.bottom + pad
                    || y + grid.cell_height < r.top - pad
            }) {
                continue;
            }
            let focus = model.focused && model.selected == Some(index) && !selected;
            let highlight = feedback.hover > 0.0 || feedback.selected > 0.0 || focus;
            let label = if list.is_none()
                && !model.icon_display.icon_only
                && (highlight || (draw_text && model.renaming.as_ref() != Some(&item.identity)))
            {
                Some(label::layout_with_font(
                    &item.label,
                    width,
                    dpi,
                    2,
                    grid.text_scale,
                    &self.formats.family,
                    self.formats.size,
                )?)
            } else {
                None
            };
            if highlight {
                let bounds = if let Some(label) = &label {
                    grid.label_bounds(x, y, label.height / self.scale)
                } else {
                    let mut bounds = model.selection_bounds(grid, index, self.scale);
                    bounds.y += self.content_dy;
                    bounds
                };
                self.highlight(
                    bounds,
                    &feedback,
                    focus,
                    menu,
                    list.is_some_and(|l| l.scrollbar),
                );
            }
            self.icon(view, item, x, y, &mut budget)?;
            if !draw_text {
                continue;
            }
            if let Some(list) = list {
                self.list_row(list, &mut state.sizes, item, x, y, meta.as_deref())?;
            } else if let Some(label) = label
                && model.renaming.as_ref() != Some(&item.identity)
            {
                self.grid_label(item, label, x, y)?;
            }
        }
        Ok(())
    }

    fn text_clip(&mut self, clip: Rect) {
        if let Some(scene) = &mut self.scene {
            scene.clip = Some(clip);
        }
    }

    fn highlight(
        &self,
        bounds: luciddesk_core::RectDip,
        feedback: &Highlight,
        focus_only: bool,
        menu: bool,
        scrollbar: bool,
    ) {
        let (target, scale, model) = (self.target, self.scale, self.model);
        let list = model.is_list();
        let list_scrollbar = list && scrollbar;
        let colors = &self.colors;
        let inset_y = if list { 1.0 } else { 0.0 };
        let right_trim = if list && list_scrollbar { 4.0 } else { 0.0 };
        let rect = Rect::from_xywh(
            bounds.x,
            bounds.y + inset_y,
            (bounds.width - right_trim).max(1.0),
            (bounds.height - inset_y * 2.0).max(1.0),
        );
        let radius = (if list { 4.0_f32 } else { 5.0_f32 }).min(rect.height() * 0.5);
        let shape = RoundedRect {
            rect,
            radius_x: radius,
            radius_y: radius,
        };
        let hot = if model.focused && !menu {
            feedback.hover
        } else {
            0.0
        };
        let normal = if model.focused || menu {
            colors.selected
        } else {
            colors.inactive
        };
        target.fill_highlight(
            &shape,
            colors.hover,
            feedback.hover * (1.0 - feedback.selected),
        );
        target.fill_highlight(&shape, normal, feedback.selected * (1.0 - hot));
        target.fill_highlight(&shape, colors.hot_selected, feedback.selected * hot);
        if focus_only {
            let stroke = 1.0 / scale;
            let inset = stroke * 0.5;
            let left = (rect.left * scale).round() / scale;
            let top = (rect.top * scale).round() / scale;
            let right = (rect.right * scale).round() / scale;
            let bottom = (rect.bottom * scale).round() / scale;
            let stroke_shape = RoundedRect {
                rect: Rect::from_xywh(
                    left + inset,
                    top + inset,
                    ((right - left) - stroke).max(0.0),
                    ((bottom - top) - stroke).max(0.0),
                ),
                radius_x: (radius - inset).max(0.0),
                radius_y: (radius - inset).max(0.0),
            };
            target.draw_rounded_rect(&stroke_shape, colors.focus, stroke);
        }
    }

    fn grid_label(
        &mut self,
        item: &Item,
        label: label::PreparedLabel,
        x: f32,
        y: f32,
    ) -> Result<()> {
        let (grid, scale, target) = (self.grid, self.scale, self.target);
        let hidden = item.details.hidden;
        let item_text = if hidden {
            self.colors.hidden_text
        } else {
            self.colors.text
        };
        let label_x = (x * scale).round() / scale + 2.0;
        let label_y = ((y + grid.icon_size + layout::LABEL_OFFSET) * scale).round() / scale;
        let [left, top, text_w, text_h] = label.text_bounds;
        let label_rect = Rect::from_xywh(label_x, label_y, label.clip_size.0, label.clip_size.1);
        if !self.intersects(label_rect) {
            return Ok(());
        }
        if let Some(scene) = &mut self.scene {
            scene.add(Run {
                probe: [label_x + left, label_y + top, text_w, text_h],
                rect: label_rect,
                alpha: if hidden { 0.68 } else { 1.0 },
                glyphs: Glyphs::Label(label.layout),
            });
        } else {
            self.ink.draw_clipped(
                target,
                [label_x + left, label_y + top, text_w, text_h],
                label_rect,
                if hidden { 0.68 } else { 1.0 },
                item_text,
                |brush| {
                    target.clipped_layout_with_size(
                        &label.layout,
                        label_x,
                        label_y,
                        label.clip_size,
                        brush,
                    );
                    Ok(())
                },
            )?;
        }

        Ok(())
    }

    fn empty_state(&mut self) -> Result<()> {
        let (w, h, grid) = (self.width, self.height, self.grid);
        let (target, model, contrast) = (self.target, self.model, &self.contrast);
        let ink = contrast.ink();
        let list = model.is_list();
        let text = if let Some(status) = &model.folder_status {
            status.as_str()
        } else if model.folder.is_some() {
            if model.loading {
                crate::i18n::text("ui-loading-folder")
            } else {
                crate::i18n::text("ui-this-folder-is-empty")
            }
        } else if model.loading {
            crate::i18n::text("ui-loading-desktop-items")
        } else {
            crate::i18n::text("ui-drag-icons-into-this-group")
        };
        let empty_top = if list && model.folder.is_some() {
            grid.content_top
        } else {
            model.content_header()
        };
        let empty_height = (h - empty_top - 6.0).max(1.0);
        let probe_width = (w - 40.0).clamp(1.0, 180.0);
        let center_y = empty_top + empty_height * 0.5;
        let probe_y = center_y + if empty_height >= 88.0 { 12.0 } else { -14.0 };
        let bounds = if empty_height >= 88.0 {
            let badge_fill = canvas_result(target.cached_solid_brush(ColorF::new(
                ink,
                ink,
                ink,
                if contrast.light_text { 0.06 } else { 0.045 },
            )))?;
            let glyph = canvas_result(target.cached_solid_brush(ColorF::new(ink, ink, ink, 0.50)))?;
            let badge = Rect::from_xywh(((w - 40.0) * 0.5).max(8.0), center_y - 34.0, 40.0, 40.0);
            target.fill_rounded_rect(
                &RoundedRect {
                    rect: badge,
                    radius_x: 20.0,
                    radius_y: 20.0,
                },
                &*badge_fill,
            );
            target.clipped_icon(
                if model.folder.is_some() {
                    "\u{e8b7}"
                } else {
                    "\u{e8f1}"
                },
                &self.formats.empty_icon,
                &badge,
                &glyph,
            );
            Rect::from_xywh(20.0, center_y + 12.0, (w - 40.0).max(1.0), 28.0)
        } else {
            Rect::from_xywh(20.0, empty_top, (w - 40.0).max(1.0), empty_height)
        };
        self.caption(
            [(w - probe_width) * 0.5, probe_y, probe_width, 28.0],
            bounds,
            Caption {
                text,
                format: &self.formats.labels,
                tabular: false,
                alpha: 0.58,
                brush: None,
            },
        )
    }
}
