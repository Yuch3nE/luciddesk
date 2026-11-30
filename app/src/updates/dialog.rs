use super::{Controller, PAGE, http};
use crate::i18n;
use luciddesk_window::{
    ProgressDialogEvent as Event, ProgressDialogNote as Note, ProgressDialogState, ProgressStatusTone, show_progress_dialog,
};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Clone, Copy)]
enum Action {
    Download,
    Install,
    OpenRelease,
}

/// Returns whether the user chose to open the external release page.
pub(crate) fn show(
    owner: isize,
    controller: &RefCell<Controller>,
    backdrop: luciddesk_core::BackdropKind,
) -> Result<bool, String> {
    let (version, installable) = {
        let updates = controller.borrow();
        (
            updates.available_version().map(str::to_owned),
            updates.can_install(),
        )
    };
    let Some(version) = version else {
        return Ok(false);
    };
    let title = i18n::format("update-available", &[("version", format!("v{version}"))]);
    #[cfg(test)]
    let preview = controller.borrow().preview;
    #[cfg(test)]
    let title = if preview {
        format!("测试预览 · {title}")
    } else {
        title
    };
    let mut subtitle = i18n::format(
        "update-dialog-version",
        &[("version", format!("v{}", env!("CARGO_PKG_VERSION")))],
    );
    if installable {
        subtitle.push(' ');
        subtitle.push_str(i18n::text("update-dialog-restart"));
    }
    #[cfg(test)]
    let mut notes = if preview {
        Notes::preview()
    } else {
        Notes::start(&version, i18n::language().starts_with("zh-"))
    };
    #[cfg(not(test))]
    let mut notes = Notes::start(&version, i18n::language().starts_with("zh-"));
    let mut open_download = false;
    let mut action_failed = false;
    #[cfg(test)]
    let mut preview_applying = false;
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
    crate::pane::with_interface_font(luciddesk_window::set_message_font);
    let (initial, mut action) = view(&controller.borrow(), &notes.text, false);
    let shown = show_progress_dialog(owner, &title, &subtitle, backdrop, initial, |event| {
        notes.poll();
        let mut updates = controller.borrow_mut();
        updates.poll();
        #[cfg(test)]
        if preview_applying && !updates.busy() {
            return None;
        }
        match event {
            Event::Poll => {}
            Event::Primary => {
                #[cfg(test)]
                let preview_approval =
                    preview && matches!(action, Action::Install) && updates.ready_to_install();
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
                #[cfg(test)]
                if preview_approval && result.is_ok() {
                    preview_applying = true;
                }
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
        controller.borrow_mut().cancel_install()?;
    }
    if shown {
        Ok(open_download)
    } else {
        Err(i18n::text("error-operation-title").into())
    }
}

pub(crate) fn open_release_page(owner: isize) -> Result<(), String> {
    luciddesk_shell::open_shell_identity(
        owner,
        &luciddesk_core::ShellIdentity::Namespace {
            parsing_name: PAGE.into(),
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
    #[cfg(test)]
    fn preview() -> Self {
        let mut notes = release_section(
            include_str!("../../../CHANGELOG.md"),
            env!("CARGO_PKG_VERSION"),
        )
        .unwrap_or_default();
        notes.insert(0, Note::Paragraph("这是本地测试环境。下载、校验和重启均为模拟。".into()));
        Self {
            text: notes.into(),
            result: None,
            cancel: Arc::default(),
        }
    }

    fn start(version: &str, chinese: bool) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let canceled = Arc::clone(&cancel);
        let version = version.to_owned();
        let (send, receive) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("release-notes".into())
            .spawn(move || {
                let _ = send.send(fetch_notes(&version, chinese, || {
                    canceled.load(Ordering::Relaxed)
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

fn fetch_notes(version: &str, chinese: bool, canceled: impl Fn() -> bool) -> Option<Vec<Note>> {
    let files: &[_] = if chinese {
        &["CHANGELOG.md", "CHANGELOG.en.md"]
    } else {
        &["CHANGELOG.en.md"]
    };
    for tag in [format!("v{version}"), version.to_owned()] {
        for file in files {
            if canceled() {
                return None;
            }
            let path = format!("/Yuch3nE/luciddesk/refs/tags/{tag}/{file}");
            let bytes = match http::get("raw.githubusercontent.com", &path, &canceled) {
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
    let section = markdown
        .lines()
        .skip_while(|line| {
            line.strip_prefix("## ")
                .and_then(|heading| heading.split_whitespace().next())
                != Some(version)
        })
        .skip(1)
        .take_while(|line| !line.starts_with("## "));
    let mut notes = Vec::new();
    let mut remaining = 16_000usize;
    for line in section.map(str::trim).filter(|line| !line.is_empty()) {
        let (kind, text): (fn(String) -> Note, _) = if let Some(item) = line.strip_prefix("- ") {
            (Note::Bullet, item)
        } else if line.starts_with('#') {
            (Note::Heading, line.trim_start_matches('#').trim_start())
        } else {
            (Note::Paragraph, line)
        };
        let text: String = plain_line(text).chars().take(remaining).collect();
        if !text.is_empty() {
            remaining = remaining.saturating_sub(text.chars().count() + 1);
            notes.push(kind(text));
        }
        if remaining == 0 {
            break;
        }
    }
    (!notes.is_empty()).then_some(notes)
}

fn plain_line(mut line: &str) -> String {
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
    text.replace('\u{0060}', "").replace("**", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_the_target_version_and_flattens_its_markdown() {
        let changelog = "# Changelog\n\n## 1.2.30 · Later\n- Future\n## 1.2.3 · Now\n\n### Changes\n- **Open** [the guide](docs/guide.md) with \u{0060}F2\u{0060}.\n\n## 1.1.0 · Earlier\n- Past";
        assert_eq!(
            release_section(changelog, "1.2.3").as_deref(),
            Some([Note::Heading("Changes".into()), Note::Bullet("Open the guide with F2.".into())].as_slice())
        );
        assert_eq!(release_section(changelog, "1.2"), None);
    }

    #[test]
    fn attaches_subheadings_to_their_items_while_separating_sections() {
        let changelog = "## 1.0.0\n\nIntro summary.\n\n### First\n\n- Alpha\n- Beta\n\n### Second\n\n- Gamma\n";
        assert_eq!(
            release_section(changelog, "1.0.0").as_deref(),
            Some([
                Note::Paragraph("Intro summary.".into()),
                Note::Heading("First".into()),
                Note::Bullet("Alpha".into()),
                Note::Bullet("Beta".into()),
                Note::Heading("Second".into()),
                Note::Bullet("Gamma".into()),
            ].as_slice())
        );
    }
}
