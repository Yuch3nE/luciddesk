//! Text and symbol masks are drawn separately from full-color bitmaps and SVGs.
use super::{Brush, FlyoutFrame, Formats, Rect, Win11Columns, canvas, menu, win11_svg};

impl FlyoutFrame<'_> {
    pub(super) fn draw_bitmaps(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        text: &Brush,
        disabled: &Brush,
    ) {
        const ICON_SIZE: f32 = 16.0;
        let width = self.width();
        let rows = self.rows;
        let action_bar = self.action_bar;
        let metrics = self.metrics;
        let dark = self.dark;
        let row_h = metrics.height;
        let is_win11 = metrics.win11;
        if let Some(bar) = action_bar {
            let menu_height = metrics.menu_height(rows, action_bar);
            for (index, button) in bar.buttons.iter().enumerate() {
                if let Some(svg_name) = button.svg_icon
                    && let Some(bytes) = win11_svg::load_svg_bytes(svg_name, dark)
                {
                    let rect = menu::action_button_rect(bar, index, width, menu_height);
                    let svg_slot = Rect::from_xywh(
                        rect.x + (rect.width - ICON_SIZE) * 0.5,
                        rect.y + 9.0,
                        ICON_SIZE,
                        ICON_SIZE,
                    );
                    if !target.draw_svg_bytes(
                        &bytes,
                        &svg_slot,
                        if button.enabled { 1.0 } else { 0.4 },
                    ) {
                        let brush = if button.enabled { text } else { disabled };
                        let icon_slot = Rect::from_xywh(rect.x, rect.y + 6.0, rect.width, 20.0);
                        target.clipped_icon(
                            button.icon,
                            &fonts.action_bar_icons,
                            &icon_slot,
                            brush,
                        );
                    }
                }
            }
        }
        let icon_left = if is_win11 {
            Win11Columns::INSET + 0.5
        } else {
            13.0
        };
        for (index, top) in metrics.positioned_rows(rows, action_bar) {
            let row = &rows[index];
            if row.id == 0 {
                continue;
            }
            // Fractional bitmap destinations cause an extra bilinear resample.
            let snap = |dip: f32| if is_win11 { metrics.snap(dip) } else { dip };
            let slot = Rect::from_xywh(
                snap(icon_left),
                snap(top + (row_h - ICON_SIZE) * 0.5),
                snap(ICON_SIZE),
                snap(ICON_SIZE),
            );
            let opacity = if row.enabled { 1.0 } else { 0.4 };
            if let Some(bitmap) = &row.bitmap {
                target.draw_bgra_bitmap(&bitmap.bgra, bitmap.width, bitmap.height, &slot, opacity);
            } else if let Some(svg_name) = row.svg_icon
                && let Some(bytes) = win11_svg::load_svg_bytes(svg_name, dark)
                && !target.draw_svg_bytes(&bytes, &slot, opacity)
                && !row.icon.is_empty()
            {
                let primary = if row.enabled { text } else { disabled };
                let glyph_slot = Rect::from_xywh((icon_left - 1.0).max(12.0), top, 18.0, row_h);
                target.clipped_icon(row.icon, &fonts.menu_icons, &glyph_slot, primary);
            }
        }
    }

    fn draw_action_ink(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        text: &Brush,
        disabled: &Brush,
    ) {
        let width = self.width();
        let dark = self.dark;
        if let Some(bar) = self.action_bar {
            let menu_height = self.metrics.menu_height(self.rows, Some(bar));
            for (index, button) in bar.buttons.iter().enumerate() {
                let rect = menu::action_button_rect(bar, index, width, menu_height);
                let brush = if button.enabled { text } else { disabled };
                let has_svg = button
                    .svg_icon
                    .and_then(|svg| win11_svg::load_svg_bytes(svg, dark))
                    .is_some();
                if !has_svg {
                    let icon_slot = Rect::from_xywh(rect.x, rect.y + 6.0, rect.width, 20.0);
                    target.clipped_icon(button.icon, &fonts.action_bar_icons, &icon_slot, brush);
                }
                let label_slot = Rect::from_xywh(
                    rect.x + 2.0,
                    rect.y + 30.0,
                    (rect.width - 4.0).max(0.0),
                    18.0,
                );
                target.clipped_cached_text(
                    button.label.as_ref(),
                    &fonts.win11_action_label,
                    &label_slot,
                    brush,
                );
            }
        }
    }
    fn draw_trailing(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        row: &menu::Entry,
        top: f32,
        secondary: &Brush,
    ) {
        let width = self.width();
        let metrics = self.metrics;
        let row_h = metrics.height;
        let is_win11 = metrics.win11;
        let trailing_icon_x = width
            - if is_win11 {
                Win11Columns::TRAILING_ICON_LEFT_FROM_END
            } else {
                24.0
            };
        if !row.children.is_empty() {
            target.clipped_icon(
                "\u{e76c}",
                if is_win11 {
                    &fonts.menu_icons
                } else {
                    &fonts.sort_icons
                },
                &Rect::from_xywh(trailing_icon_x, top, 14.0, row_h),
                secondary,
            );
        } else if row.trailing_is_icon() {
            target.clipped_icon(
                row.trailing.as_ref(),
                &fonts.sort_icons,
                &Rect::from_xywh(trailing_icon_x, top, 14.0, row_h),
                secondary,
            );
        } else if !row.trailing.is_empty() {
            if let Some(columns) = &self.layout.columns {
                target.clipped_cached_text(
                    row.trailing.as_ref(),
                    &fonts.win11_menu_shortcut,
                    &Rect::from_xywh(
                        metrics.snap(width - columns.shortcut_width - Win11Columns::INSET + 1.0),
                        metrics.snap(top - 0.5),
                        columns.shortcut_width,
                        row_h,
                    ),
                    secondary,
                );
            } else {
                let trailing_width = row.trailing_width();
                target.clipped_cached_text(
                    row.trailing.as_ref(),
                    &fonts.menu_shortcut,
                    &Rect::from_xywh(width - trailing_width - 12.0, top, trailing_width, row_h),
                    secondary,
                );
            }
        }
    }
    pub(super) fn draw_ink(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        text: &Brush,
        muted: &Brush,
        disabled: &Brush,
    ) {
        self.draw_action_ink(target, fonts, text, disabled);
        let width = self.width();
        let rows = self.rows;
        let metrics = self.metrics;
        let row_h = metrics.height;
        let is_win11 = metrics.win11;
        let dark = self.dark;
        let has_leading_icon = self.layout.leading;
        let columns = &self.layout.columns;
        let icon_left = if is_win11 {
            metrics.snap(Win11Columns::INSET - 0.5)
        } else {
            12.0
        };
        let label_left = columns
            .as_ref()
            .map_or(if has_leading_icon { 36.0 } else { 14.0 }, |columns| {
                columns.label_left
            });
        for (index, top) in metrics.positioned_rows(rows, self.action_bar) {
            let row = &rows[index];
            if row.id == 0 {
                continue;
            }
            let primary = if row.enabled { text } else { disabled };
            let secondary = if row.enabled { muted } else { disabled };
            let trailing_width = row.trailing_width();
            let label_right_pad = if let Some(columns) = columns {
                columns.label_right_pad(row)
            } else if trailing_width > 0.0 {
                trailing_width + 18.0
            } else {
                14.0
            };
            let has_svg = row
                .svg_icon
                .and_then(|svg| win11_svg::load_svg_bytes(svg, dark))
                .is_some();
            if has_leading_icon && row.bitmap.is_none() && !has_svg && !row.icon.is_empty() {
                let slot = Rect::from_xywh(icon_left, top, 18.0, row_h);
                if row
                    .icon
                    .chars()
                    .next()
                    .is_some_and(|ch| ('\u{e000}'..='\u{f8ff}').contains(&ch))
                {
                    // The close glyph uses the full em square, all the way to the corners.
                    let format = if row.icon == menu::CLOSE_ICON {
                        &fonts.sort_icons
                    } else {
                        &fonts.menu_icons
                    };
                    target.clipped_icon(row.icon, format, &slot, primary);
                } else {
                    target.clipped_cached_text(row.icon, &fonts.regular_label, &slot, primary);
                }
            }
            let label_format = if is_win11 {
                &fonts.win11_menu_label
            } else if row.bold {
                &fonts.menu_bold
            } else {
                &fonts.regular_label
            };
            target.clipped_cached_text(
                row.label.as_ref(),
                label_format,
                &Rect::from_xywh(
                    label_left,
                    top,
                    (width - label_left - label_right_pad).max(0.0),
                    row_h,
                ),
                primary,
            );
            self.draw_trailing(target, fonts, row, top, secondary);
        }
    }
}
