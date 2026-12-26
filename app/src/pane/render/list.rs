//! Column geometry is computed once per frame for headers and rows.
use super::{
    Brush, Caption, ColorF, Frame, Glyphs, Rect, Result, RoundedRect, Run, canvas_result,
    chrome::paint_input_chrome,
};
use crate::pane::{GroupModel, Item, columns, folder, layout, theme};
use luciddesk_api::FolderColumn;
use luciddesk_window::controls::motion::Highlights;
use std::collections::HashMap;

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
            let inset = if field == FolderColumn::Name {
                0.0
            } else {
                8.0
            };
            let right = if field == FolderColumn::Size && scrollbar {
                16.0
            } else {
                8.0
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

fn size_label<'a>(cache: &'a mut HashMap<u64, String>, item: &Item) -> &'a str {
    if item.details.folder {
        return "";
    }
    let Some(bytes) = item.details.size else {
        return "—";
    };
    if cache.len() >= 512 && !cache.contains_key(&bytes) {
        cache.clear();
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
        let grid = self.grid;
        let scale = self.scale;
        let divider = canvas_result(target.cached_solid_brush(theme::panel_divider(
            self.contrast.light_text,
            model.backdrop,
        )))?;
        let top = grid.content_top - layout::LIST_HEADER;
        let mut hovers = [0.0; 4];
        let mut previous_hover = None;
        for (index, cell) in list.cells.iter().enumerate() {
            if cell.is_none() {
                continue;
            }
            let feedback = highlights.sample(
                &index,
                model.hovered_column == Some(index),
                false,
                false,
                self.now,
                self.animate,
            );
            self.playing |= feedback.playing;
            hovers[index] = feedback.hover;
            if previous_hover.is_some_and(|hover| hover <= 0.25) && feedback.hover <= 0.25 {
                let x = ((layout::PADDING + list.boundaries[index]) * scale).round() / scale;
                target.fill_rect(
                    &Rect::from_xywh(x, top + 7.0, 1.0 / scale, layout::LIST_HEADER - 14.0),
                    &*divider,
                );
            }
            previous_hover = Some(feedback.hover);
        }
        for (index, cell) in list.cells.iter().enumerate() {
            if let Some(cell) = cell {
                self.column(list, index, cell, top, hovers[index])?;
            }
        }
        let inset = layout::HEADER_INSET;
        let y = ((grid.content_top * scale).round() - 1.0).max(0.0) / scale;
        target.fill_rect(
            &Rect::from_xywh(inset, y, (self.width - inset * 2.0).max(0.0), 1.0 / scale),
            &*divider,
        );
        Ok(())
    }

    fn column_highlight(
        &self,
        list: &List,
        column: usize,
        cell: &Cell,
        top: f32,
        col_hover: f32,
    ) -> Result<()> {
        let columns = list.boundaries;
        let list_scrollbar = list.scrollbar;
        let field = cell.field;
        let ink = self.contrast.ink();
        let target = self.target;
        let col_fill =
            canvas_result(target.cached_solid_brush(ColorF::new(ink, ink, ink, 0.06 * col_hover)))?;
        let pill_left = if field == FolderColumn::Name {
            layout::PADDING
        } else {
            layout::PADDING + columns[column] + 2.0
        };
        let pill_right = layout::PADDING + columns[column + 1]
            - if field == FolderColumn::Size && list_scrollbar {
                4.0
            } else {
                2.0
            };
        target.fill_rounded_rect(
            &RoundedRect {
                rect: Rect::from_xywh(
                    pill_left,
                    top + 3.0,
                    (pill_right - pill_left).max(0.0),
                    layout::LIST_HEADER - 6.0,
                ),
                radius_x: 4.0,
                radius_y: 4.0,
            },
            &*col_fill,
        );
        Ok(())
    }

    fn column(
        &mut self,
        list: &List,
        column: usize,
        cell: &Cell,
        top: f32,
        col_hover: f32,
    ) -> Result<()> {
        let model = self.model;
        if col_hover > 0.0 {
            self.column_highlight(list, column, cell, top, col_hover)?;
        }
        let field = cell.field;
        if !self.needs_text() {
            return Ok(());
        }
        let name = columns::label(field);
        let left = layout::PADDING + cell.left;
        let available = cell.width;
        let sorted = model.folder_sort.0 as usize == column && available >= 30.0;
        let header_alpha = if sorted {
            0.90
        } else {
            0.60 + 0.26 * col_hover
        };
        let probe_width = self.formats.column_label_widths[column].min(available);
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
            let label_width = self.formats.column_label_widths[column].min(text_width);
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
                        "\u{e70d}"
                    } else {
                        "\u{e70e}"
                    },
                    format: self.formats.sort_icons.clone(),
                    hover: 0.0,
                    pressed: 0.0,
                },
            };

            self.run(run)?;
        }
        Ok(())
    }

    pub(super) fn list_row(
        &mut self,
        list: &List,
        sizes: &mut HashMap<u64, String>,
        item: &Item,
        x: f32,
        y: f32,
        meta: Option<&Brush>,
    ) -> Result<()> {
        let (model, target, grid) = (self.model, self.target, self.grid);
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
                paint_input_chrome(
                    target,
                    edit,
                    4.0,
                    self.scale,
                    self.contrast.light_text,
                    false,
                )?;
                continue;
            }
            let rect = Rect::from_xywh(x + cell.left, y, cell.width, grid.cell_height);
            if !self.intersects(rect) {
                continue;
            }
            let text = match field {
                FolderColumn::Name => item.label.as_str(),
                FolderColumn::Type => item.details.kind_text(),
                FolderColumn::Modified => item.details.modified.as_str(),
                FolderColumn::Size => size_label(sizes, item),
            };
            let (alpha, brush) = if hidden {
                (0.68, Some(self.colors.hidden_text))
            } else if field == FolderColumn::Name {
                (1.0, Some(self.colors.text))
            } else {
                (0.64, meta)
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
