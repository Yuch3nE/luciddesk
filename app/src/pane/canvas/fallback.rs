//! Immutable DirectWrite fallback shared by formats on the same UI thread.
use crate::pane::assets;
use std::cell::RefCell;
use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_UNICODE_RANGE, DWriteCreateFactory, IDWriteFactory2,
        IDWriteFontFallback, IDWriteTextFormat1,
    },
    canvas::TextFormat,
    core::{Interface, PCWSTR, Result},
};

struct Cached {
    family: &'static str,
    revision: u64,
    mapping: IDWriteFontFallback,
}

thread_local! {
    static CURRENT: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

pub(in crate::pane) fn clear_font_fallback() {
    CURRENT.take();
}

/// Prefer the language default for missing text glyphs, then Windows fallback.
pub fn apply_fallback(format: &TextFormat) -> Result<()> {
    let native: IDWriteTextFormat1 = format.raw().cast()?;
    let mapping = shared(crate::i18n::default_font(), assets::font_revision())?;
    unsafe { native.SetFontFallback(&mapping) }
}

fn shared(family: &'static str, revision: u64) -> Result<IDWriteFontFallback> {
    if let Some(mapping) = CURRENT.with_borrow(|slot| {
        slot.as_ref()
            .filter(|entry| entry.family == family && entry.revision == revision)
            .map(|entry| entry.mapping.clone())
    }) {
        return Ok(mapping);
    }

    // AddMappings copies the system fallback table. Build outside the borrow
    // and publish only on success. Existing formats own their previous mapping.
    let mapping = create(family)?;
    CURRENT.replace(Some(Cached {
        family,
        revision,
        mapping: mapping.clone(),
    }));
    Ok(mapping)
}

fn create(family: &str) -> Result<IDWriteFontFallback> {
    unsafe {
        let factory: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let builder = factory.CreateFontFallbackBuilder()?;
        let wide = windows_sys::wide(family);
        // Private-use icons keep their dedicated font mapping.
        builder.AddMapping(
            &[
                DWRITE_UNICODE_RANGE {
                    first: 0,
                    last: 0xd7ff,
                },
                DWRITE_UNICODE_RANGE {
                    first: 0xf900,
                    last: 0xeffff,
                },
            ],
            &[wide.as_ptr()],
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            1.0,
        )?;
        builder.AddMappings(&factory.GetSystemFontFallback()?)?;
        builder.CreateFontFallback()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_share_fallback_until_language_font_or_system_fonts_change() {
        let _sta = crate::pane::test_support::apartment();
        let family = "Microsoft YaHei UI";
        let first = shared(family, 42).unwrap();
        assert_eq!(first, shared(family, 42).unwrap());
        let second = shared("Segoe UI", 42).unwrap();
        assert_ne!(first, second);
        let updated = shared("Segoe UI", 43).unwrap();
        assert_ne!(second, updated);
        assert_eq!(updated, shared("Segoe UI", 43).unwrap());
    }

    #[test]
    fn graphics_teardown_releases_the_cache_without_detaching_formats() {
        let sta = crate::pane::test_support::apartment();
        let format = TextFormat::new("Segoe UI", 14.0).unwrap();
        apply_fallback(&format).unwrap();
        let native: IDWriteTextFormat1 = format.raw().cast().unwrap();
        let previous = unsafe { native.GetFontFallback().unwrap() };
        assert!(CURRENT.with_borrow(Option::is_some));
        clear_font_fallback();
        assert_eq!(previous, unsafe { native.GetFontFallback().unwrap() });
        apply_fallback(&format).unwrap();
        assert_ne!(previous, unsafe { native.GetFontFallback().unwrap() });
        drop((native, previous, format, sta));
        assert!(CURRENT.with_borrow(Option::is_none));
    }
}
