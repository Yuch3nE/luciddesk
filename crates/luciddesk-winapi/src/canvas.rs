//! Canvas drawing with fallible DirectWrite layout and mutable native formats.
pub use windows_canvas::*;

use crate::Win32::Graphics::{
    Direct2D::{self, Common::D2D_RECT_F, D2D1_DRAW_TEXT_OPTIONS_NONE},
    DirectWrite::*,
};
use windows_core::{BOOL, Interface, PCWSTR};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlignment {
    #[default]
    Leading,
    Center,
    Trailing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParagraphAlignment {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WordWrapping {
    #[default]
    Wrap,
    NoWrap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontWeight(pub i32);

impl FontWeight {
    pub const NORMAL: Self = Self(DWRITE_FONT_WEIGHT_NORMAL.0);
    pub const BOLD: Self = Self(DWRITE_FONT_WEIGHT_BOLD.0);
}

fn factory() -> Result<&'static IDWriteFactory> {
    struct SharedFactory(IDWriteFactory);
    // DWriteCreateFactory in shared mode returns a thread-safe factory. The COM binding
    // does not express this guarantee in the IDWriteFactory type.
    unsafe impl Send for SharedFactory {}
    unsafe impl Sync for SharedFactory {}

    static FACTORY: std::sync::OnceLock<SharedFactory> = std::sync::OnceLock::new();
    if let Some(factory) = FACTORY.get() {
        return Ok(&factory.0);
    }
    let factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
    Ok(&FACTORY.get_or_init(|| SharedFactory(factory)).0)
}

#[derive(Clone)]
pub struct TextFormat(IDWriteTextFormat);

impl From<IDWriteTextFormat> for TextFormat {
    fn from(format: IDWriteTextFormat) -> Self {
        Self(format)
    }
}

impl TextFormat {
    pub fn new(family: &str, size: f32) -> Result<Self> {
        Self::with_weight(family, size, FontWeight::NORMAL)
    }

    pub fn with_weight(family: &str, size: f32, weight: FontWeight) -> Result<Self> {
        let wide: Vec<_> = family.encode_utf16().chain(Some(0)).collect();
        let raw = unsafe {
            factory()?.CreateTextFormat(
                PCWSTR(wide.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(weight.0),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                windows_core::w!("en-us"),
            )?
        };
        Ok(Self(raw))
    }

    pub fn with_alignment(self, alignment: TextAlignment) -> Self {
        let alignment = match alignment {
            TextAlignment::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlignment::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlignment::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let _ = unsafe { self.0.SetTextAlignment(alignment) };
        self
    }

    pub fn with_paragraph_alignment(self, alignment: ParagraphAlignment) -> Self {
        let alignment = match alignment {
            ParagraphAlignment::Top => DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            ParagraphAlignment::Center => DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            ParagraphAlignment::Bottom => DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        };
        let _ = unsafe { self.0.SetParagraphAlignment(alignment) };
        self
    }

    pub fn with_word_wrapping(self, wrapping: WordWrapping) -> Self {
        let wrapping = match wrapping {
            WordWrapping::Wrap => DWRITE_WORD_WRAPPING_WRAP,
            WordWrapping::NoWrap => DWRITE_WORD_WRAPPING_NO_WRAP,
        };
        let _ = unsafe { self.0.SetWordWrapping(wrapping) };
        self
    }

    pub fn raw(&self) -> &IDWriteTextFormat {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextMetrics {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub width_including_trailing_whitespace: f32,
    pub height: f32,
    pub layout_width: f32,
    pub layout_height: f32,
    pub line_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitTest {
    /// UTF-16 code-unit index, matching the native edit controls.
    pub text_position: u32,
    pub is_trailing_hit: bool,
    pub is_inside: bool,
    pub bounds: Rect,
}

#[derive(Clone)]
pub struct TextLayout(IDWriteTextLayout);

impl TextLayout {
    pub fn new(text: &str, format: &TextFormat, width: f32, height: f32) -> Result<Self> {
        let wide: Vec<_> = text.encode_utf16().collect();
        let layout = unsafe { factory()?.CreateTextLayout(&wide, format.raw(), width, height)? };
        Ok(Self(layout))
    }

    pub fn raw(&self) -> &IDWriteTextLayout {
        &self.0
    }

    pub fn metrics(&self) -> TextMetrics {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let _ = unsafe { self.0.GetMetrics(&mut metrics) };
        TextMetrics {
            left: metrics.left,
            top: metrics.top,
            width: metrics.width,
            width_including_trailing_whitespace: metrics.widthIncludingTrailingWhitespace,
            height: metrics.height,
            layout_width: metrics.layoutWidth,
            layout_height: metrics.layoutHeight,
            line_count: metrics.lineCount,
        }
    }

    pub fn hit_test_point(&self, point: Vector2) -> HitTest {
        let mut trailing = BOOL::default();
        let mut inside = BOOL::default();
        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
        let _ = unsafe {
            self.0
                .HitTestPoint(point.x, point.y, &mut trailing, &mut inside, &mut metrics)
        };
        HitTest {
            text_position: metrics.textPosition,
            is_trailing_hit: trailing.as_bool(),
            is_inside: inside.as_bool(),
            bounds: Rect::from_xywh(metrics.left, metrics.top, metrics.width, metrics.height),
        }
    }

    pub fn caret_bounds(&self, position: u32, trailing: bool) -> Rect {
        let mut x = 0.0;
        let mut y = 0.0;
        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
        let _ = unsafe {
            self.0
                .HitTestTextPosition(position, trailing, &mut x, &mut y, &mut metrics)
        };
        Rect::from_xywh(x, y, 0.0, metrics.height)
    }

    pub fn max_size(&self) -> (f32, f32) {
        unsafe { (self.0.GetMaxWidth(), self.0.GetMaxHeight()) }
    }

    pub fn set_max_size(&self, width: f32, height: f32) {
        unsafe {
            let _ = self.0.SetMaxWidth(width);
            let _ = self.0.SetMaxHeight(height);
        }
    }
}

pub fn draw_text(
    session: &DrawingSession<'_>,
    text: &str,
    format: &TextFormat,
    rect: &Rect,
    brush: &impl Paint,
) {
    let wide: Vec<_> = text.encode_utf16().collect();
    let rect = D2D_RECT_F {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    };
    let context = session.as_interface::<Direct2D::ID2D1DeviceContext>();
    let brush = brush.as_raw_brush().as_interface::<Direct2D::ID2D1Brush>();
    unsafe {
        context.DrawText(
            &wide,
            format.raw(),
            &rect,
            brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

pub fn draw_text_layout(
    session: &DrawingSession<'_>,
    origin: Vector2,
    layout: &TextLayout,
    brush: &impl Paint,
) {
    let context = session.as_interface::<Direct2D::ID2D1DeviceContext>();
    let brush = brush.as_raw_brush().as_interface::<Direct2D::ID2D1Brush>();
    unsafe {
        context.DrawTextLayout(origin, layout.raw(), brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
    }
}
