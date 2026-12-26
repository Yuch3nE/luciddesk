//! Drawing a menu does not require the desktop pane's icon, text-layer or
//! scrolling state. Cascades reuse text formats and keep their own GPU cache.
use super::FlyoutShadow;
use crate::pane::{assets, canvas, fonts, menu, native_graphics::canvas_result, win11_svg};
use luciddesk_window::control_style::{Palette, panel_border_gradient};
use std::{cell::RefCell, rc::Rc};
use windows::{
    Win32::Graphics::Direct2D::ID2D1DeviceContext,
    canvas::{Brush, ColorF, Rect, RoundedRect, TextFormat},
    core::Result,
};

mod ink;

#[cfg(test)]
mod test_support;

pub(in crate::pane) struct FlyoutRenderer {
    fonts: Rc<Formats>,
    frame_cache: RefCell<canvas::FrameCache>,
}

struct Formats {
    regular_label: TextFormat,
    menu_bold: TextFormat,
    menu_shortcut: TextFormat,
    menu_icons: TextFormat,
    action_bar_icons: TextFormat,
    win11_menu_label: TextFormat,
    win11_menu_shortcut: TextFormat,
    win11_action_label: TextFormat,
    sort_icons: TextFormat,
}

impl Formats {
    fn new() -> Result<Self> {
        use windows::canvas::{FontWeight, ParagraphAlignment, TextAlignment, WordWrapping};
        let (family, size) = assets::font();
        let regular_label = canvas_result(TextFormat::new(&family, size + 1.0))?
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&regular_label)?;
        let menu_bold = canvas_result(TextFormat::with_weight(
            &family,
            size + 1.0,
            FontWeight(600),
        ))?
        .with_paragraph_alignment(ParagraphAlignment::Center)
        .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&menu_bold)?;
        let menu_shortcut = canvas_result(TextFormat::new(&family, 12.0))?
            .with_alignment(TextAlignment::Trailing)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&menu_shortcut)?;
        // Native Windows 11 WinUI 3 CommandBarFlyout fonts: Segoe UI Variable Text + locale CJK fallback
        // (Microsoft YaHei UI for zh-CN, JhengHei UI for zh-TW, Yu Gothic UI for ja-JP, Malgun Gothic for ko-KR).
        let win11_family = fonts::win11_menu_family();
        let win11_menu_label = canvas_result(TextFormat::new(win11_family, 14.0))?
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&win11_menu_label)?;
        let win11_menu_shortcut = canvas_result(TextFormat::new(win11_family, 12.0))?
            .with_alignment(TextAlignment::Leading)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&win11_menu_shortcut)?;
        let win11_action_label = canvas_result(TextFormat::new(win11_family, 12.0))?
            .with_alignment(TextAlignment::Center)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&win11_action_label)?;
        let icon_family = fonts::icon_family();
        let glyph_format = |size| canvas::glyph_format(icon_family, size, TextAlignment::Center);
        Ok(Self {
            regular_label,
            menu_bold,
            menu_shortcut,
            menu_icons: glyph_format(12.0)?,
            action_bar_icons: glyph_format(16.0)?,
            win11_menu_label,
            win11_menu_shortcut,
            win11_action_label,
            sort_icons: glyph_format(10.0)?,
        })
    }
}

/// Measure and draw a single menu level with the same column boundaries.
/// An icon in a sibling flyout must not indent a text-only submenu.
struct Win11Columns {
    label_left: f32,
    shortcut_width: f32,
    label_end_padding: f32,
}

impl Win11Columns {
    const INSET: f32 = 16.0;
    const TRAILING_ICON_LEFT_FROM_END: f32 = 28.0;

    fn new(has_icon: bool, shortcut_width: f32, has_bar: bool) -> Self {
        Self {
            label_left: Self::INSET + if has_icon { 28.0 } else { 0.0 },
            shortcut_width,
            label_end_padding: if has_bar { 20.0 } else { Self::INSET },
        }
    }

    fn label_right_pad(&self, row: &menu::Entry) -> f32 {
        if row.has_trailing_icon_slot() {
            Self::TRAILING_ICON_LEFT_FROM_END + 6.0
        } else if !row.trailing.is_empty() {
            self.shortcut_width + Self::INSET + 36.0
        } else {
            self.label_end_padding
        }
    }
}

impl FlyoutRenderer {
    pub(in crate::pane) fn new() -> Result<Self> {
        Ok(Self {
            fonts: Rc::new(Formats::new()?),
            frame_cache: RefCell::default(),
        })
    }

    pub(in crate::pane) fn submenu(&self) -> Self {
        Self {
            fonts: Rc::clone(&self.fonts),
            frame_cache: RefCell::default(),
        }
    }

    pub(in crate::pane) fn shared_shortcut_width(&self, rows: &[menu::Entry]) -> f32 {
        let max = rows
            .iter()
            .filter(|row| row.id != 0 && !row.trailing.is_empty() && !row.has_trailing_icon_slot())
            .fold(0.0_f32, |width, row| {
                let measured = windows::canvas::TextLayout::new(
                    row.trailing.as_ref(),
                    &self.fonts.win11_menu_shortcut,
                    512.0,
                    64.0,
                )
                .map_or_else(
                    |_| row.trailing_width(),
                    |layout| layout.metrics().width_including_trailing_whitespace,
                );
                width.max(measured)
            });
        max.ceil()
    }

    pub(in crate::pane) fn measure(
        &self,
        rows: &[menu::Entry],
        action_bar: Option<&menu::ActionBar>,
        win11: bool,
    ) -> FlyoutLayout {
        let leading = menu::has_leading_column(rows);
        let bar = action_bar.filter(|bar| !bar.buttons.is_empty());
        let columns = (win11 || bar.is_some())
            .then(|| Win11Columns::new(leading, self.shared_shortcut_width(rows), bar.is_some()));
        let minimum = if columns.is_some() && bar.is_none() {
            // Compact cascade footprint (142 px at 150%).
            94.5
        } else {
            216.0_f32.max(bar.map_or(0.0, menu::action_bar_min_width))
        };
        let width = rows
            .iter()
            .filter(|row| row.id != 0)
            .fold(minimum, |width, row| {
                let (font, padding) = if let Some(columns) = &columns {
                    (
                        &self.fonts.win11_menu_label,
                        columns.label_left + columns.label_right_pad(row),
                    )
                } else {
                    let font = if row.bold {
                        &self.fonts.menu_bold
                    } else {
                        &self.fonts.regular_label
                    };
                    (
                        font,
                        (if leading { 52.0 } else { 32.0 }) + row.trailing_width(),
                    )
                };
                let measured = windows::canvas::TextLayout::new(&row.label, font, 4096.0, 64.0)
                    .map_or(166.0, |layout| {
                        layout.metrics().width_including_trailing_whitespace
                    });
                width.max((measured + padding).ceil())
            });
        FlyoutLayout {
            width: width.min(480.0),
            leading,
            columns,
        }
    }

    pub(in crate::pane) fn paint(
        &self,
        target: &ID2D1DeviceContext,
        frame: &FlyoutFrame<'_>,
        shadow: &mut FlyoutShadow,
    ) -> Result<()> {
        canvas::draw_cached(target, frame.metrics.scale, &self.frame_cache, |target| {
            let palette = Palette::for_theme(frame.dark);
            let win11 = frame.metrics.win11;
            let text = brush(&target, Palette::rgba(palette.ink, 1.0))?;
            let muted = if win11 {
                brush(
                    &target,
                    Palette::rgba(palette.ink, if frame.dark { 0.82 } else { 0.70 }),
                )?
            } else {
                brush(&target, Palette::rgba(palette.muted, 1.0))?
            };
            let disabled = brush(&target, Palette::rgba(palette.disabled, 1.0))?;
            let divider = brush(
                &target,
                if win11 && frame.dark {
                    palette.neutral(0.08)
                } else {
                    palette.divider()
                },
            )?;
            let bounds = frame.background(&target, &palette)?;
            if let Some(bar) = frame.action_bar {
                frame.action_backgrounds(&target, bar, &palette, &divider)?;
            }
            frame.row_backgrounds(&target, &self.fonts, &palette, &divider, &muted, &disabled)?;
            let draw_ink = |text: &Brush, muted: &Brush, disabled: &Brush| {
                frame.draw_ink(&target, &self.fonts, text, muted, disabled);
            };
            // Shell flyouts use crisp text. Only translucent standard menus need a shadow.
            if frame.native && !win11 {
                shadow.draw(&target, &bounds, frame.dark, draw_ink);
            }
            draw_ink(&text, &muted, &disabled);
            frame.draw_bitmaps(&target, &self.fonts, &text, &disabled);
            target.finish()
        })
    }
}

/// Rows are immutable for the lifetime of a popup. Measuring its columns once
/// also keeps the shadow and foreground passes aligned during hover animation.
pub(in crate::pane) struct FlyoutLayout {
    pub width: f32,
    leading: bool,
    columns: Option<Win11Columns>,
}

pub(in crate::pane) struct FlyoutFrame<'a> {
    pub layout: &'a FlyoutLayout,
    pub size: (u32, u32),
    pub rows: &'a [menu::Entry],
    pub highlights: &'a [f32],
    pub action_bar: Option<&'a menu::ActionBar>,
    pub action_highlights: &'a [f32],
    pub metrics: menu::RowMetrics,
    pub native: bool,
    pub dark: bool,
    pub composition_clip: bool,
}

fn brush(target: &canvas::DrawPass<'_>, [r, g, b, a]: [f32; 4]) -> Result<Rc<Brush>> {
    canvas_result(target.cached_solid_brush(ColorF::new(r, g, b, a)))
}

impl FlyoutFrame<'_> {
    fn width(&self) -> f32 {
        self.size.0 as f32 / self.metrics.scale
    }

    fn hairline(&self) -> f32 {
        let scale = self.metrics.scale;
        let pixel = 1.0 / scale;
        if self.metrics.win11 {
            scale.round().max(1.0) * pixel
        } else {
            pixel
        }
    }

    fn hover_color(&self, palette: &Palette, progress: f32) -> [f32; 4] {
        if self.metrics.win11 && self.dark {
            palette.neutral(0.06 * progress.clamp(0.0, 1.0))
        } else {
            palette.flyout_hover(progress)
        }
    }

    fn background(&self, target: &canvas::DrawPass<'_>, palette: &Palette) -> Result<Rect> {
        let width = self.width();
        let height_dip = self.size.1 as f32 / self.metrics.scale;
        let is_win11 = self.metrics.win11;
        let dark = self.dark;
        let composition_clip = self.composition_clip;
        target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
        let outer = RoundedRect {
            rect: Rect::from_xywh(0.0, 0.0, width, height_dip),
            radius_x: menu::CORNER_RADIUS,
            radius_y: menu::CORNER_RADIUS,
        };
        // The composition surface owns the entire material, including its strength.
        if !self.native {
            let background = brush(target, Palette::rgba(palette.flyout, 1.0))?;
            if is_win11 {
                // Match the inset of the composited material in the solid fallback.
                let inset = menu::WIN11_BORDER_WIDTH;
                let inner = RoundedRect {
                    rect: Rect::from_xywh(
                        inset,
                        inset,
                        width - 2.0 * inset,
                        height_dip - 2.0 * inset,
                    ),
                    radius_x: outer.radius_x - inset,
                    radius_y: outer.radius_y - inset,
                };
                target.fill_rounded_rect(&inner, &*background);
            } else if composition_clip {
                target.fill_rect(&outer.rect, &*background);
            } else {
                target.fill_rounded_rect(&outer, &*background);
            }
        }
        let (border_grad, border_width) = if is_win11 {
            // One translucent outer rim for every level. Preserve fractional
            // coverage at non-integer display scales, independently of dividers.
            let color = [0.0, 0.0, 0.0, if dark { 0.20 } else { 0.14 }];
            let gradient = luciddesk_window::control_style::ElevationGradient {
                top: color,
                mid: color,
                bottom: color,
                stop: 0.5,
            };
            (gradient, menu::WIN11_BORDER_WIDTH)
        } else {
            (panel_border_gradient(dark, 1.0), self.hairline())
        };
        if composition_clip {
            target.draw_clipped_elevation_border(&outer, border_grad, border_width);
        } else {
            target.draw_elevation_border(&outer, border_grad, true, border_width);
        }
        Ok(outer.rect)
    }

    fn action_backgrounds(
        &self,
        target: &canvas::DrawPass<'_>,
        bar: &menu::ActionBar,
        palette: &Palette,
        divider: &Brush,
    ) -> Result<()> {
        let width = self.width();
        let hairline = self.hairline();
        let action_highlights = self.action_highlights;
        let menu_height = self.metrics.menu_height(self.rows, Some(bar));
        for (index, button) in bar.buttons.iter().enumerate() {
            let progress = action_highlights.get(index).copied().unwrap_or(0.0);
            if button.enabled && progress > 0.0 {
                let rect = menu::action_button_rect(bar, index, width, menu_height);
                let hover = brush(target, self.hover_color(palette, progress))?;
                target.fill_rounded_rect(
                    &RoundedRect {
                        rect: Rect::from_xywh(
                            rect.x + 2.0,
                            rect.y,
                            (rect.width - 4.0).max(0.0),
                            rect.height,
                        ),
                        radius_x: 5.0,
                        radius_y: 5.0,
                    },
                    &*hover,
                );
            }
        }
        // Subtle vertical dividers between adjacent Win11 action bar buttons
        // (hidden adjacent to a hovered/focused enabled button, matching Win11 24H2+).

        let bar_top = menu::action_bar_top(menu_height, bar);
        let vdiv_h = 36.0_f32;
        let vdiv_y = self
            .metrics
            .snap(bar_top + (menu::ACTION_BAR_HEIGHT - vdiv_h) * 0.5);
        for index in 0..bar.buttons.len().saturating_sub(1) {
            let left_hot = bar.buttons[index].enabled
                && action_highlights.get(index).copied().unwrap_or(0.0) > 0.05;
            let right_hot = bar.buttons[index + 1].enabled
                && action_highlights.get(index + 1).copied().unwrap_or(0.0) > 0.05;
            if !left_hot && !right_hot {
                let sep_x = self
                    .metrics
                    .snap(menu::action_bar_separator_x(bar, index, width) - hairline * 0.5);
                target.fill_rect(&Rect::from_xywh(sep_x, vdiv_y, hairline, vdiv_h), divider);
            }
        }
        // Full-width horizontal divider separating the action bar from the menu list.
        let div_y = self
            .metrics
            .snap(menu::action_bar_divider_y(menu_height, bar) - hairline * 0.5);
        target.fill_rect(
            &Rect::from_xywh(1.0, div_y, (width - 2.0).max(0.0), hairline),
            divider,
        );
        Ok(())
    }

    fn row_backgrounds(
        &self,
        target: &canvas::DrawPass<'_>,
        fonts: &Formats,
        palette: &Palette,
        divider: &Brush,
        muted: &Brush,
        disabled: &Brush,
    ) -> Result<()> {
        let width = self.width();
        let hairline = self.hairline();
        let metrics = self.metrics;
        let is_win11 = metrics.win11;
        let rows = self.rows;
        let divider_inset = if is_win11 { 5.0 } else { 8.0 };
        let divider_offset = if is_win11 {
            (metrics.separator - hairline) * 0.5
        } else {
            3.5
        };
        let hover_inset = if is_win11 {
            menu::WIN11_HOVER_INSET
        } else {
            4.0
        };
        let row_h = metrics.height;
        let hover_height = if is_win11 { 28.0 } else { row_h - 3.0 };
        let hover_pad = (row_h - hover_height) * 0.5;
        if let Some(buttons) = metrics.scroll_buttons(rows.len()) {
            for ((y, enabled), glyph) in buttons.into_iter().zip(["\u{e70e}", "\u{e70d}"]) {
                target.clipped_icon(
                    glyph,
                    &fonts.menu_icons,
                    &Rect::from_xywh(0.0, y, width, menu::SCROLL_HEIGHT),
                    if enabled { muted } else { disabled },
                );
            }
        }
        for (index, top) in metrics.positioned_rows(rows, self.action_bar) {
            let row = &rows[index];
            if row.id == 0 {
                target.fill_rect(
                    &Rect::from_xywh(
                        divider_inset,
                        metrics.snap(top + divider_offset),
                        (width - divider_inset * 2.0).max(0.0),
                        hairline,
                    ),
                    divider,
                );
                continue;
            }
            let progress = self.highlights.get(index).copied().unwrap_or(0.0);
            if progress > 0.0 {
                let hover = brush(target, self.hover_color(palette, progress))?;
                target.fill_rounded_rect(
                    &RoundedRect {
                        rect: Rect::from_xywh(
                            hover_inset,
                            if is_win11 {
                                metrics.snap(top + hover_pad)
                            } else {
                                top + hover_pad
                            },
                            (width - 2.0 * hover_inset).max(0.0),
                            hover_height,
                        ),
                        radius_x: 5.0,
                        radius_y: 5.0,
                    },
                    &*hover,
                );
            }
        }
        Ok(())
    }
}
