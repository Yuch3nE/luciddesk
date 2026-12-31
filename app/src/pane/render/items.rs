//! Visible item feedback, rows, grid labels, empty-state and scrollbars.
use luciddesk_window::control_style as icon;
use super::{
    Caption, ColorF, Frame, Glyphs, Rect, Result, RoundedRect, Run, list::List,
    viewport::Viewport,
};
use crate::pane::canvas::{inside_edge, snap_rect};
use crate::pane::{Item, label, layout, scrollbar::Bar, shell_menu};
use hashlink::LinkedHashMap;
use luciddesk_window::controls::motion::{Highlight, Highlights};

#[derive(Default)]
pub(super) struct Items {
    highlights: Highlights<luciddesk_core::ShellIdentity>,
    columns: Highlights<usize>,
    sizes: LinkedHashMap<u64, String>,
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
        animate_items: bool,
    ) -> Result<()> {
        let (model, grid, target) = (self.model, self.layout.grid, self.target);
        let (w, h) = (self.width, self.height);
        let body = Rect::from_xywh(
            6.0,
            layout::HEADER,
            w - 12.0,
            (h - model.horizontal_inset(w) - layout::HEADER - 6.0).max(0.0),
        );
        let vertical = Bar::for_grid_at(model, grid, w, h, self.layout.scroll);
        let list = model
            .is_list()
            .then(|| List::new(model, grid.cell_width, vertical.is_some()));
        let body_clip = target.clip(&body);
        self.text_clip(body);
        if let Some(list) = &list
            && model.folder.is_some()
            && self.clip.is_none_or(|r| r.top <= grid.content_top)
        {
            self.list_header(list, &mut state.columns)?;
        }
        if model.items.is_empty() {
            self.empty_state()?;
        } else if !view.visible_items.is_empty() {
            let _rows = list.as_ref().map(|_| {
                let rows = Rect {
                    top: grid.content_top.min(body.bottom),
                    ..body
                };
                self.text_clip(rows);
                target.clip(&rows)
            });
            self.visible_items(view, state, list.as_ref(), animate_items)?;
        }
        self.ink.restore(target);
        drop(body_clip);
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
        animate_items: bool,
    ) -> Result<()> {
        let (model, grid) = (self.model, self.layout.grid);
        let draw_text = self.needs_text();
        let animate_items = animate_items && shell_menu::animate_item_highlights();
        let draw_labels = list.is_none() && !model.icon_display.icon_only;
        let pad = 3.0 / self.scale;
        let width = (grid.cell_width * self.scale).round() as u32;
        let dpi = (96.0 * self.scale).round() as u32;
        for slot in 0..view.visible_items.len() {
            let (index, x, y) = view.visible_items[slot];
            let y = y + self.layout.content_dy;
            let item = &model.items[index];
            // Animated tracks outside the damage still need to advance. With
            // motion off, finish_frame drops inactive tracks without hashing
            // a Shell path for every unselected item.
            let selected = model.selection.contains(&index);
            let hovered = model.hovered_item == Some(index) && !(selected && self.item_menu_active);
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
            let draw_label =
                draw_labels && draw_text && model.renaming.as_ref() != Some(&item.identity);
            let label = if (highlight && draw_labels) || draw_label {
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
                    bounds.y += self.layout.content_dy;
                    bounds
                };
                self.highlight(bounds, &feedback, focus, list.is_some_and(|l| l.scrollbar));
            }
            self.icon(view, item, x, y)?;
            if !draw_text {
                continue;
            }
            if let Some(list) = list {
                self.list_row(list, &mut state.sizes, item, x, y)?;
            } else if draw_label && let Some(label) = label {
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
        scrollbar: bool,
    ) {
        let (target, scale, model) = (self.target, self.scale, self.model);
        let list = model.is_list();
        let colors = &self.colors;
        let inset_y = if list { 1.0 } else { 0.0 };
        let right_trim = if scrollbar { 4.0 } else { 0.0 };
        let rect = Rect::from_xywh(
            bounds.x,
            bounds.y + inset_y,
            (bounds.width - right_trim).max(1.0),
            (bounds.height - inset_y * 2.0).max(1.0),
        );
        let outer_radius =
            crate::pane::interface_flags::effective_panel_radius(model.options.corner_radius);
        let radius =
            crate::pane::theme::selection_radius(outer_radius, list).min(rect.height() * 0.5);
        let shape = RoundedRect::uniform(rect, radius);
        let hot = if model.focused && !self.item_menu_active {
            feedback.hover
        } else {
            0.0
        };
        let normal = if model.focused || self.item_menu_active {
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
            let edge = inside_edge(snap_rect(rect, scale), radius, stroke);
            target.draw_rounded_rect(&edge, colors.focus, stroke);
        }
    }

    fn grid_label(
        &mut self,
        item: &Item,
        label: label::PreparedLabel,
        x: f32,
        y: f32,
    ) -> Result<()> {
        let (grid, scale) = (self.layout.grid, self.scale);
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
        self.run(
            Run {
                probe: [label_x + left, label_y + top, text_w, text_h],
                rect: label_rect,
                alpha: if hidden { 0.68 } else { 1.0 },
                glyphs: Glyphs::Label(label.layout),
            },
            Some(item_text),
        )
    }

    fn empty_state(&mut self) -> Result<()> {
        let (w, h, grid) = (self.width, self.height, self.layout.grid);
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
            layout::HEADER
        };
        let empty_height = (h - empty_top - 6.0).max(1.0);
        let probe_width = (w - 40.0).clamp(1.0, 180.0);
        let center_y = empty_top + empty_height * 0.5;
        let probe_y = center_y + if empty_height >= 88.0 { 12.0 } else { -14.0 };
        let bounds = if empty_height >= 88.0 {
            let badge_fill = target.cached_solid_brush(ColorF::new(
                ink,
                ink,
                ink,
                if contrast.light_text { 0.06 } else { 0.045 },
            ))?;
            let glyph = target.cached_solid_brush(ColorF::new(ink, ink, ink, 0.50))?;
            let badge = Rect::from_xywh(((w - 40.0) * 0.5).max(8.0), center_y - 34.0, 40.0, 40.0);
            target.fill_rounded_rect(&RoundedRect::uniform(badge, 20.0), &*badge_fill);
            target.clipped_icon(
                if model.folder.is_some() {
                    icon::FOLDER
                } else {
                    icon::LIBRARY_ICON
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
                alpha: if self.contrast.light_text {
                    0.58
                } else if self.material.base() == luciddesk_core::Backdrop::LiquidGlass {
                    crate::pane::theme::GLASS_HINT_ALPHA
                } else {
                    crate::pane::theme::DARK_INK_HINT_ALPHA
                },
                brush: None,
            },
        )
    }
}
