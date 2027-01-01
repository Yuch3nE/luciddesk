//! DirectWrite font selection for the active interface language.
use luciddesk_ui::control_style as style;
use std::sync::RwLock;
use luciddesk_ui::font_catalog as catalog;
use catalog::enumerate_candidates;
const KEY: &str = "ui_font_family";
static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(super) fn revision() -> u64 { REVISION.load(std::sync::atomic::Ordering::Relaxed) }
static FAMILY: RwLock<String> = RwLock::new(String::new());

pub(super) use luciddesk_ui::icon_font::system_family as icon_family;
pub(super) fn icon_format(size: f32) -> windows::core::Result<windows::canvas::TextFormat> {
    icon_format_and_family(size).map(|(format, _)| format)
}

pub(super) fn icon_format_and_family(size: f32) -> windows::core::Result<(windows::canvas::TextFormat, &'static str)> {
    match luciddesk_ui::icon_font::native_format(size) {
        Some(format) => Ok((format.into(), style::ICON_FONT_FAMILY)),
        None => {
            let family = icon_family();
            Ok((super::canvas::glyph_format(family, size, windows::canvas::TextAlignment::Center)?, family))
        }
    }
}

pub(super) fn drag_handle_layout(
    size: f32,
) -> Option<windows::Win32::Graphics::DirectWrite::IDWriteTextLayout> {
    std::panic::catch_unwind(|| {
        let format = luciddesk_ui::icon_font::embedded_format(size)?;
        let extent = style::HEIGHT;
        windows_text::TextLayout::new(style::DRAG_HANDLE_ICON, &format, extent, extent)
            .to_interface()
            .ok()
    })
    .ok()
    .flatten()
}

/// Prefers Windows 11's native WinUI 3 UI font (`Segoe UI Variable Text`), falling back to `Segoe UI`.
pub(super) fn win11_menu_family() -> &'static str {
    static WIN11_FONT: std::sync::LazyLock<&'static str> = std::sync::LazyLock::new(|| {
        if luciddesk_ui::icon_font::system_font("Segoe UI Variable Text").is_some() {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        }
    });
    *WIN11_FONT
}

pub(super) fn family() -> String { with_family(str::to_owned) }
pub(crate) fn with_family<T>(read: impl FnOnce(&str) -> T) -> T {
    let value = FAMILY.read().unwrap();
    read(if value.is_empty() { crate::i18n::default_font() } else { &value })
}
fn set(value: String) {
    *FAMILY.write().unwrap() = value;
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
pub(super) fn installed() -> Vec<String> {
    enumerate_candidates(crate::i18n::font_sample(), crate::i18n::default_font(), &std::sync::atomic::AtomicBool::new(false))
}

pub(super) struct CandidateLoad {
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    receiver: std::sync::mpsc::Receiver<Vec<String>>,
}
impl CandidateLoad {
    pub(super) fn start() -> Result<Self, String> {
        let sample = crate::i18n::font_sample();
        let default = crate::i18n::default_font();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancelled.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        // Reuse one scanning thread to bound concurrent scans and per-thread
        // font caches when the settings window is reopened.
        font_worker()?.send(FontScan { sample, default, stop, sender })
            .map_err(|error| error.to_string())?;
        Ok(Self { cancelled, receiver })
    }
    pub(super) fn poll(&self) -> Result<Vec<String>, std::sync::mpsc::TryRecvError> { self.receiver.try_recv() }
}
struct FontScan {
    sample: &'static str,
    default: &'static str,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    sender: std::sync::mpsc::Sender<Vec<String>>,
}
fn font_worker() -> Result<&'static std::sync::mpsc::Sender<FontScan>, String> {
    static WORKER: std::sync::OnceLock<Result<std::sync::mpsc::Sender<FontScan>, String>> = std::sync::OnceLock::new();
    WORKER.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel::<FontScan>();
        std::thread::Builder::new().name("font-candidates".into()).spawn(move || {
            for request in receiver {
                let names = enumerate_candidates(request.sample, request.default, &request.stop);
                if !request.stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = request.sender.send(names);
                }
            }
        }).map_err(|error| error.to_string())?;
        Ok(sender)
    }).as_ref().map_err(Clone::clone)
}
impl Drop for CandidateLoad {
    fn drop(&mut self) { self.cancelled.store(true, std::sync::atomic::Ordering::Relaxed); }
}
// Startup and save resolve just one family, never the whole catalog.
pub(super) fn available(name: &str) -> bool {
    catalog::resolve(name, crate::i18n::font_sample()).is_some()
}

pub(super) fn load(store: &luciddesk_storage::WorkspaceStore) -> Result<(), String> {
    let saved = store
        .preference(KEY)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    if saved.is_empty() {
        set(String::new());
    } else {
        set(catalog::resolve(&saved, crate::i18n::font_sample()).unwrap_or_default());
    }
    Ok(())
}
pub(super) fn save(store: &luciddesk_storage::WorkspaceStore, name: &str) -> Result<(), String> {
    let default = crate::i18n::default_font();
    let saved = if name == default {
        String::new()
    } else {
        let resolved = catalog::resolve(name, crate::i18n::font_sample())
            .ok_or_else(|| crate::i18n::text("font-unavailable").to_string())?;
        if resolved == default { String::new() } else { resolved }
    };
    store.save_preference(KEY, &saved).map_err(|e| e.to_string())?;
    set(saved);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_load_uses_requested_language_and_can_be_cancelled() {
        let expected = crate::i18n::with_locale(5, installed);
        let load = crate::i18n::with_locale(5, || CandidateLoad::start().unwrap());
        let names = load.receiver.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(names, expected);
        let cancelled = load.cancelled.clone();
        drop(load);
        assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
        assert!(enumerate_candidates("Aa", "Segoe UI", &cancelled).is_empty());
    }

    #[test]
    fn candidates_follow_language_and_prefer_its_default() {
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let names = installed();
                assert!(!names.is_empty());
                assert!(names.iter().all(|name| available(name)));
                if names.iter().any(|name| name == crate::i18n::default_font()) {
                    assert_eq!(names[0], crate::i18n::default_font());
                }
            });
        }
    }

    #[test]
    fn embedded_font_covers_the_entire_icon_catalog() {
        use windows::Win32::Graphics::DirectWrite::*;
        let format = icon_format(14.0).unwrap();
        unsafe {
            let collection = format.raw().GetFontCollection().unwrap();
            assert_eq!(collection.GetFontFamilyCount(), 1);
            let family = collection.GetFontFamily(0).unwrap();
            let font = family.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
            ).unwrap();
            for &icon in style::ICON_GLYPHS {
                assert_eq!(icon.encode_utf16().count(), 1);
                let code = icon.chars().next().unwrap() as u32;
                assert!(font.HasCharacter(code).unwrap().as_bool(), "missing U+{code:X}");
            }
            assert!(!font.HasCharacter('A' as u32).unwrap().as_bool());
        }
    }
    #[test]
    fn localized_names_and_case_resolve_to_the_catalog_entry() {
        assert_eq!(catalog::resolve("segoe ui", "Aa").as_deref(), Some("Segoe UI"));
        if catalog::resolve("SimSun", "中文").is_some() {
            assert_eq!(catalog::resolve("宋体", "中文").as_deref(), Some("SimSun"));
        }
    }

    #[test]
    fn invalid_family_names_cannot_trigger_fallback() {
        for name in ["", "@SimSun", "Segoe UI\0suffix", "LucidDesk nonexistent font 82947"] {
            assert!(!available(name));
        }
        assert!(catalog::resolve("Segoe UI", "A\u{10ffff}").is_none());
    }
    #[test]
    fn font_candidates_exclude_symbols_vertical_faces_and_missing_glyphs() {
        let names = installed();
        assert!(
            names
                .iter()
                .any(|name| name == super::super::assets::UI_FONT)
        );
        assert!(
            names
                .iter()
                .all(|name| !name.starts_with('@') && available(name))
        );
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        assert!(save(&store, "LucidDesk nonexistent font 82947").is_err());
        assert!(store.preference(KEY).unwrap().is_none());
    }
    #[test]
    fn font_switch_updates_live_layout_persists_and_missing_fonts_fall_back() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(String);
        impl Drop for Restore {
            fn drop(&mut self) {
                set(self.0.clone());
            }
        }
        let _restore = Restore(FAMILY.read().unwrap().clone());
        set(crate::i18n::default_font().into());
        let names = installed();
        let alternative = names
            .iter()
            .find(|name| name.as_str() == "SimSun")
            .or_else(|| {
                names
                    .iter()
                    .find(|name| name.as_str() != super::super::assets::UI_FONT)
            })
            .expect("another installed Chinese font");
        let mut state = super::super::tests::test_state();
        state
            .workspace
            .set_appearance(luciddesk_core::PanelTheme::Dark, luciddesk_core::Backdrop::Mica);
        let model = super::super::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        let mut renderer = super::super::render::Renderer::new().unwrap();
        let before = renderer.pixels(420, 300, 1.0, &model).unwrap();
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        save(&store, alternative).unwrap();
        assert_eq!(family(), *alternative);
        assert_ne!(before, renderer.pixels(420, 300, 1.0, &model).unwrap());
        assert_eq!(
            store.preference(KEY).unwrap().as_deref(),
            Some(alternative.as_str())
        );
        set(String::new());
        load(&store).unwrap();
        assert_eq!(family(), *alternative);
        store.save_preference(KEY, "Removed font 928471").unwrap();
        load(&store).unwrap();
        assert_eq!(family(), super::super::assets::UI_FONT);
    }
}
