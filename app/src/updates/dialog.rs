use super::{Controller, Route, Source, http};
use crate::i18n;
use luciddesk_ui::dialogs::{
    ProgressDialogEvent as Event, ProgressDialogNote as Note, ProgressDialogState, ProgressNoteTone,
    ProgressStatusTone, show_progress_dialog,
};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const CURRENT_ZH: &str = include_str!(concat!(env!("OUT_DIR"), "/CHANGELOG.md"));
const CURRENT_EN: &str = include_str!(concat!(env!("OUT_DIR"), "/CHANGELOG.en.md"));

fn current_notes(chinese_source: bool) -> (String, Vec<Note>) {
    let version = env!("CARGO_PKG_VERSION");
    for markdown in [chinese_source.then_some(CURRENT_ZH), Some(CURRENT_EN)].into_iter().flatten() {
        let mut lines = markdown.lines();
        if let Some(heading) = lines.next().and_then(|line| line.strip_prefix("## "))
            && let Some(notes) = parse_notes(lines, usize::MAX)
        {
            return (format!("LucidDesk v{heading}"), notes);
        }
    }
    (format!("LucidDesk v{version}"), vec![Note::Paragraph(i18n::text("update-notes-unavailable").into())])
}

pub(crate) fn show_current_notes(owner: isize, backdrop: luciddesk_core::BackdropKind) -> bool {
    let (subtitle, notes) = current_notes(matches!(i18n::language(), "zh-CN" | "zh-TW"));
    crate::pane::with_interface_font(luciddesk_ui::dialogs::set_message_font);
    luciddesk_ui::dialogs::show_release_notes(
        owner, i18n::text("update-current-notes"), &subtitle, backdrop, notes.into(), i18n::text("ui-close"),
    )
}

#[derive(Clone, Copy)]
enum Action {
    Download,
    Install,
    OpenRelease,
}

/// Returns whether the user chose to open the external release page.
pub(crate) enum ShowError {
    Create,
    Action(String),
}

pub(crate) fn show(
    owner: isize,
    controller: &RefCell<Controller>,
    backdrop: luciddesk_core::BackdropKind,
) -> Result<(), ShowError> {
    let (version, installable) = {
        let updates = controller.borrow();
        (
            updates.available_version().map(str::to_owned),
            updates.can_install(),
        )
    };
    let Some(version) = version else {
        return Ok(());
    };
    let title = i18n::format("update-available", &[("version", version.clone())]);
    let subtitle = if installable {
        i18n::format(
            "update-dialog-version-restart",
            &[("version", env!("CARGO_PKG_VERSION").to_owned())],
        )
    } else {
        i18n::format(
            "update-dialog-version",
            &[("version", env!("CARGO_PKG_VERSION").to_owned())],
        )
    };
    let mut notes = Notes::start(controller.borrow().route(), &version, matches!(i18n::language(), "zh-CN" | "zh-TW"));
    let mut open_download = false;
    let mut action_failed = false;
    let view = |updates: &Controller, details: &Arc<[Note]>, action_failed| {
        let ready = updates.ready_to_install();
        let running = updates.installer_running();
        let available = updates.available_version() == Some(version.as_str());
        let installable = available && updates.can_install();
        let failed = action_failed || updates.install_failed;
        let (action, primary) = if ready {
            (Action::Install, "update-install-restart")
        } else if running || installable && !failed {
            (Action::Download, "update-download-package")
        } else if installable {
            (Action::Download, "update-retry-download")
        } else {
            (Action::OpenRelease, "update-open-page")
        };
        (
            ProgressDialogState {
                details: Arc::clone(details),
                status: if failed {
                    i18n::text("update-install-failed").into()
                } else if updates.busy() {
                    updates.status()
                } else {
                    String::new()
                },
                status_tone: if failed {
                    ProgressStatusTone::Danger
                } else if ready {
                    ProgressStatusTone::Success
                } else if updates.busy() {
                    ProgressStatusTone::Accent
                } else {
                    ProgressStatusTone::Neutral
                },
                download_percent: updates.download_percent(),
                primary: i18n::text(primary),
                cancel: i18n::text(if running {
                    "dialog-cancel"
                } else {
                    "update-later"
                }),
                primary_enabled: ready || !updates.busy(),
                cancel_enabled: !running || updates.can_cancel_install(),
            },
            action,
        )
    };
    crate::pane::with_interface_font(luciddesk_ui::dialogs::set_message_font);
    let (initial, mut action) = view(&controller.borrow(), &notes.text, false);
    let shown = show_progress_dialog(owner, &title, &subtitle, backdrop, initial, |event| {
        notes.poll();
        let mut updates = controller.borrow_mut();
        updates.poll();
        match event {
            Event::Poll => {}
            Event::Primary => {
                let result = match action {
                    Action::Install if updates.ready_to_install() => updates.approve_install(),
                    Action::Download
                        if updates.available_version() == Some(version.as_str())
                            && updates.can_install() =>
                    {
                        updates.install()
                    }
                    Action::OpenRelease if !updates.busy() => {
                        open_download = true;
                        return None;
                    }
                    _ => Ok(()),
                };
                action_failed = result.is_err();
                if let Err(error) = result {
                    let component = match action {
                        Action::Install => "update.approve",
                        Action::Download => "update.download",
                        Action::OpenRelease => "update.open_release",
                    };
                    crate::error_report::log(component, &error);
                }
            }
            Event::Cancel => {
                if !updates.installer_running() || updates.can_cancel_install() {
                    match updates.cancel_install() {
                        Ok(()) => return None,
                        Err(error) => {
                            action_failed = true;
                            crate::error_report::log("update.cancel", &error);
                        }
                    }
                }
            }
        }
        let (state, next_action) = view(&updates, &notes.text, action_failed);
        action = next_action;
        Some(state)
    });
    // Window destruction and application shutdown may bypass the dialog's Cancel command.
    if controller.borrow().can_cancel_install() {
        controller.borrow_mut().cancel_install().map_err(ShowError::Action)?;
    }
    if !shown { return Err(ShowError::Create); }
    if open_download {
        let page = controller.borrow().release_page().to_owned();
        open_release_page(owner, &page).map_err(ShowError::Action)?;
    }
    Ok(())
}

fn open_release_page(owner: isize, page: &str) -> Result<(), String> {
    luciddesk_shell::open_shell_identity(
        owner,
        &luciddesk_core::ShellIdentity::Namespace {
            parsing_name: page.into(),
        },
    )
    .map_err(|error| error.to_string())
}

struct Notes {
    text: Arc<[Note]>,
    result: Option<mpsc::Receiver<Option<Vec<Note>>>>,
    cancel: Arc<AtomicBool>,
}

impl Notes {
    fn start(route: Route, version: &str, chinese_source: bool) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let canceled = Arc::clone(&cancel);
        let version = version.to_owned();
        let (send, receive) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("release-notes".into())
            .spawn(move || {
                let _ = send.send(route.sources().find_map(|source| {
                    fetch_notes(source, &version, chinese_source, || canceled.load(Ordering::Relaxed))
                }));
            })
            .is_ok();
        Self {
            text: Arc::new([Note::Paragraph(i18n::text(if started {
                "update-notes-loading"
            } else {
                "update-notes-unavailable"
            }).into())]),
            result: started.then_some(receive),
            cancel,
        }
    }

    fn poll(&mut self) {
        if let Some(result) = &self.result {
            match result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Some(text)) => self.text = text.into(),
                _ => self.text = Arc::new([Note::Paragraph(i18n::text("update-notes-unavailable").into())]),
            }
            self.result = None;
        }
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn fetch_notes(source: Source, version: &str, chinese_source: bool, canceled: impl Fn() -> bool) -> Option<Vec<Note>> {
    let files: &[_] = if chinese_source {
        &["CHANGELOG.md", "CHANGELOG.en.md"]
    } else {
        &["CHANGELOG.en.md"]
    };
    for tag in [format!("v{version}"), version.to_owned()] {
        for file in files {
            if canceled() {
                return None;
            }
            let (host, path) = match source {
                Source::GitHub => ("raw.githubusercontent.com", format!("/Yuch3nE/luciddesk/refs/tags/{tag}/{file}")),
                Source::Cnb => (source.host(), format!("/yuchen95/luciddesk/-/git/raw/{tag}/{file}")),
            };
            let bytes = match http::get(host, &path, &canceled) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(_) => return None,
            };
            if let Ok(markdown) = std::str::from_utf8(&bytes)
                && let Some(notes) = release_section(markdown, version)
            {
                return Some(notes);
            }
        }
    }
    None
}

fn release_section(markdown: &str, version: &str) -> Option<Vec<Note>> {
    parse_notes(super::changelog::version_lines(markdown, version).skip(1), 16_000)
}

struct ParsedSection {
    title: String,
    is_callout: bool,
    items: Vec<(ProgressNoteTone, String)>,
}

fn parse_notes<'a>(section: impl Iterator<Item = &'a str>, mut remaining: usize) -> Option<Vec<Note>> {
    let mut intro: Vec<String> = Vec::new();
    let mut sections: Vec<ParsedSection> = Vec::new();

    for line in section.map(str::trim).filter(|line| !line.is_empty()) {
        if is_html_comment(line) {
            continue;
        }
        if let Some(item) = line.strip_prefix("- ") {
            let text: String = rich_inline_line(item).chars().take(remaining).collect();
            if !text.is_empty() {
                remaining = remaining.saturating_sub(text.chars().count() + 1);
                if sections.is_empty() {
                    sections.push(ParsedSection {
                        title: i18n::text("update-notes-default-section").into(),
                        is_callout: false,
                        items: Vec::new(),
                    });
                }
                let current = sections.last_mut().unwrap();
                let tone = classify_item_tone(&current.title, &text);
                current.items.push((tone, text));
            }
        } else if line.starts_with('#') {
            let raw_title = line.trim_start_matches('#').trim_start();
            let title: String = plain_line(raw_title).chars().take(remaining).collect();
            if !title.is_empty() {
                remaining = remaining.saturating_sub(title.chars().count() + 1);
                let is_callout = is_upgrade_heading(&title);
                sections.push(ParsedSection {
                    title,
                    is_callout,
                    items: Vec::new(),
                });
            }
        } else {
            let text: String = rich_inline_line(line).chars().take(remaining).collect();
            if !text.is_empty() {
                remaining = remaining.saturating_sub(text.chars().count() + 1);
                if let Some(current) = sections.last_mut()
                    && let Some((_, last)) = current.items.last_mut()
                {
                    last.push(' ');
                    last.push_str(&text);
                } else {
                    intro.push(text);
                }
            }
        }
        if remaining == 0 {
            break;
        }
    }

    format_notes(&intro, &sections)
}

fn format_notes(intro: &[String], sections: &[ParsedSection]) -> Option<Vec<Note>> {
    let mut notes = Vec::new();
    let regular_sections = sections.iter().filter(|s| !s.is_callout && !s.items.is_empty()).count();
    let buckets = [
        ProgressNoteTone::Feature,
        ProgressNoteTone::Improvement,
        ProgressNoteTone::Performance,
        ProgressNoteTone::Fix,
        ProgressNoteTone::Docs,
        ProgressNoteTone::Packaging,
        ProgressNoteTone::Removed,
    ];
    let mut bucket_counts = [0usize; 7];
    let mut total_items = 0usize;
    for sec in sections.iter().filter(|s| !s.is_callout) {
        for (tone, _) in &sec.items {
            total_items += 1;
            let idx = buckets.iter().position(|b| b == tone).unwrap_or(1);
            bucket_counts[idx] += 1;
        }
    }
    if total_items > 0 {
        let meta = i18n::format(
            "update-notes-summary",
            &[("topics", regular_sections.to_string()), ("updates", total_items.to_string())],
        );
        let counts = buckets
            .into_iter()
            .zip(bucket_counts)
            .filter(|(_, count)| *count > 0)
            .map(|(tone, count)| (format!("{} {count}", tone_label(tone)), tone))
            .collect();
        notes.push(Note::Summary { meta, counts });
    }

    for line in intro {
        notes.push(Note::Paragraph(plain_line(line)));
    }

    // Surface upgrade/breaking callouts before regular sections so users never miss them.
    for sec in sections.iter().filter(|s| s.is_callout) {
        if sec.items.is_empty() {
            notes.push(Note::Heading(sec.title.clone()));
        } else {
            for (_, text) in &sec.items {
                notes.push(Note::Callout {
                    title: sec.title.clone(),
                    text: text.clone(),
                });
            }
        }
    }

    for sec in sections.iter().filter(|s| !s.is_callout) {
        if sec.items.is_empty() {
            notes.push(Note::Heading(sec.title.clone()));
            continue;
        }
        notes.push(Note::Section {
            title: sec.title.clone(),
            count: sec.items.len(),
        });
        for (tone, text) in &sec.items {
            notes.push(Note::TaggedBullet {
                tag: tone_label(*tone).into(),
                tone: *tone,
                text: text.clone(),
            });
        }
    }

    (!notes.is_empty()).then_some(notes)
}

fn is_html_comment(line: &str) -> bool {
    line.starts_with("<!--") && line.ends_with("-->")
}

fn is_upgrade_heading(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    title.starts_with("升级提示")
        || (title.starts_with('从') && title.contains("升级"))
        || lower.starts_with("upgrade note")
        || lower == "upgrading"
        || lower.starts_with("upgrading ")
        || lower.starts_with("before upgrading")
}

fn classify_item_tone(section: &str, entry: &str) -> ProgressNoteTone {
    // The bilingual changelog's fixed sections override verbs and keywords in the item.
    let lower_sec = section.to_ascii_lowercase();
    match lower_sec.as_str() {
        "新功能" | "new features" => return ProgressNoteTone::Feature,
        "改进" | "improvements" => return ProgressNoteTone::Improvement,
        "性能" | "performance" => return ProgressNoteTone::Performance,
        "修复" | "fixes" => return ProgressNoteTone::Fix,
        _ => {}
    }

    // Older topic-based releases still rely on the item's wording.
    let plain = entry.replace("**", "").replace('`', "");
    let lower = plain.to_ascii_lowercase();
    let verb = lower.split_ascii_whitespace().next().unwrap_or_default();
    if plain.starts_with("移除") || plain.starts_with("删除") || matches!(verb, "remove" | "removed") {
        return ProgressNoteTone::Removed;
    }
    if section == "新增功能" {
        return ProgressNoteTone::Feature;
    }
    if section == "问题修复" {
        return ProgressNoteTone::Fix;
    }
    if section == "性能优化" {
        return ProgressNoteTone::Performance;
    }
    if section == "使用说明" || lower_sec == "documentation" {
        return ProgressNoteTone::Docs;
    }
    if matches!(section, "安装与发布" | "发布流程") || matches!(lower_sec.as_str(), "packaging" | "release process") {
        return ProgressNoteTone::Packaging;
    }
    if plain.starts_with("修复") || plain.starts_with("解决") || matches!(verb, "fix" | "fixed" | "resolve" | "resolved") {
        return ProgressNoteTone::Fix;
    }
    if plain.starts_with("新增") || plain.starts_with("增加") || matches!(verb, "add" | "added" | "introduce" | "introduced") {
        return ProgressNoteTone::Feature;
    }
    if plain.contains("内存占用") || plain.contains("开销") || plain.contains("GPU 加速")
        || lower.contains("memory usage") || lower.contains("overhead") || lower.contains("gpu acceleration")
    {
        return ProgressNoteTone::Performance;
    }
    ProgressNoteTone::Improvement
}

fn tone_label(tone: ProgressNoteTone) -> &'static str {
    i18n::text(match tone {
        ProgressNoteTone::Feature => "update-note-tone-feature",
        ProgressNoteTone::Improvement => "update-note-tone-improvement",
        ProgressNoteTone::Fix => "update-note-tone-fix",
        ProgressNoteTone::Performance => "update-note-tone-performance",
        ProgressNoteTone::Docs => "update-note-tone-docs",
        ProgressNoteTone::Packaging => "update-note-tone-packaging",
        ProgressNoteTone::Removed => "update-note-tone-removed",
        ProgressNoteTone::Warning => "update-note-tone-warning",
        ProgressNoteTone::Neutral => "update-note-tone-neutral",
    })
}

/// Strips Markdown links `[label](url)` while keeping `**bold**` and `` `code` `` for RichEdit styling.
fn rich_inline_line(mut line: &str) -> String {
    let mut text = String::new();
    while let Some((before, link)) = line.split_once('[') {
        let Some((label, destination)) = link.split_once("](") else {
            break;
        };
        let Some((_, after)) = destination.split_once(')') else {
            break;
        };
        text.push_str(before);
        text.push_str(label);
        line = after;
    }
    text.push_str(line);
    text.trim().to_owned()
}

fn plain_line(line: &str) -> String {
    rich_inline_line(line).replace('\u{0060}', "").replace("**", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_notes_contain_only_the_installed_release_in_both_languages() {
        let version = env!("CARGO_PKG_VERSION");
        for (chinese_source, markdown) in [(true, CURRENT_ZH), (false, CURRENT_EN)] {
            crate::i18n::with_locale(0, || {
                let mut headings = markdown.lines().filter_map(|line| line.strip_prefix("## "));
                let heading = headings.next().expect("missing changelog for the installed version");
                assert_eq!(heading.split_whitespace().next(), Some(version));
                assert_eq!(headings.next(), None);
                let (subtitle, notes) = current_notes(chinese_source);
                assert_eq!(subtitle, format!("LucidDesk v{heading}"));
                assert_eq!(notes, release_section(markdown, version).unwrap());
            });
        }
    }

    #[test]
    fn extracts_only_the_target_version_and_strips_links_and_html_comments() {
        let changelog = "# Changelog\n\n## 1.2.30 · Later\n- Future\n## 1.2.3 · Now\n\n### Changes\n<!-- comment -->\n- Add **Open** [the guide](docs/guide.md) with \u{0060}F2\u{0060}.\n\n## 1.1.0 · Earlier\n- Past";
        crate::i18n::with_locale(2, || {
            assert_eq!(
                release_section(changelog, "1.2.3").as_deref(),
                Some([
                    Note::Summary {
                        meta: "Topics: 1 · Updates: 1".into(),
                        counts: vec![("Added 1".into(), ProgressNoteTone::Feature)],
                    },
                    Note::Section { title: "Changes".into(), count: 1 },
                    Note::TaggedBullet {
                        tag: "Added".into(),
                        tone: ProgressNoteTone::Feature,
                        text: "Add **Open** the guide with \u{0060}F2\u{0060}.".into(),
                    },
                ].as_slice())
            );
        });
        assert_eq!(release_section(changelog, "1.2"), None);
    }

    #[test]
    fn fixed_bilingual_sections_control_badges_and_summary_in_changelog_order() {
        use ProgressNoteTone::{Feature, Fix, Improvement, Performance};
        for [upgrade, feature, improvement, performance, fix] in [
            ["升级提示", "新功能", "改进", "性能", "修复"],
            ["Upgrading", "New features", "Improvements", "Performance", "Fixes"],
        ] {
            let markdown = format!(
                "## 1.0.0 · 2027-01-01\n### {upgrade}\n- Added a migration step\n- 升级前请退出\n\
                 ### {feature}\n- Removed an old limit\n### {improvement}\n- 移除旧选项\n- Fixed GPU acceleration\n\
                 ### {performance}\n- 删除多余的分配\n### {fix}\n- Removed duplicate entries\n"
            );
            crate::i18n::with_locale(0, || {
                let notes = release_section(&markdown, "1.0.0").unwrap();
                assert_eq!(notes[0], Note::Summary {
                    meta: "4 个主题 · 5 项更新".into(),
                    counts: vec![
                        ("新增 1".into(), Feature),
                        ("优化 2".into(), Improvement),
                        ("性能 1".into(), Performance),
                        ("修复 1".into(), Fix),
                    ],
                });
                assert!(matches!(&notes[1..3], [Note::Callout { .. }, Note::Callout { .. }]));
                let tones: Vec<_> = notes.iter().filter_map(|note| match note {
                    Note::TaggedBullet { tone, .. } => Some(*tone),
                    _ => None,
                }).collect();
                assert_eq!(tones, [Feature, Improvement, Improvement, Performance, Fix]);
            });
        }
    }

    #[test]
    fn english_release_actions_accept_past_tense_and_preserve_explicit_sections() {
        use ProgressNoteTone::{Docs, Feature, Fix, Improvement, Removed};
        for (entry, expected) in [
            ("**Added** hover expansion", Feature),
            ("Introduced a compact menu", Feature),
            ("Fixed the drop position", Fix),
            ("Resolved a display issue", Fix),
            ("Removed an option", Removed),
            ("Additional settings", Improvement),
        ] {
            assert_eq!(classify_item_tone("Panels", entry), expected, "{entry}");
        }
        assert_eq!(classify_item_tone("Documentation", "Fixed a typo"), Docs);
    }

    #[test]
    fn surfaces_upgrade_callouts_and_categorizes_sections() {
        let changelog = "## 1.0.0 · 2026-12-29\n\n汇总说明。\n\n### 功能与修复\n\n- 新增 **液态玻璃**。\n- 修复启动闪烁。\n- 移除旧选项。\n\n### 升级提示\n\n- 请先退出程序。\n";
        crate::i18n::with_locale(0, || {
            assert_eq!(
                release_section(changelog, "1.0.0").as_deref(),
                Some([
                    Note::Summary {
                        meta: "1 个主题 · 3 项更新".into(),
                        counts: vec![
                            ("新增 1".into(), ProgressNoteTone::Feature),
                            ("修复 1".into(), ProgressNoteTone::Fix),
                            ("移除 1".into(), ProgressNoteTone::Removed),
                        ],
                    },
                    Note::Paragraph("汇总说明。".into()),
                    Note::Callout {
                        title: "升级提示".into(),
                        text: "请先退出程序。".into(),
                    },
                    Note::Section { title: "功能与修复".into(), count: 3 },
                    Note::TaggedBullet {
                        tag: "新增".into(),
                        tone: ProgressNoteTone::Feature,
                        text: "新增 **液态玻璃**。".into(),
                    },
                    Note::TaggedBullet {
                        tag: "修复".into(),
                        tone: ProgressNoteTone::Fix,
                        text: "修复启动闪烁。".into(),
                    },
                    Note::TaggedBullet {
                        tag: "移除".into(),
                        tone: ProgressNoteTone::Removed,
                        text: "移除旧选项。".into(),
                    },
                ].as_slice())
            );
        });
    }

    #[test]
    fn release_note_tags_and_summary_follow_ui_locale_not_body_language() {
        let markdown = "## 1.0.0 · 2026-01-01\n\n### Panels\n\n- Improve layout.\n- Fix crash.\n";
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let notes = release_section(markdown, "1.0.0").unwrap();
                let Note::Summary { meta, .. } = &notes[0] else { panic!("expected summary") };
                let expected_meta = crate::i18n::format(
                    "update-notes-summary",
                    &[("topics", "1".into()), ("updates", "2".into())],
                );
                assert_eq!(meta, &expected_meta, "locale {locale}");
                let tags: Vec<&str> = notes.iter().filter_map(|n| match n {
                    Note::TaggedBullet { tag, .. } => Some(tag.as_str()),
                    _ => None,
                }).collect();
                let improve = crate::i18n::text("update-note-tone-improvement");
                let fix = crate::i18n::text("update-note-tone-fix");
                assert_eq!(tags, vec![improve, fix], "locale {locale}");
                if locale != 2 {
                    assert_ne!(improve, "Improved", "non-English locale {locale} fell back to English badge");
                }
                if locale == 1 {
                    assert_eq!((improve, fix), ("優化", "修復"));
                }
            });
        }
    }
}
