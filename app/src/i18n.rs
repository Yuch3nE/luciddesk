//! Compressed Fluent resources. Catalogs stay alive while the active language can change at runtime.
use flate2::read::DeflateDecoder;
#[cfg(test)]
use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use std::{
    collections::HashMap,
    io::Read,
    sync::{LazyLock, OnceLock, atomic::{AtomicUsize, Ordering}},
};

pub const LANGUAGES: [(&str, &str); 8] = [
    ("system", "System"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("en-US", "English"),
    ("ja-JP", "日本語"),
    ("ko-KR", "한국어"),
    ("de-DE", "Deutsch"),
    ("ru-RU", "Русский"),
];
const SOURCES: [&[u8]; 7] = [
    include_bytes!(concat!(env!("OUT_DIR"), "/zh-CN.ftl.deflate")),
    include_bytes!(concat!(env!("OUT_DIR"), "/zh-TW.ftl.deflate")),
    include_bytes!(concat!(env!("OUT_DIR"), "/en-US.ftl.deflate")),
    include_bytes!(concat!(env!("OUT_DIR"), "/ja-JP.ftl.deflate")),
    include_bytes!(concat!(env!("OUT_DIR"), "/ko-KR.ftl.deflate")),
    include_bytes!(concat!(env!("OUT_DIR"), "/de-DE.ftl.deflate")),
    include_bytes!(concat!(env!("OUT_DIR"), "/ru-RU.ftl.deflate")),
];
static ACTIVE: AtomicUsize = AtomicUsize::new(usize::MAX);
// Keep separate from pane visibility's WM_APP + 196..=198 lifecycle messages.
pub const CHANGED: u32 = 0x8000 + 200;
struct Translation {
    text: Box<str>,
    // Only native window titles and editor cues request a UTF-16 pointer.
    wide: OnceLock<Box<[u16]>>,
}

impl Translation {
    fn wide(&self) -> *const u16 {
        self.wide
            .get_or_init(|| windows_sys::wide(self.text.as_ref()).into_boxed_slice())
            .as_ptr()
    }
}

enum Message {
    Label(Translation),
    Template(Box<str>),
}

// build/locales.rs emits one shared ID list and a NUL-delimited list per language.
static IDS: LazyLock<HashMap<Box<str>, usize>> = LazyLock::new(|| {
    decompress(include_bytes!(concat!(env!("OUT_DIR"), "/ids.deflate")))
        .split_terminator('\0')
        .enumerate()
        .map(|(index, key)| (key.into(), index))
        .collect()
});
static CATALOGS: [OnceLock<Box<[Message]>>; SOURCES.len()] = [const { OnceLock::new() }; SOURCES.len()];

fn decompress(bytes: &[u8]) -> String {
    let mut text = String::new();
    DeflateDecoder::new(bytes)
        .read_to_string(&mut text)
        .expect("valid compressed Fluent resource");
    text
}

#[cfg(test)]
fn bundle(i: usize, source: String) -> FluentBundle<FluentResource> {
    let resource = FluentResource::try_new(source).expect("validated Fluent resource");
    let mut bundle = FluentBundle::new_concurrent(vec![LANGUAGES[i + 1].0.parse().unwrap()]);
    bundle.set_use_isolating(false);
    bundle.add_resource(resource).expect("unique message IDs");
    bundle
}

fn catalog(i: usize) -> Box<[Message]> {
    decompress(SOURCES[i])
        .split_terminator('\0')
        .map(|text| {
            if text.contains('\x1f') {
                Message::Template(text.into())
            } else {
                Message::Label(Translation { text: text.into(), wide: OnceLock::new() })
            }
        })
        .collect()
}

fn message(locale: usize, id: &str) -> Option<&'static Message> {
    let index = *IDS.get(id)?;
    CATALOGS[locale].get_or_init(|| catalog(locale)).get(index)
}

pub fn resolve(language: &str) -> usize {
    let tag = language.replace('_', "-").to_ascii_lowercase();
    let parts: Vec<_> = tag.split('-').collect();
    match parts[0] {
        "zh" if parts.contains(&"hant")
            || (!parts.contains(&"hans")
                && parts.iter().any(|v| matches!(*v, "tw" | "hk" | "mo"))) =>
        {
            1
        }
        "zh" => 0,
        "ja" => 3,
        "ko" => 4,
        "de" => 5,
        "ru" => 6,
        _ => 2,
    }
}
fn system_language() -> String {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut name = [0u16; 85];
    let count = unsafe {
        LCIDToLocaleName(
            u32::from(GetUserDefaultUILanguage()),
            name.as_mut_ptr(),
            85,
            0,
        )
    };
    if count > 1 {
        String::from_utf16_lossy(&name[..count as usize - 1])
    } else {
        "en-US".into()
    }
}
pub fn initialize(store: &luciddesk_storage::WorkspaceStore) -> Result<bool, String> {
    let selected = store
        .preference("language")
        .map_err(|e| e.to_string())?
        .unwrap_or_else(|| "system".into());
    let language = if selected == "system" {
        system_language()
    } else {
        selected
    };
    let next = resolve(&language);
    #[cfg(test)]
    if TEST_LOCALE.with(|value| value.get().is_some()) {
        return Ok(TEST_LOCALE.with(|value| value.replace(Some(next))) != Some(next));
    }
    Ok(ACTIVE.swap(next, Ordering::Relaxed) != next)
}
fn active() -> usize {
    #[cfg(test)]
    if let Some(locale) = TEST_LOCALE.with(std::cell::Cell::get) {
        return locale;
    }
    // Unit tests that construct isolated UI models keep their original Chinese fixtures.
    let current = ACTIVE.load(Ordering::Relaxed);
    if current != usize::MAX { return current; }
    let initial = if cfg!(test) { 0 } else { resolve(&system_language()) };
    match ACTIVE.compare_exchange(usize::MAX, initial, Ordering::Relaxed, Ordering::Relaxed) {
        Ok(_) => initial,
        Err(value) => value,
    }

}
pub fn language() -> &'static str { LANGUAGES[active() + 1].0 }

fn label(id: &str) -> Option<&'static Translation> {
    [active(), 2].into_iter().find_map(|index| match message(index, id)? {
        Message::Label(label) => Some(label),
        Message::Template(_) => None,
    })
}
pub fn text(id: &'static str) -> &'static str {
    label(id).map_or(id, |entry| &entry.text)
}
pub fn wide(id: &'static str) -> *const u16 {
    label(id).expect("static translated text").wide()
}
pub fn format(id: &str, values: &[(&str, String)]) -> String {
    format_locale(active(), id, values)
}
// Diagnostic rendering never changes the UI language, even on a worker thread.
pub(crate) fn english(id: &str, values: &[(&str, String)]) -> String {
    format_locale(2, id, values)
}

// Some older Result<_, String> APIs have already resolved their message.
// Only inspect already loaded catalogs. Match complete labels or the exact
// wrapper of a known single-argument error, preserving its data verbatim.
pub(crate) fn english_error(value: &str) -> Option<String> {
    // Include English so callers can distinguish an existing UI label from a raw OS error.
    CATALOGS.iter().find_map(|slot| {
        let messages = slot.get()?;
        if let Some(index) = messages.iter().position(|entry| {
            matches!(entry, Message::Label(label) if label.text.as_ref() == value)
        }) && let Message::Label(label) = CATALOGS[2].get_or_init(|| catalog(2)).get(index)? {
            return Some(label.text.to_string());
        }
        ["ui-could-not-load-app-icon", "ui-could-not-save-group", "update-recovery-required",
            "ui-could-not-open-powertoys-peek", "ui-cannot-read-folder-check-the-path-and-permissions-n"].into_iter().find_map(|key| {
            let Message::Template(pattern) = messages.get(*IDS.get(key)?)? else { return None };
            let (prefix, rest) = pattern.split_once('\x1f')?;
            let (name, suffix) = rest.split_once('\x1f')?;
            if (prefix.is_empty() && suffix.is_empty()) || suffix.contains('\x1f') { return None; }
            let data = value.strip_prefix(prefix)?.strip_suffix(suffix)?;
            Some(english(key, &[(name, data.to_owned())]))
        })
    })
}

fn format_locale(locale: usize, id: &str, values: &[(&str, String)]) -> String {
    for index in [locale, 2] {
        match message(index, id) {
            Some(Message::Label(label)) => return label.text.to_string(),
            Some(Message::Template(pattern)) => {
                if let Some(text) = interpolate(pattern, values) {
                    return text;
                }
            }
            None => {}
        }
    }
    id.to_owned()
}

// Alternating literal text and variable names. Never re-parse user-provided text.
fn interpolate(pattern: &str, values: &[(&str, String)]) -> Option<String> {
    let mut parts = pattern.split('\x1f');
    let mut text = String::with_capacity(pattern.len());
    text.push_str(parts.next()?);
    while let Some(name) = parts.next() {
        let (_, value) = values.iter().rev().find(|(key, _)| *key == name)?;
        text.push_str(value);
        text.push_str(parts.next()?);
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(index: usize) -> String {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        std::fs::read_to_string(directory.join(format!("{}.ftl", LANGUAGES[index + 1].0))).unwrap()
    }

    #[test]
    fn embedded_catalogs_match_the_original_utf8_sources() {
        for index in 0..SOURCES.len() {
            let original = source(index);
            let keys: Vec<_> = original.lines()
                .filter(|line| !line.starts_with('#'))
                .filter_map(|line| line.split_once(" = ").map(|(key, _)| key))
                .collect();
            assert_eq!(IDS.len(), keys.len());
            assert_eq!(catalog(index).len(), keys.len());
            for (position, key) in keys.iter().enumerate() {
                assert_eq!(IDS[*key], position);
            }
        }
    }

    #[test]
    fn native_strings_are_created_on_demand_and_keep_a_stable_address() {
        let data = catalog(0);
        let cached = || data.iter().filter(|entry| {
            matches!(entry, Message::Label(label) if label.wide.get().is_some())
        }).count();
        assert_eq!(cached(), 0);
        let Message::Label(about) = &data[IDS["ui-about"]] else { panic!() };
        let first = about.wide();
        assert_eq!(about.wide(), first);
        assert_eq!(about.wide.get().unwrap().as_ref(), windows_sys::wide("关于"));
        assert_eq!(cached(), 1);
    }

    #[test]
    fn substitution_uses_the_last_value_and_falls_back_for_missing_arguments() {
        assert_eq!(interpolate("a\x1fx\x1fb\x1fx\x1f", &[("x", "old".into()), ("x", "new".into())]),
            Some("anewbnew".into()));
        for id in ["unknown-message", "desktop-diagnostic-id"] {
            assert_eq!(format_locale(0, id, &[]), id);
        }
    }

    #[test]
    fn live_selection_refreshes_text_and_keeps_borrowed_strings_valid() {
        with_locale(0, || {
            let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
            let original = text("ui-about");
            let original_wide = wide("ui-about");
            for (code, expected) in [("en-US", "About"), ("de-DE", "Info"), ("zh-CN", "关于")] {
                store.save_preference("language", code).unwrap();
                assert!(initialize(&store).unwrap());
                assert_eq!(language(), code);
                if code != "de-DE" { assert_eq!(text("ui-about"), expected); }
                assert!(!initialize(&store).unwrap());
                assert_eq!(original, "关于");
                assert_eq!(unsafe { *original_wide }, '关' as u16);
            }
            assert_eq!(store.preference("language").unwrap().as_deref(), Some("zh-CN"));
        });
    }

    #[test]
    fn system_locale_matching() {
        for (name, expected) in [
            ("zh-HK", 1),
            ("zh-Hans-TW", 0),
            ("zh-Hant", 1),
            ("en-GB", 2),
            ("ja", 3),
            ("ko-KR", 4),
            ("de-AT", 5),
            ("ru-RU", 6),
            ("fr-FR", 2),
        ] {
            assert_eq!(resolve(name), expected, "{name}");
        }
    }
    #[test]
    fn error_descriptions_preserve_diagnostics_and_separate_sections() {
        let error = "Access denied (0x80070005)\nAdditional COM detail";
        let path = "C:\\Users\\测试\\A & B\\diagnostic.log";
        for locale in 0..SOURCES.len() {
            let log = format_locale(locale, "desktop-diagnostic-id", &[("id", "12345-6".into())]);
            let warning = format_locale(locale, "ui-desktop-connection-warning", &[
                ("error", error.into()), ("log", log.clone()),
            ]);
            assert!(warning.contains(&format!("\n{error}\n\n{log}")), "{locale}: {warning}");
            assert_eq!(warning.matches("12345-6").count(), 1);
            assert!(format_locale(locale, "desktop-manager-guidance", &[("manager", "Stardock Fences".into())]).contains("Stardock Fences"));
            let opening = format_locale(locale, "error-open-item", &[
                ("path", path.into()), ("error", error.into()),
            ]);
            assert!(opening.contains(&format!("\n{path}\n\n")), "{locale}: {opening}");
            assert!(opening.ends_with(error));
            let log_failure = format_locale(locale, "ui-desktop-log-failed", &[("error", error.into())]);
            assert!(log_failure.ends_with(error));
        }
        let rollback = format_locale(0, "ui-restore-failed-rollback-failed-previous-backup", &[
            ("error", "restore HRESULT=0x80070005".into()),
            ("rollback_error", "rollback HRESULT=0x80070020".into()), ("backup_path", path.into()),
        ]);
        assert!(rollback.contains("\nrestore HRESULT=0x80070005\n\n"));
        assert!(rollback.contains("\nrollback HRESULT=0x80070020\n\n"));
        assert!(rollback.ends_with(path));
    }

    #[test]
    fn backup_failure_translations_separate_details_and_keep_failure_text() {
        const FAILURE_STEMS: [&[&str]; SOURCES.len()] = [
            &["失败"], &["失敗"], &["fail"], &["失敗", "できません"], &["실패", "못했"],
            &["fehl"], &["ошиб", "не удалось", "не выполнен"],
        ];
        for (locale, stems) in FAILURE_STEMS.iter().enumerate() {
            for (id, args) in [
                ("backup-task-failed", vec![("error", "backup error 0x80070005".into())]),
                ("configuration-operation-failed", vec![("error", "configuration error 0x80070020".into())]),
                ("ui-restore-failed-rollback-failed-previous-backup", vec![
                    ("error", "restore error 0x80070005".into()),
                    ("rollback_error", "rollback error 0x80070020".into()),
                    ("backup_path", "C:\\Backups\\配置.db".into()),
                ]),
            ] {
                let message = format_locale(locale, id, &args);
                let first_line = message.lines().next().unwrap_or_default().to_lowercase();
                assert!(stems.iter().any(|stem| first_line.contains(*stem)), "{locale}/{id}: {message}");
                for (_, value) in &args {
                    assert!(message.contains(&format!("\n{value}")), "{locale}/{id}: {message}");
                    assert_eq!(message.matches(value.as_str()).count(), 1);
                }
            }
        }
    }

    #[test]
    fn all_messages_format_in_all_languages() {
        let primary = source(0);
        let variables = |line: &str| {
            let mut names: Vec<_> = line.split("{ $").skip(1)
                .map(|part| part.split(' ').next().unwrap().to_owned()).collect();
            names.sort();
            names
        };
        let source_variables: std::collections::HashMap<_, _> = primary.lines()
            .filter(|line| !line.starts_with('#') && line.contains(" = "))
            .map(|line| (line.split(" = ").next().unwrap(), variables(line))).collect();
        let ids: Vec<_> = primary
            .lines()
            .filter(|l| !l.starts_with('#') && l.contains(" = "))
            .map(|l| l.split(" = ").next().unwrap())
            .collect();
        for index in 0..SOURCES.len() {
            let source = source(index);
            let other: Vec<_> = source
                .lines()
                .filter(|l| !l.starts_with('#') && l.contains(" = "))
                .map(|l| l.split(" = ").next().unwrap())
                .collect();
            assert_eq!(ids, other);
            let original = bundle(index, source.clone());
            for line in source
                .lines()
                .filter(|l| !l.starts_with('#') && l.contains(" = "))
            {
                let id = line.split(" = ").next().unwrap();
                assert_eq!(variables(line), source_variables[id], "{index}/{id}: translation parameters differ");
                let names = variables(line);
                let values: Vec<_> = names.iter()
                    .map(|name| (name.as_str(), format!("{name}: 变量 {{ $error }}\n\x1f\\测试")))
                    .collect();
                let mut args = FluentArgs::new();
                for (name, value) in &values {
                    args.set(*name, value.as_str());
                }
                let pattern = original.get_message(id).unwrap().value().unwrap();
                let mut errors = Vec::new();
                let text = original.format_pattern(pattern, Some(&args), &mut errors);
                assert!(errors.is_empty(), "{index}/{id}: {errors:?}");
                assert!(!text.is_empty());
                assert_eq!(format_locale(index, id, &values), text, "{index}/{id}");
            }
        }
    }
}

pub fn default_font() -> &'static str {
    match active() {
        0 => "Microsoft YaHei UI",
        1 => "Microsoft JhengHei UI",
        3 => "Yu Gothic UI",
        4 => "Malgun Gothic",
        _ => "Segoe UI",
    }
}
pub fn font_sample() -> &'static str {
    match active() {
        0 => "中文标签文件设置AaZz0123456789",
        1 => "中文標籤檔案設定AaZz0123456789",
        3 => "日本語設定あいうアイウAaZz0123456789",
        4 => "한국어설정파일AaZz0123456789",
        5 => "ÄÖÜäöüßAaZz0123456789",
        6 => "РусскийязыкЁёAaZz0123456789",
        _ => "AaZz0123456789",
    }
}

#[cfg(test)]
thread_local! { static TEST_LOCALE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) }; }
#[cfg(test)]
pub fn with_locale<T>(locale: usize, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<usize>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_LOCALE.set(self.0);
        }
    }
    let _restore = Restore(TEST_LOCALE.replace(Some(locale)));
    run()
}
