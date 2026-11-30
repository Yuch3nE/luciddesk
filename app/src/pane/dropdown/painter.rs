use super::{Entry, Model, PADDING, RECT, ROW_HEIGHT};
use crate::pane::{
    canvas,
    control_style as style,
    native_graphics::{canvas_result, native_interface},
};
use windows_canvas::{
    ColorF, FontWeight, ParagraphAlignment, Rect, RoundedRect, TextFormat, TextLayout, WordWrapping,
};

pub(super) struct Painter {
    pub width: f32,
    layouts: Vec<TextLayout>,
    widths: Vec<f32>,
    enabled: Vec<bool>,
    available: f32,
    check: TextLayout,
    check_offset: f32,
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
        let icons = canvas_result(TextFormat::new(crate::pane::fonts::icon_family(), style::ICON_SIZE))?
            .with_paragraph_alignment(ParagraphAlignment::Center);
        let check = canvas_result(TextLayout::new(style::CHECK_MARK, &icons, style::ICON_SLOT, ROW_HEIGHT))?;
        let check_offset = canvas::text_ink_center_offset(&check)?;
        let layouts: Vec<_> = rows
            .iter()
            .map(|row| canvas_result(TextLayout::new(&row.label, &format, 4096.0, ROW_HEIGHT)))
            .collect::<windows::core::Result<_>>()?;
        let widths: Vec<_> = layouts
            .iter()
            .map(|layout| layout.metrics().width_including_trailing_whitespace)
            .collect();
        let width = (widths.iter().copied().fold(176.0_f32, f32::max) + 56.0).min(480.0);
        Ok(Self {
            width,
            layouts,
            widths,
            available: 0.0,
            check,
            check_offset,
            enabled: rows.iter().map(|row| row.enabled).collect(),
            brushes: canvas::Brushes::default(),
        })
    }
    pub fn fit(&mut self, width: f32) -> windows::core::Result<()> {
        self.available = (width - 56.0).max(1.0);
        for layout in &self.layouts {
            let native: windows::Win32::Graphics::DirectWrite::IDWriteTextLayout =
                native_interface(layout.raw())?;
            unsafe {
                native.SetMaxWidth(self.available).ok()?;
            }
        }
        Ok(())
    }
    pub fn truncated(&self, index: usize) -> bool {
        self.widths
            .get(index)
            .is_some_and(|width| *width > self.available)
    }
    pub fn paint(
        &mut self,
        context: &windows_canvas::ID2D1DeviceContext,
        bounds: RECT,
        scale: f32,
        model: &Model,
        highlights: &[f32],
        appearance: (bool, bool),
    ) -> windows::core::Result<()> {
        let (native, dark) = appearance;
        canvas::draw(context, scale, |target| {
            let px = 1.0 / scale;
            let width = (bounds.right - bounds.left) as f32 / scale;
            let height = (bounds.bottom - bounds.top) as f32 / scale;
            let colors = colors(dark);
            let ink = colors[1].r;
            let [
                background,
                text,
                disabled,
                scrollbar,
                hover,
                selected,
                accent_brush,
            ] = canvas_result(self.brushes.get(context, &target, colors))?;
            target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
            let outer = RoundedRect {
                rect: Rect::from_xywh(0.0, 0.0, width, height),
                radius_x: 8.0,
                radius_y: 8.0,
            };
            if !native {
                target.fill_rounded_rect(&outer, background);
            }
            let border_grad = if dark {
                style::ElevationGradient {
                    top: [1.0, 1.0, 1.0, 0.14],
                    mid: [1.0, 1.0, 1.0, 0.085],
                    bottom: [1.0, 1.0, 1.0, 0.07],
                    stop: 0.20,
                }
            } else {
                style::ElevationGradient {
                    top: [0.0, 0.0, 0.0, 0.065],
                    mid: [0.0, 0.0, 0.0, 0.08],
                    bottom: [0.0, 0.0, 0.0, 0.12],
                    stop: 0.80,
                }
            };
            target.draw_elevation_border(&outer, border_grad, true, px);
            let bar = model.scrollbar(height);
            let row_right_inset = if bar.is_some() { 10.0 } else { PADDING };
            let row_width = (width - PADDING - row_right_inset).max(0.0);
            target.push_clip(&Rect::from_xywh(
                PADDING,
                PADDING,
                width - 2.0 * PADDING,
                height - 2.0 * PADDING,
            ));
            for index in model.range() {
                let top = PADDING + (index - model.first) as f32 * ROW_HEIGHT;
                let row = RoundedRect {
                    rect: Rect::from_xywh(PADDING, top + 1.5, row_width, ROW_HEIGHT - 3.0),
                    radius_x: 5.0,
                    radius_y: 5.0,
                };
                if model.current == Some(index) {
                    target.fill_rounded_rect(&row, selected);
                    target.fill_rounded_rect(
                        &RoundedRect {
                            rect: Rect::from_xywh(PADDING + 2.0, top + 8.0, 3.0, 16.0),
                            radius_x: 1.5,
                            radius_y: 1.5,
                        },
                        accent_brush,
                    );
                    target.clipped_layout(
                        &self.check,
                        width - if bar.is_some() { 34.0 } else { 28.0 },
                        top + self.check_offset,
                        accent_brush,
                    );
                }
                let progress = highlights.get(index).copied().unwrap_or(0.0);
                if progress > 0.0 {
                    hover.set_color(ColorF::new(
                        ink,
                        ink,
                        ink,
                        (if dark { 0.07 } else { 0.045 }) * progress,
                    ));
                    target.fill_rounded_rect(&row, hover);
                }
                target.clipped_layout(
                    &self.layouts[index],
                    14.0,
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
        neutral(if dark { 0.06 } else { 0.04 }),
        neutral(if dark { 0.075 } else { 0.048 }),
        rgba(palette.accent, 1.0),
    ]
}
