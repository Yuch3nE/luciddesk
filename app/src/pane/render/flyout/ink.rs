//! Draw each visible row once. The optional shadow mask omits full-color images.
use super::{Brush, FlyoutFrame, Formats, InkBrushes, Rect, Win11Columns, canvas, menu, win11_svg};

impl<'a> InkBrushes<'a> {
    fn primary(self, enabled: bool) -> &'a Brush {
        if enabled { self.primary } else { self.disabled }
    }

    fn secondary(self, enabled: bool) -> &'a Brush {
        if enabled { self.muted } else { self.disabled }
    }
}

impl FlyoutFrame<'_> {
    pub(super) fn draw_actions(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        bar: &menu::ActionBar,
        ink: InkBrushes<'_>,
        shadow: bool,
    ) {
        for (index, button) in bar.buttons.iter().enumerate() {
            let rect = menu::action_button_rect(bar, index, self.width(), self.metrics.menu_height);
            let svg = button
                .svg_icon
                .and_then(|name| win11_svg::load_svg_bytes(name, self.light_ink()));
            if !svg.is_some_and(|bytes| {
                if shadow {
                    return true;
                }
                let slot =
                    Rect::from_xywh(rect.x + (rect.width - 16.0) * 0.5, rect.y + 9.0, 16.0, 16.0);
                target.draw_svg_bytes(&bytes, &slot, if button.enabled { 1.0 } else { 0.4 })
            }) {
                let slot = Rect::from_xywh(rect.x, rect.y + 6.0, rect.width, 20.0);
                target.clipped_icon(
                    button.icon,
                    &fonts.action_bar_icons,
                    &slot,
                    ink.primary(button.enabled),
                );
            }
            let label = Rect::from_xywh(
                rect.x + 2.0,
                rect.y + 30.0,
                (rect.width - 4.0).max(0.0),
                18.0,
            );
            target.clipped_cached_text(
                &button.label,
                &fonts.win11_action_label,
                &label,
                ink.primary(button.enabled),
            );
        }
    }

    fn draw_leading(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        row: &menu::Entry,
        top: f32,
        brush: &Brush,
        shadow: bool,
    ) {
        let metrics = self.metrics;
        let left = if metrics.win11 {
            Win11Columns::INSET - 0.5
        } else {
            12.0
        };
        let snap = |dip| {
            if metrics.win11 {
                metrics.snap(dip)
            } else {
                dip
            }
        };
        // Pixel-align bitmaps to avoid a second bilinear resample.
        let image = || {
            Rect::from_xywh(
                snap(left + 1.0),
                snap(top + (metrics.height - 16.0) * 0.5),
                snap(16.0),
                snap(16.0),
            )
        };
        let opacity = if row.enabled { 1.0 } else { 0.4 };
        if let Some(bitmap) = &row.bitmap {
            if !shadow
                && let Ok(image_bitmap) =
                    target.create_bitmap(&bitmap.bgra, bitmap.width, bitmap.height)
            {
                target.draw_bitmap(&image_bitmap, &image(), opacity);
            }
            return;
        }
        if let Some(bytes) = row
            .svg_icon
            .and_then(|name| win11_svg::load_svg_bytes(name, self.light_ink()))
        {
            if !shadow && !target.draw_svg_bytes(&bytes, &image(), opacity) && !row.icon.is_empty()
            {
                let slot = Rect::from_xywh(left, top, 18.0, metrics.height);
                target.clipped_icon(row.icon, &fonts.menu_icons, &slot, brush);
            }
            return;
        }
        let slot = Rect::from_xywh(snap(left), top, 18.0, metrics.height);
        match row.icon.chars().next() {
            Some('\u{e000}'..='\u{f8ff}') => {
                // The close glyph uses the full em square.
                let format = if row.icon == menu::CLOSE_ICON {
                    &fonts.sort_icons
                } else {
                    &fonts.menu_icons
                };
                target.clipped_icon(row.icon, format, &slot, brush);
            }
            Some(_) => target.clipped_cached_text(row.icon, &fonts.regular_label, &slot, brush),
            None => {}
        }
    }

    fn draw_trailing(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        row: &menu::Entry,
        top: f32,
        ink: InkBrushes<'_>,
    ) {
        let width = self.width();
        let metrics = self.metrics;
        let row_h = metrics.height;
        let is_win11 = metrics.win11;
        let submenu = !row.children.is_empty();
        if submenu || row.trailing_is_icon() {
            let inset = if is_win11 {
                Win11Columns::TRAILING_ICON_LEFT_FROM_END
            } else {
                24.0
            };
            let glyph = if submenu {
                "\u{e76c}"
            } else {
                row.trailing.as_ref()
            };
            let font = if submenu && is_win11 {
                &fonts.menu_icons
            } else {
                &fonts.sort_icons
            };
            target.clipped_icon(
                glyph,
                font,
                &Rect::from_xywh(width - inset, top, 14.0, row_h),
                ink.secondary(row.enabled),
            );
        } else if !row.trailing.is_empty() {
            let secondary = ink.secondary(row.enabled);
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
        ink: InkBrushes<'_>,
        shadow: bool,
    ) {
        let width = self.width();
        let rows = self.rows;
        let metrics = self.metrics;
        let row_h = metrics.height;
        let is_win11 = metrics.win11;
        let has_leading_icon = self.layout.leading;
        let columns = &self.layout.columns;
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
            let label_right_pad = if let Some(columns) = columns {
                columns.label_right_pad(row)
            } else {
                let trailing = row.trailing_width();
                if trailing > 0.0 {
                    trailing + 18.0
                } else {
                    14.0
                }
            };
            if has_leading_icon {
                self.draw_leading(target, fonts, row, top, ink.primary(row.enabled), shadow);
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
                ink.primary(row.enabled),
            );
            self.draw_trailing(target, fonts, row, top, ink);
        }
    }
}
