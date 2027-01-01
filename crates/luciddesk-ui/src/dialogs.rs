//! Native dialogs share formatting and suppress only duplicates currently open.
use luciddesk_core::BackdropKind;
use std::{cell::RefCell, collections::HashSet, sync::Arc};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MessageKind {
    Error,
    Warning,
    Information,
}

pub enum ProgressDialogEvent {
    Poll,
    Primary,
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProgressStatusTone {
    #[default]
    Neutral,
    Accent,
    Success,
    Danger,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProgressNoteTone {
    #[default]
    Neutral,
    Feature,
    Improvement,
    Fix,
    Performance,
    Docs,
    Packaging,
    Removed,
    Warning,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProgressDialogNote {
    Paragraph(String),
    Heading(String),
    Bullet(String),
    Summary {
        meta: String,
        counts: Vec<(String, ProgressNoteTone)>,
    },
    Section {
        title: String,
        count: usize,
    },
    TaggedBullet {
        tag: String,
        tone: ProgressNoteTone,
        text: String,
    },
    Callout {
        title: String,
        text: String,
    },
}

#[derive(PartialEq, Eq)]
pub struct ProgressDialogState {
    pub details: Arc<[ProgressDialogNote]>,
    pub status: String,
    pub status_tone: ProgressStatusTone,
    pub download_percent: Option<u8>,
    pub primary: &'static str,
    pub cancel: &'static str,
    pub primary_enabled: bool,
    pub cancel_enabled: bool,
}

/// Show a modal using the shared window, scrollable body and themed buttons.
/// A callback result of `None` dismisses the dialog.
pub fn show_progress_dialog(
    owner: isize,
    title: &str,
    subtitle: &str,
    backdrop: BackdropKind,
    initial: ProgressDialogState,
    mut update: impl FnMut(ProgressDialogEvent) -> Option<ProgressDialogState>,
) -> bool {
    show_notes(owner, title, subtitle, backdrop, initial, Some(&mut update))
}

/// Read-only release notes with a single close button and no polling.
#[must_use]
pub fn show_release_notes(
    owner: isize,
    title: &str,
    subtitle: &str,
    backdrop: BackdropKind,
    details: Arc<[ProgressDialogNote]>,
    close: &'static str,
) -> bool {
    let initial = ProgressDialogState {
        details,
        status: String::new(),
        status_tone: ProgressStatusTone::Neutral,
        download_percent: None,
        primary: close,
        cancel: "",
        primary_enabled: true,
        cancel_enabled: true,
    };
    show_notes(owner, title, subtitle, backdrop, initial, None)
}

type ProgressUpdate<'a> = dyn FnMut(ProgressDialogEvent) -> Option<ProgressDialogState> + 'a;

fn show_notes<'a>(
    owner: isize,
    title: &str,
    subtitle: &str,
    backdrop: BackdropKind,
    initial: ProgressDialogState,
    update: Option<&'a mut ProgressUpdate<'a>>,
) -> bool {
    let owner = valid_owner(owner);
    let title = normalized(title);
    let subtitle = normalized(subtitle);
    let Some(_active) = Active::enter((
        owner,
        title.clone(),
        subtitle.clone(),
        MessageKind::Information,
    )) else {
        return true;
    };
    host::show_progress(owner, &title, &subtitle, backdrop, initial, update)
}

type Key = (isize, String, String, MessageKind);
thread_local! {
    static ACTIVE: RefCell<HashSet<Key>> = RefCell::new(HashSet::new());
}
struct Active(Key);
impl Active {
    fn enter(key: Key) -> Option<Self> {
        ACTIVE
            .with(|active| active.borrow_mut().insert(key.clone()))
            .then(|| Self(key))
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.with(|active| {
            active.borrow_mut().remove(&self.0);
        });
    }
}

fn normalized(text: &str) -> String {
    // An embedded NUL must not hide the remainder of an error or file path.
    text.trim()
        .replace('\0', "␀")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

/// Show immediately. The caller must release application borrows before calling.
/// Invalid/foreign owners are ignored; a valid owner remains disabled until dismissal.
/// Duplicate suppression lasts only while that exact dialog is open, never across retries.
pub fn show_message(owner: isize, title: &str, message: &str, kind: MessageKind) {
    show_notice(owner, title, message, kind, None);
}

/// Display the localized message and copy only the separate diagnostic payload.
pub fn show_message_with_details(
    owner: isize,
    title: &str,
    message: &str,
    kind: MessageKind,
    details: &str,
) {
    show_notice(owner, title, message, kind, Some(details));
}

fn show_notice(owner: isize, title: &str, message: &str, kind: MessageKind, details: Option<&str>) {
    let owner = valid_owner(owner);
    let title = normalized(title);
    let message = normalized(message);
    let Some(_active) = Active::enter((owner, title.clone(), message.clone(), kind)) else {
        return;
    };
    let _ = host::show(
        owner,
        &title,
        &message,
        kind,
        host::Buttons::Dismiss(details),
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfirmDetail<'a> {
    pub label: &'a str,
    pub value: &'a str,
}

/// Confirmation dialogs deliberately focus Cancel; closing never accepts an operation.
pub fn confirm_message(owner: isize, title: &str, message: &str, kind: MessageKind) -> bool {
    confirm(owner, title, message, kind, host::Buttons::Confirm)
}

/// Show a compact confirmation with Cancel and a button named for the action.
pub fn confirm_action(
    owner: isize,
    title: &str,
    message: &str,
    kind: MessageKind,
    action: &str,
) -> bool {
    confirm(owner, title, message, kind, host::Buttons::Action(action))
}

/// Show a confirmation with structured key-value details inside a rounded card.
pub fn confirm_details(
    owner: isize,
    title: &str,
    intro: &str,
    details: &[ConfirmDetail<'_>],
    note: &str,
    kind: MessageKind,
    action: &str,
) -> bool {
    let owner = valid_owner(owner);
    let title = normalized(title);
    let intro = normalized(intro);
    let note = normalized(note);
    let rows: Vec<_> = details
        .iter()
        .map(|detail| (normalized(detail.label), normalized(detail.value)))
        .collect();
    let mut summary = String::new();
    if !intro.is_empty() {
        summary.push_str(&intro);
    }
    for (label, value) in &rows {
        if !summary.is_empty() {
            summary.push_str("\r\n\r\n");
        }
        summary.push_str(label);
        summary.push_str("\r\n");
        summary.push_str(value);
    }
    if !note.is_empty() {
        if !summary.is_empty() {
            summary.push_str("\r\n\r\n");
        }
        summary.push_str(&note);
    }
    let Some(_active) = Active::enter((owner, title.clone(), summary.clone(), kind)) else {
        return false;
    };
    host::show_details(owner, &title, &intro, &rows, &note, &summary, kind, action)
}

fn confirm(
    owner: isize,
    title: &str,
    message: &str,
    kind: MessageKind,
    buttons: host::Buttons<'_>,
) -> bool {
    let owner = valid_owner(owner);
    let title = normalized(title);
    let message = normalized(message);
    let Some(_active) = Active::enter((owner, title.clone(), message.clone(), kind)) else {
        return false;
    };
    host::show(owner, &title, &message, kind, buttons)
}

mod host;
pub use host::{
    message_backdrop, message_is_dark, set_message_backdrop, set_message_font, set_message_labels,
    set_message_theme,
};

fn valid_owner(owner: isize) -> isize {
    let mut process = 0;
    if owner != 0
        && unsafe { GetWindowThreadProcessId(owner as _, &raw mut process) } != 0
        && process == std::process::id()
    {
        owner
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formatting_preserves_details_paths_and_text_after_nul() {
        assert_eq!(normalized("  A\r\nB\nC\rD\0E  "), "A\r\nB\r\nC\r\nD␀E");
        assert_eq!(
            normalized("C:\\work\\a.txt (0x80070005)"),
            "C:\\work\\a.txt (0x80070005)"
        );
    }
    #[test]
    fn identical_nested_dialogs_are_suppressed_but_new_errors_and_retries_are_not() {
        let key = (0, "title".into(), "error".into(), MessageKind::Error);
        let first = Active::enter(key.clone()).unwrap();
        assert!(Active::enter(key.clone()).is_none());
        assert!(
            Active::enter(key.clone()).is_none(),
            "rejecting a duplicate must not release the original dialog's guard"
        );
        assert!(
            Active::enter((0, "title".into(), "different".into(), MessageKind::Error)).is_some()
        );
        drop(first);
        assert!(Active::enter(key).is_some());
        assert_eq!(valid_owner(-1), 0);
    }
}
