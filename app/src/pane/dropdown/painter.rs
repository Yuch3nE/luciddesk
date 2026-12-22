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
    brushes: canvas::Brushes<7>,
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
    pub fn fit(&mut self, width: f32) -> windows::core::Result<()> {
        self.available = (width - TEXT_INSET - 8.0).max(1.0);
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
        reveal: (f32, bool),
    ) -> windows::core::Result<()> {
        let (native, dark) = appearance;
        canvas::draw(context, scale, |target| {
            let px = 1.0 / scale;
            let width = (bounds.right - bounds.left) as f32 / scale;
            let height = (bounds.bottom - bounds.top) as f32 / scale;
            let colors = colors(dark);
            let ink = colors[1].r;
            let wash = colors[4].a;
            let [background, text, disabled, scrollbar, hover, subtle, accent_brush] =
                canvas_result(self.brushes.get(context, &target, colors))?;
            target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
            let outer = RoundedRect {
                rect: Rect::from_xywh(0.0, 0.0, width, height),
                radius_x: style::WINDOW_RADIUS,
                radius_y: style::WINDOW_RADIUS,
            };
            // WinUI SplitOpen: start at the middle line and grow toward the anchor side.
            let splitting = reveal.0 < 1.0;
            if splitting {
                let band = height * (0.5 + 0.5 * reveal.0.clamp(0.0, 1.0));
                let top = if reveal.1 { height - band } else { 0.0 };
                target.push_clip(&Rect::from_xywh(0.0, top, width, band));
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
            let row_right = if bar.is_some() { 10.0 } else { style::ITEM_INSET };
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
                if selected {
                    target.fill_rounded_rect(&row, subtle);
                }
                let progress = highlights.get(index).copied().unwrap_or(0.0);
                if progress > 0.0 {
                    hover.set_color(ColorF::new(
                        ink,
                        ink,
                        ink,
                        wash * progress * if selected { 0.5 } else { 1.0 },
                    ));
                    target.fill_rounded_rect(&row, hover);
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
                target.fill_rounded_rect(
                    &RoundedRect {
                        rect: Rect::from_xywh(width - 6.0, y, 3.0, thumb),
                        radius_x: 1.5,
                        radius_y: 1.5,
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

fn colors(dark: bool) -> [ColorF; 7] {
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
        neutral(if dark { 0.06 } else { 0.037 }),
        neutral(if dark { 0.06 } else { 0.037 }),
        rgba(palette.accent, 1.0),
    ]
}
