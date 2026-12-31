//! Shared DirectWrite symbol collection and Windows fallback.
use crate::control_style as style;

// Share one in-memory collection across windows. windows-text constructors
// can panic, so a failed load or format falls back to the Windows icon font.
pub fn embedded_format(size: f32) -> Option<windows_text::TextFormat> {
    use windows_text::{FontCollection, ParagraphAlignment, TextAlignment, TextFormat, WordWrapping};

    static FONT: std::sync::OnceLock<Option<FontCollection>> = std::sync::OnceLock::new();
    let collection = FONT.get_or_init(|| FontCollection::from_data([style::ICON_FONT_DATA]).ok());
    Some(
        TextFormat::new(style::ICON_FONT_FAMILY, size)
            .with_collection(collection.as_ref()?)
            .with_locale("en-us")
            .with_alignment(TextAlignment::Center)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap),
    )
}

pub fn native_format(size: f32) -> Option<windows::Win32::Graphics::DirectWrite::IDWriteTextFormat> {
    use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, IDWriteTextFormat1};
    std::panic::catch_unwind(|| {
        let format = embedded_format(size)?;
        let native: &IDWriteTextFormat = format.as_interface::<IDWriteTextFormat1>();
        Some(native.clone())
    })
    .ok()
    .flatten()
}

pub fn system_font(name: &str) -> Option<windows_text::FontFace> {
    use windows_text::{FontCollection, FontStyle, FontWeight};

    std::panic::catch_unwind(|| {
        FontCollection::system().find(name, FontWeight::NORMAL, FontStyle::Normal).ok()
    })
    .ok()
    .flatten()
}

/// Private-use glyphs cannot rely on normal text fallback. Check the actual
/// DirectWrite family and glyph coverage before selecting the Windows 11 font.
pub fn system_family() -> &'static str {
    static ICON_FAMILY: std::sync::LazyLock<&'static str> =
        std::sync::LazyLock::new(|| choose_icon_family(|name| icon_coverage(name).unwrap_or(false)));
    *ICON_FAMILY
}

fn choose_icon_family(supports: impl FnOnce(&str) -> bool) -> &'static str {
    use crate::control_style::{FLUENT_ICON_FONT, MDL2_ICON_FONT};
    if supports(FLUENT_ICON_FONT) { FLUENT_ICON_FONT } else { MDL2_ICON_FONT }
}

fn icon_coverage(name: &str) -> windows::core::Result<bool> {
    let Some(font) = system_font(name) else {
        return Ok(false);
    };
    // Check the entire symbol set in one DirectWrite call.
    let face: windows::Win32::Graphics::DirectWrite::IDWriteFontFace = font.to_interface()?;
    // The six-dot handle has its own fallback; its slot is not a Segoe glyph.
    let codes: Vec<_> = style::ICON_GLYPHS
        .iter()
        .copied()
        .filter(|&icon| icon != style::DRAG_HANDLE_ICON)
        .map(|icon| icon.chars().next().unwrap() as u32)
        .chain([0xe921, 0xe922, 0xe923])
        .collect();
    let mut glyphs = vec![0u16; codes.len()];
    unsafe {
        face.GetGlyphIndices(codes.as_ptr(), codes.len() as u32, glyphs.as_mut_ptr())?;
    }
    Ok(!glyphs.contains(&0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downlevel_icon_font_covers_all_application_symbols() {
        assert_eq!(choose_icon_family(|_| false), "Segoe MDL2 Assets");
        assert_eq!(choose_icon_family(|_| true), "Segoe Fluent Icons");
        assert!(icon_coverage("Segoe MDL2 Assets").unwrap());
        assert!(!icon_coverage("LucidDesk nonexistent icon font").unwrap());
        assert!(icon_coverage(system_family()).unwrap());
    }
}
