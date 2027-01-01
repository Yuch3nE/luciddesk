//! Immutable DirectWrite fallback shared by formats on the same UI thread.
/// UI-language fallback family and its system-font generation, selected by the host.
#[derive(Clone, Copy)]
pub struct FontFallback<'a> {
    pub family: &'a str,
    pub revision: u64,
}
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
    family: String,
    revision: u64,
    mapping: IDWriteFontFallback,
}

thread_local! {
    static CURRENT: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

pub fn clear_font_fallback() {
    CURRENT.take();
}

/// Prefer the language default for missing text glyphs, then Windows fallback.
///
/// # Errors
/// Returns a DirectWrite error if the fallback mapping cannot be created or applied.
pub fn apply_fallback(format: &TextFormat, fallback: FontFallback<'_>) -> Result<()> {
    let native: IDWriteTextFormat1 = format.raw().cast()?;
    let mapping = shared(fallback.family, fallback.revision)?;
    unsafe { native.SetFontFallback(&mapping) }
}

fn shared(family: &str, revision: u64) -> Result<IDWriteFontFallback> {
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
        family: family.to_owned(),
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
        let _sta = luciddesk_window::composition::ComApartment::enter();
        let family = "Microsoft YaHei UI";
        let first = shared(family, 42).unwrap();
        assert_eq!(first, shared(family, 42).unwrap());
        let second = shared("Segoe UI", 42).unwrap();
        assert_ne!(first, second);
        let updated = shared("Segoe UI", 43).unwrap();
        assert_ne!(second, updated);
        assert_eq!(updated, shared("Segoe UI", 43).unwrap());
        clear_font_fallback();
    }

    #[test]
    fn clearing_the_cache_does_not_detach_live_formats() {
        let sta = luciddesk_window::composition::ComApartment::enter();
        let format = TextFormat::new("Segoe UI", 14.0).unwrap();
        apply_fallback(
            &format,
            FontFallback {
                family: "Segoe UI",
                revision: 1,
            },
        )
        .unwrap();
        let native: IDWriteTextFormat1 = format.raw().cast().unwrap();
        let previous = unsafe { native.GetFontFallback().unwrap() };
        assert!(CURRENT.with_borrow(Option::is_some));
        clear_font_fallback();
        assert_eq!(previous, unsafe { native.GetFontFallback().unwrap() });
        apply_fallback(
            &format,
            FontFallback {
                family: "Segoe UI",
                revision: 1,
            },
        )
        .unwrap();
        assert_ne!(previous, unsafe { native.GetFontFallback().unwrap() });
        clear_font_fallback();
        drop((native, previous, format, sta));
        assert!(CURRENT.with_borrow(Option::is_none));
    }
}
