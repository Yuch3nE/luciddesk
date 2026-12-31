//! Column geometry is computed once per frame for headers and rows.
use luciddesk_window::control_style as icon;
use super::{Caption, Frame, Glyphs, Rect, Result, RoundedRect, Run};
use crate::pane::{GroupModel, Item, columns, folder, layout};
use hashlink::LinkedHashMap;
use luciddesk_api::FolderColumn;
use luciddesk_window::controls::motion::Highlights;

pub(super) struct List {
    boundaries: [f32; 5],
    cells: [Option<Cell>; 4],
    pub scrollbar: bool,
}

struct Cell {
    field: FolderColumn,
    left: f32,
    width: f32,
}

impl List {
    pub fn new(model: &GroupModel, width: f32, scrollbar: bool) -> Self {
        let boundaries = model.list_columns(width);
        let cells = std::array::from_fn(|index| {
            let field = columns::ORDER[index];
            if field != FolderColumn::Name
                && (model.folder.is_none() || model.folder_visible_columns & (1 << index) == 0)
            {
                return None;
            }
            let (inset, right) = match field {
                FolderColumn::Name => (0.0, 8.0),
                FolderColumn::Size if scrollbar => (8.0, 16.0),
                _ => (8.0, 8.0),
            };
            Some(Cell {
                field,
                left: boundaries[index] + inset,
                width: (boundaries[index + 1] - boundaries[index] - inset - right).max(1.0),
            })
        });
        Self {
            boundaries,
            cells,
            scrollbar,
        }
    }
}

fn size_label<'a>(cache: &'a mut LinkedHashMap<u64, String>, item: &Item) -> &'a str {
    if item.details.folder {
        return "";
    }
    let Some(bytes) = item.details.size else {
        return "—";
    };
    if cache.len() >= 512 && !cache.contains_key(&bytes) {
        cache.pop_front();
    }
    cache
        .entry(bytes)
        .or_insert_with(|| folder::size_text(Some(bytes), false))
}

impl Frame<'_, '_> {
    pub(super) fn list_header(
        &mut self,
        list: &List,
        highlights: &mut Highlights<usize>,
    ) -> Result<()> {
        let model = self.model;
        let target = self.target;
        let grid = self.layout.grid;
        let scale = self.scale;
        let top = grid.content_top - layout::LIST_HEADER;
        let mut previous_hover = None;
        for (index, cell) in list.cells.iter().enumerate() {
            let Some(cell) = cell else { continue };
            let feedback = highlights.sample(
                &index,
                model.hovered_column == Some(index),
                false,
                false,
                self.now,
                self.animate,
            );
            self.playing |= feedback.playing;
            if previous_hover.is_some_and(|hover| hover <= 0.25) && feedback.hover <= 0.25 {
                let x = ((layout::PADDING + list.boundaries[index]) * scale).round() / scale;
                target.fill_rect(
                    &Rect::from_xywh(x, top + 7.0, 1.0 / scale, layout::LIST_HEADER - 14.0),
                    self.colors.divider,
                );
            }
            previous_hover = Some(feedback.hover);
            let hover = feedback.hover;
            if hover > 0.0 {
                let outer_radius =
                    crate::pane::interface_flags::effective_panel_radius(model.options.corner_radius);
                let pill_radius = crate::pane::theme::selection_radius(outer_radius, true);
                let left = if cell.field == FolderColumn::Name {
                    layout::PADDING
                } else {
                    layout::PADDING + list.boundaries[index] + 2.0
                };
                let right = layout::PADDING + list.boundaries[index + 1]
                    - if cell.field == FolderColumn::Size && list.scrollbar {
                        4.0
                    } else {
                        2.0
                    };
                let pill = Rect::from_xywh(
                    left,
                    top + 3.0,
                    (right - left).max(0.0),
                    layout::LIST_HEADER - 6.0,
                );
                target.fill_highlight(
                    &RoundedRect::uniform(pill, pill_radius.min(pill.height() * 0.5)),
                    self.colors.hover,
                    hover,
                );
            }
            if self.needs_text() {
                self.column(index, cell, top, hover)?;
            }
        }
        self.divider(grid.content_top);
        Ok(())
    }

    fn column(&mut self, column: usize, cell: &Cell, top: f32, hover: f32) -> Result<()> {
        let model = self.model;
        let field = cell.field;
        let name = columns::label(field);
        let left = layout::PADDING + cell.left;
        let available = cell.width;
        let sorted = model.folder_sort.0 as usize == column && available >= 30.0;
        let glass = self.material.base() == luciddesk_core::Backdrop::LiquidGlass;
        let header_alpha = if sorted {
            if glass { 0.92 } else { 0.90 }
        } else if glass {
            crate::pane::theme::GLASS_HINT_ALPHA + 0.18 * hover
        } else if !self.contrast.light_text {
            crate::pane::theme::DARK_INK_HINT_ALPHA + 0.18 * hover
        } else {
            0.60 + 0.26 * hover
        };
        let label_width = self.formats.column_label_widths[column];
        let probe_width = label_width.min(available);
        let probe_left = if field == FolderColumn::Size {
            left + available - probe_width
        } else {
            left
        };
        let size_column = field == FolderColumn::Size;
        let text_width = if sorted { available - 18.0 } else { available };
        let text_left = if sorted && size_column {
            left + 18.0
        } else {
            left
        };
        let format = if size_column {
            &self.formats.trailing_text
        } else {
            &self.formats.details
        };
        let bounds = Rect::from_xywh(text_left, top, text_width, layout::LIST_HEADER);
        self.caption(
            [probe_left, top, probe_width, layout::LIST_HEADER],
            bounds,
            Caption {
                text: name,
                format,
                tabular: false,
                alpha: header_alpha,
                brush: None,
            },
        )?;
        if sorted {
            let label_width = label_width.min(text_width);
            let icon_left = if size_column {
                (text_left + text_width - label_width - 18.0).max(left)
            } else {
                left + label_width + 4.0
            };
            let run = Run {
                probe: [icon_left, top, 14.0, layout::LIST_HEADER],
                rect: Rect::from_xywh(icon_left, top, 14.0, layout::LIST_HEADER),
                alpha: header_alpha,
                glyphs: Glyphs::Button {
                    glyph: if model.folder_sort.1 {
                        icon::CHEVRON_DOWN
                    } else {
                        icon::CHEVRON_UP
                    },
                    format: self.formats.sort_icons.clone(),
                    hover: 0.0,
                    pressed: 0.0,
                },
            };

            self.run(run, None)?;
        }
        Ok(())
    }

    pub(super) fn list_row(
        &mut self,
        list: &List,
        sizes: &mut LinkedHashMap<u64, String>,
        item: &Item,
        x: f32,
        y: f32,
    ) -> Result<()> {
        let (model, grid) = (self.model, self.layout.grid);
        let hidden = item.details.hidden;
        for cell in list.cells.iter().flatten() {
            let field = cell.field;
            if field == FolderColumn::Name && model.renaming.as_ref() == Some(&item.identity) {
                let edit = luciddesk_core::RectDip {
                    x: x + cell.left,
                    y: y + 2.0,
                    width: cell.width.max(24.0),
                    height: layout::LIST_ROW - 4.0,
                };
                self.input_chrome(edit, 4.0, false)?;
                continue;
            }
            let rect = Rect::from_xywh(x + cell.left, y, cell.width, grid.cell_height);
            if !self.intersects(rect) {
                continue;
            }
            let text = match field {
                FolderColumn::Name => item.label.as_str(),
                FolderColumn::Type => item.details.kind_text(),
                FolderColumn::Modified => &item.details.modified,
                FolderColumn::Size => size_label(sizes, item),
            };
            let glass = self.material.base() == luciddesk_core::Backdrop::LiquidGlass;
            let (alpha, brush) = if hidden {
                (0.68, Some(self.colors.hidden_text))
            } else if field == FolderColumn::Name {
                (1.0, Some(self.colors.text))
            } else {
                (self.contrast.detail_alpha(glass), Some(self.colors.meta))
            };
            let width = rect.width().min(160.0);
            let (left, format) = if field == FolderColumn::Size {
                (rect.right - width, &self.formats.trailing_text)
            } else {
                (rect.left, &self.formats.details)
            };
            let probe = [left, y, width, grid.cell_height];
            let tabular = matches!(field, FolderColumn::Modified | FolderColumn::Size);
            self.caption(
                probe,
                rect,
                Caption {
                    text,
                    format,
                    tabular,
                    alpha,
                    brush,
                },
            )?;
        }
        Ok(())
    }
}
