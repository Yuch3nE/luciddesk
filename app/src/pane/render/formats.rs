//! DirectWrite formats and measurements share one invalidation key.
use super::{assets, canvas, canvas_result};
use crate::pane::{columns, fonts, layout};
use std::cell::OnceCell;
use windows::canvas::{
    FontWeight, ParagraphAlignment, TextAlignment, TextFormat, TextLayout, WordWrapping,
};
use windows::core::Result;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FontKey {
    pub family: u64,
    pub size: u64,
    pub language: &'static str,
}

impl FontKey {
    pub fn current() -> Self {
        Self {
            family: fonts::revision(),
            size: assets::font_revision(),
            language: crate::i18n::language(),
        }
    }
}

pub(super) struct Formats {
    pub key: FontKey,
    pub family: String,
    pub size: f32,
    pub labels: TextFormat,
    pub title: TextFormat,
    pub regular_label: TextFormat,
    pub details: TextFormat,
    pub tab_title: TextFormat,
    pub tab_title_active: TextFormat,
    pub column_label_widths: [f32; 4],
    pub sort_icons: TextFormat,
    pub trailing_text: TextFormat,
    pub icons: TextFormat,
    pub folder_title_emoji: OnceCell<Option<TextFormat>>,
    pub empty_icon: TextFormat,
}

impl Formats {
    pub fn new(key: FontKey) -> Result<Self> {
        let (family, size) = assets::font();
        let format = |size, weight, alignment, wrapping| {
            let format = canvas_result(TextFormat::with_weight(&family, size, FontWeight(weight)))?
                .with_alignment(alignment)
                .with_paragraph_alignment(ParagraphAlignment::Center)
                .with_word_wrapping(wrapping);
            canvas::ellipsis(&format)?;
            Ok::<_, windows::core::Error>(format)
        };
        let single_line =
            |size, weight, alignment| format(size, weight, alignment, WordWrapping::NoWrap);
        let details = single_line(12.0, 400, TextAlignment::Leading)?;
        let mut column_label_widths = [0.0; 4];
        for (width, column) in column_label_widths.iter_mut().zip(columns::ORDER) {
            *width = canvas_result(TextLayout::new(
                columns::label(column),
                &details,
                256.0,
                layout::LIST_HEADER,
            ))?
            .metrics()
            .width_including_trailing_whitespace;
        }
        let icon_family = fonts::icon_family();
        let glyph_format = |size| canvas::glyph_format(icon_family, size, TextAlignment::Center);
        Ok(Self {
            key,
            labels: format(size, 400, TextAlignment::Center, WordWrapping::Wrap)?,
            title: single_line(size + 1.0, 600, TextAlignment::Leading)?,
            regular_label: single_line(size + 1.0, 400, TextAlignment::Leading)?,
            details,
            tab_title: single_line(12.0, 400, TextAlignment::Center)?,
            tab_title_active: single_line(12.0, 500, TextAlignment::Center)?,
            trailing_text: single_line(12.0, 400, TextAlignment::Trailing)?,
            family,
            size,
            column_label_widths,
            sort_icons: glyph_format(10.0)?,
            icons: glyph_format(14.0)?,
            folder_title_emoji: OnceCell::new(),
            empty_icon: glyph_format(18.0)?,
        })
    }
}
