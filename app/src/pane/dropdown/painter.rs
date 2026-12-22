use super::{Entry, Model, PADDING, RECT, ROW_HEIGHT};
use crate::pane::{
    canvas,
    control_style as style,
    native_graphics::{canvas_result, native_interface},
};
use windows::canvas::{
    ColorF, FontWeight, ParagraphAlignment, Rect, RoundedRect, TextFormat, TextLayout, WordWrapping,
};

/// ComboBoxItemThemePadding 11 with the 5px item margin.
const TEXT_INSET: f32 = style::ITEM_INSET + style::ITEM_TEXT_INSET;

pub(super) struct Painter {
    pub width: f32,
    layouts: Vec<TextLayout>,
    widths: Vec<f32>,
    enabled: Vec<bool>,
    available: f32,
    brushes: canvas::Brushes<6>,
}
impl Painter {
    pub fn new(rows: &[Entry]) -> windows::core::Result<Self> {
        let format = canvas_result(TextFormat::with_weight(
            &crate::pane::fonts::family(),
            crate::pane::control_style::TEXT,
            FontWeight(400),
        ))?
        .with_paragraph_alignment(ParagraphAlignment::Center)
        .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&format)?;
        let layouts: Vec<_> = rows
            .iter()
            .map(|row| canvas_result(TextLayout::new(&row.label, &format, 4096.0, ROW_HEIGHT)))
            .collect::<windows::core::Result<_>>()?;
        let widths: Vec<_> = layouts
            .iter()
            .map(|layout| layout.metrics().width_including_trailing_whitespace)
            .collect();
        let width = (widths.iter().copied().fold(176.0_f32, f32::max) + TEXT_INSET + 24.0).min(480.0);
        Ok(Self {
            width,
            layouts,
            widths,
            available: 0.0,
            enabled: rows.iter().map(|row| row.enabled).collect(),
            brushes: canvas::Brushes::default(),
        })
    }
    pub fn fit(&mut self, width: f32, scrollable: bool) -> windows::core::Result<()> {
        let trailing = if scrollable { 20.0 } else { 16.0 };
        self.available = (width - TEXT_INSET - trailing).max(1.0);
        for layout in &self.layouts {
            let native: windows::Win32::Graphics::DirectWrite::IDWriteTextLayout =
                native_interface(layout.raw())?;
            unsafe {
                native.SetMaxWidth(self.available)?;
            }
        }
        Ok(())
    }
    pub fn truncated(&self, index: usize) -> bool {
        self.widths
            .get(index)
            .is_some_and(|width| *width > self.available)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        context: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
        bounds: RECT,
        scale: f32,
        model: &Model,
        highlights: &[f32],
        appearance: (bool, bool),
        composition_clip: bool,
        band: std::ops::Range<i32>,
    ) -> windows::core::Result<()> {
        let (native, dark) = appearance;
        canvas::draw(context, scale, |target| {
            let px = 1.0 / scale;
            let width = (bounds.right - bounds.left) as f32 / scale;
            let height = (bounds.bottom - bounds.top) as f32 / scale;
            let colors = colors(dark);
            let [background, text, disabled, scrollbar, highlight, accent_brush] =
                canvas_result(self.brushes.get(context, &target, colors))?;
            target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
            let outer = RoundedRect {
                rect: Rect::from_xywh(0.0, 0.0, width, height),
                radius_x: style::WINDOW_RADIUS,
                radius_y: style::WINDOW_RADIUS,
            };
            let splitting = band.start != 0 || band.end != bounds.bottom - bounds.top;
            if splitting {
                target.push_clip(&Rect::from_xywh(
                    0.0, band.start as f32 / scale, width, band.len() as f32 / scale,
                ));
            }
            if !native {
                if composition_clip {
                    target.fill_rect(&outer.rect, background);
                } else {
                    target.fill_rounded_rect(&outer, background);
                }
            }
            let border_grad = style::flyout_stroke(dark, 1.0);
            if composition_clip {
                target.draw_clipped_elevation_border(&outer, border_grad, px);
            } else {
                target.draw_elevation_border(&outer, border_grad, true, px);
            }
            let bar = model.scrollbar(height);
            let row_right = if bar.is_some() { super::SCROLL_HIT_WIDTH } else { style::ITEM_INSET };
            let row_width = (width - style::ITEM_INSET - row_right).max(0.0);
            target.push_clip(&Rect::from_xywh(0.0, PADDING, width, height - 2.0 * PADDING));
            for index in model.range() {
                let top = PADDING + (index - model.first) as f32 * ROW_HEIGHT;
                let row = RoundedRect {
                    rect: Rect::from_xywh(
                        style::ITEM_INSET,
                        top + 2.0,
                        row_width,
                        ROW_HEIGHT - 4.0,
                    ),
                    radius_x: style::ITEM_RADIUS,
                    radius_y: style::ITEM_RADIUS,
                };
                let selected = model.current == Some(index);
                let progress = highlights.get(index).copied().unwrap_or(0.0);
                if selected || progress > 0.0 {
                    let mut color = colors[4];
                    color.a = highlight_alpha(dark, selected, progress);
                    highlight.set_color(color);
                    target.fill_rounded_rect(&row, highlight);
                }
                if selected {
                    target.fill_rounded_rect(
                        &RoundedRect {
                            rect: Rect::from_xywh(
                                style::ITEM_INSET,
                                top + (ROW_HEIGHT - style::PILL_HEIGHT) / 2.0,
                                style::PILL_WIDTH,
                                style::PILL_HEIGHT,
                            ),
                            radius_x: style::PILL_RADIUS,
                            radius_y: style::PILL_RADIUS,
                        },
                        accent_brush,
                    );
                }
                target.clipped_layout(
                    &self.layouts[index],
                    TEXT_INSET,
                    top,
                    if self.enabled[index] { text } else { disabled },
                );
            }
            target.pop_clip();
            if let Some((y, thumb)) = bar {
                let thickness = model.scroll.width();
                let mut color = colors[3];
                if model.scroll.grab.is_some() {
                    color.a = if dark { 0.58 } else { 0.48 };
                }
                scrollbar.set_color(color);
                target.fill_rounded_rect(
                    &RoundedRect {
                        rect: Rect::from_xywh(width - 3.0 - thickness, y, thickness, thumb),
                        radius_x: thickness / 2.0,
                        radius_y: thickness / 2.0,
                    },
                    scrollbar,
                );
            }
            if splitting {
                target.pop_clip();
            }
            target.finish()
        })
    }
}

fn highlight_alpha(dark: bool, selected: bool, progress: f32) -> f32 {
    match (dark, selected) {
        (false, false) => 0.037 * progress,
        (false, true) => 0.06 + 0.02 * progress,
        (true, false) => 0.06 * progress,
        (true, true) => 0.09 + 0.03 * progress,
    }
}

#[test]
fn label_truncation_reserves_space_for_the_scrollbar() {
    let _sta = crate::pane::test_support::apartment();
    let entry = crate::pane::menu::entry(1, "桌面分组", "", "");
    let mut painter = Painter::new(&[entry]).unwrap();
    let width = TEXT_INSET + painter.widths[0] + 18.0;
    painter.fit(width, false).unwrap();
    assert_eq!(painter.available, width - TEXT_INSET - 16.0);
    assert!(!painter.truncated(0));
    painter.fit(width, true).unwrap();
    assert_eq!(painter.available, width - TEXT_INSET - 20.0);
    assert!(painter.truncated(0));
}

fn colors(dark: bool) -> [ColorF; 6] {
    let palette = style::Palette::for_theme(dark);
    let rgba = |v: u32, a: f32| {
        let [r, g, b, a] = style::Palette::rgba(v, a);
        ColorF::new(r, g, b, a)
    };
    let neutral = |a: f32| {
        let [r, g, b, a] = palette.neutral(a);
        ColorF::new(r, g, b, a)
    };
    [
        rgba(palette.flyout, 1.0),
        rgba(palette.ink, 1.0),
        rgba(palette.disabled, 1.0),
        neutral(if dark { 0.28 } else { 0.22 }),
        neutral(0.0),
        rgba(palette.accent, 1.0),
    ]
}
