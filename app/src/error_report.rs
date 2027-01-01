//! Consistent presentation; operation-specific causes remain intact.
mod english;
pub(crate) use english::{diagnostic, native_reason_match};
use luciddesk_diagnostics::{Level, capture_failure, error_chain};
use luciddesk_ui::dialogs::MessageKind;
use windows_sys::Win32::Foundation::HWND;

#[track_caller]
pub(crate) fn show(owner: isize, component: &str, title: &str, message: &str, kind: MessageKind) {
    let (body, detail) = if kind == MessageKind::Error {
        user_reason_and_detail(message)
    } else {
        (message.to_owned(), message.to_owned())
    };
    let message = nonempty(&body);
    let details = match kind {
        MessageKind::Error => Some(record(component, &detail)),
        MessageKind::Warning => Some(capture_failure(Level::Warn, component, &diagnostic(message)).details()),
        MessageKind::Information => None,
    };
    prepare();
    if let Some(details) = details {
        luciddesk_ui::dialogs::show_message_with_details(owner, title, message, kind, &details);
    } else {
        luciddesk_ui::dialogs::show_message(owner, title, message, kind);
    }
}

fn nonempty(message: &str) -> &str {
    let message = message.trim();
    if message.is_empty() { crate::i18n::text("error-unknown") } else { message }
}

fn prepare() {
    luciddesk_ui::dialogs::set_message_labels(
        crate::i18n::text("dialog-confirm"), crate::i18n::text("dialog-cancel"),
        crate::i18n::text("ui-copy"), crate::i18n::text("copy-retry"),
    );
    crate::pane::with_interface_font(luciddesk_ui::dialogs::set_message_font);
}

pub(crate) fn input_hint(owner: HWND, message: &str) {
    prepare();
    luciddesk_ui::dialogs::show_message(owner as isize, crate::i18n::text("input-check-title"), message, MessageKind::Information);
}

pub(crate) fn open_failed(action: &str) -> String {
    crate::i18n::format("error-open-action", &[("action", action.into())])
}

pub(crate) fn confirm(owner: isize, title: &str, message: &str) -> bool {
    prepare();
    luciddesk_ui::dialogs::confirm_message(owner, title, message, MessageKind::Warning)
}

pub(crate) fn confirm_action(owner: isize, title: &str, message: &str, action: &str) -> bool {
    prepare();
    luciddesk_ui::dialogs::confirm_action(owner, title, message, MessageKind::Warning, action)
}

pub(crate) fn confirm_details(
    owner: isize,
    title: &str,
    intro: &str,
    details: &[luciddesk_ui::dialogs::ConfirmDetail<'_>],
    note: &str,
    kind: MessageKind,
    action: &str,
) -> bool {
    prepare();
    luciddesk_ui::dialogs::confirm_details(owner, title, intro, details, note, kind, action)
}

fn invalid_data_key(data: &str) -> &'static str {
    if data.starts_with("config.toml 已被外部修改") {
        "error-config-modified"
    } else if data.starts_with("数据库版本不兼容（") || data.starts_with("数据库结构不兼容（") {
        "error-db-incompatible"
    } else if data.starts_with("备份数据库缺少工作区表") {
        "error-backup-missing-tables"
    } else {
        "error-store-invalid-data"
    }
}

pub(crate) fn store_error_key(err: &luciddesk_storage::StoreError) -> &'static str {
    use luciddesk_storage::StoreError;
    match err {
        StoreError::Database(_) => "error-store-database",
        StoreError::MissingBackupConfig => "backup-config-missing",
        StoreError::InsufficientBackupSpace { .. } => "backup-insufficient-space",
        StoreError::InvalidData(data) => invalid_data_key(data),
    }
}

fn store_line_reason(line: &str) -> Option<String> {
    let key = if line.starts_with("database error:") {
        "error-store-database"
    } else if line == "backup is missing its embedded config.toml" {
        "backup-config-missing"
    } else if let Some(data) = line.strip_prefix("invalid workspace data: ") {
        invalid_data_key(data)
    } else {
        let space = line.strip_prefix("insufficient disk space for backup or restore (")?
            .strip_suffix(" available)")?;
        let (required, available) = space.split_once(" bytes needed, ")?;
        return Some(crate::i18n::format("backup-insufficient-space", &[
            ("required", required.parse::<u64>().ok()?.to_string()),
            ("available", available.parse::<u64>().ok()?.to_string()),
        ]));
    };
    Some(crate::i18n::text(key).into())
}

fn plugin_protocol_key(message: &str) -> Option<&'static str> {
    if message.starts_with("Plugin ") && message.contains(" is not installed") {
        return Some("plugin-error-not-installed");
    }
    if message == "Plugin configuration directory is not initialized"
        || message == "Missing plugin config directory"
        || message.contains("plugins must be a TOML table")
        || (message.contains("plugins.") && message.contains(" must be "))
    {
        return Some("plugin-error-config");
    }
    if message.starts_with("Plugin ")
        && (message.contains(" settings are unavailable") || message.contains(" is disabled"))
    {
        return Some("plugin-error-unavailable");
    }
    if message.starts_with("Start monitor process:")
        || message.starts_with("Track monitor process:")
        || message == "Monitor launch worker disconnected"
        || (message.starts_with("Start ") && message.contains(" worker:"))
    {
        return Some("plugin-error-monitor-start");
    }
    None
}

fn known_user_reason(message: &str) -> Option<(String, String)> {
    const STATE_CHANGED: &str = "Startup state changed; query and preview again";
    const WORKER_GONE: &str = "Startup worker disconnected; query OS state before retrying";

    // Save failures may wrap a StoreError in a localized, multiline heading.
    let trimmed = message.trim();
    if let Some(reason) = store_line_reason(trimmed).or_else(|| {
        let (_, last) = trimmed.rsplit_once('\n')?;
        store_line_reason(last.trim())
    }) {
        return Some((reason, message.to_owned()));
    }
    if message == STATE_CHANGED {
        return Some((crate::i18n::text("startup-state-changed").into(), message.into()));
    }
    if message == WORKER_GONE {
        return Some((crate::i18n::text("startup-worker-disconnected").into(), message.into()));
    }
    let not_applied = crate::i18n::text("startup-not-applied");
    if let Some(rest) = message.strip_prefix(not_applied) {
        let rest = rest.trim();
        if !rest.is_empty() {
            let reason = format!("{not_applied}\n{rest}");
            let detail = format!(
                "{} {}",
                crate::i18n::english("startup-not-applied", &[]),
                crate::i18n::english_error(rest).unwrap_or_else(|| rest.to_owned()),
            );
            return Some((reason, detail));
        }
    }
    if let Some(key) = plugin_protocol_key(message) {
        return Some((crate::i18n::text(key).into(), message.into()));
    }
    None
}

pub(crate) fn user_reason_and_detail(message: &str) -> (String, String) {
    known_user_reason(message).unwrap_or_else(|| (message.to_owned(), message.to_owned()))
}

#[track_caller]
pub(crate) fn reason_in(owner: isize, component: &str, reason: &str, detail: &str) {
    with_detail(owner, component, crate::i18n::text("error-operation-title"), reason, detail);
}

#[track_caller]
pub(crate) fn error_in(owner: isize, component: &str, message: &str) {
    let (reason, detail) = user_reason_and_detail(message);
    let details = record(component, &detail);
    show_recorded(owner, crate::i18n::text("error-operation-title"), &reason, &details);
}

#[track_caller]
pub(crate) fn startup_error_in(owner: isize, component: &str, message: &str) {
    let (reason, detail) = startup_reason_and_detail(message);
    reason_in(owner, component, &reason, &detail);
}

fn startup_reason_and_detail(message: &str) -> (String, String) {
    if let Some(known) = known_user_reason(message) {
        return known;
    }
    let lines_localized = message.lines().all(|line| {
        let line = line.trim();
        line.is_empty() || crate::i18n::english_error(line).is_some()
    });
    if lines_localized {
        return (message.to_owned(), message.to_owned());
    }
    (crate::i18n::text("startup-os-failed").into(), message.to_owned())
}

#[track_caller]
pub(crate) fn plugin_error_in(owner: isize, component: &str, message: &str) {
    if let Some((reason, detail)) = known_user_reason(message) {
        return reason_in(owner, component, &reason, &detail);
    }
    let lower = message.to_ascii_lowercase();
    let key = if lower.rsplit_once(".toml").is_some_and(|(_, rest)| {
        rest.is_empty() || rest.starts_with(": ") || rest.starts_with('"')
    }) {
        "plugin-error-config"
    } else {
        "plugin-error-action-failed"
    };
    reason_in(owner, component, crate::i18n::text(key), message);
}

#[track_caller]
pub(crate) fn with_cause(owner: isize, component: &str, title: &str, message: &str, cause: &(dyn std::error::Error + 'static)) {
    with_detail(owner, component, title, message, &error_chain(cause));
}

#[track_caller]
pub(crate) fn with_detail(owner: isize, component: &str, title: &str, message: &str, detail: &str) {
    let details = record(component, detail);
    show_recorded(owner, title, message, &details);
}

#[track_caller]
pub(crate) fn record(component: &str, message: &str) -> String {
    capture_failure(Level::Error, component, &diagnostic(message)).details()
}

#[track_caller]
pub(crate) fn log(component: &str, message: &str) {
    luciddesk_diagnostics::log(Level::Error, component, &diagnostic(message));
}

pub(crate) fn show_recorded(owner: isize, title: &str, message: &str, details: &str) {
    show_details(owner, title, message, MessageKind::Error, details);
}

pub(crate) fn show_details(owner: isize, title: &str, message: &str, kind: MessageKind, details: &str) {
    prepare();
    luciddesk_ui::dialogs::show_message_with_details(owner, title, nonempty(message), kind, details);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::{Cell, RefCell}, rc::Rc};

    #[test]
    fn startup_errors_preserve_specific_reasons_in_every_language() {
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let message = crate::i18n::text("startup-transfer-changed");
                let (reason, detail) = startup_reason_and_detail(message);
                assert_eq!(reason, message, "locale {locale}");
                assert_eq!(diagnostic(&detail), crate::i18n::english("startup-transfer-changed", &[]));

                let raw = "OS error 5";
                let (reason, detail) = startup_reason_and_detail(raw);
                assert_eq!(reason, crate::i18n::text("startup-os-failed"));
                assert_eq!(detail, raw);
            });
        }
    }

    #[test]
    fn wrapped_backup_errors_preserve_byte_counts_and_raw_details() {
        let error = luciddesk_storage::StoreError::InsufficientBackupSpace {
            required: 1234, available: 0,
        }.to_string();
        let message = crate::i18n::format("ui-could-not-save-group", &[("error", error)]);
        let (reason, detail) = user_reason_and_detail(&message);
        assert_eq!(reason, crate::i18n::format("backup-insufficient-space", &[
            ("required", "1234".into()), ("available", "0".into()),
        ]));
        assert_eq!(detail, message);
    }

    #[test]
    fn known_raw_causes_become_localized_reasons_with_original_details() {
        let store = "invalid workspace data: config.toml 已被外部修改，请先重新加载配置后再保存。";
        let (reason, detail) = user_reason_and_detail(store);
        assert_eq!(reason, crate::i18n::text("error-config-modified"));
        assert_eq!(detail, store);

        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let (reason, detail) = user_reason_and_detail("Startup state changed; query and preview again");
                assert_eq!(reason, crate::i18n::text("startup-state-changed"));
                assert!(detail.is_ascii() && detail.contains("Startup state changed"));

                let (reason, detail) = user_reason_and_detail("Plugin demo is not installed");
                assert_eq!(reason, crate::i18n::text("plugin-error-not-installed"));
                assert_eq!(detail, "Plugin demo is not installed");
            });
        }
        crate::i18n::with_locale(0, || {
            let not_applied = format!("{} {}", crate::i18n::text("startup-not-applied"), crate::i18n::text("startup-windows-disabled"));
            let (reason, detail) = user_reason_and_detail(&not_applied);
            assert!(reason.contains('\n') && reason.contains(crate::i18n::text("startup-windows-disabled")));
            assert!(!detail.contains("登录启动") && detail.to_lowercase().contains("startup"), "{detail}");
        });
        let localized = crate::i18n::with_locale(0, || crate::i18n::text("error-save-setting"));
        assert_eq!(user_reason_and_detail(localized), (localized.to_owned(), localized.to_owned()));
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

    struct Probe {
        owner: HWND,
        disabled: Cell<bool>,
        duplicate_returned: Cell<bool>,
        observed: Cell<bool>,
    }
    thread_local! { static PROBE: RefCell<Option<Rc<Probe>>> = const { RefCell::new(None) }; }

    unsafe extern "system" fn inspect(_: HWND, _: u32, timer: usize, _: u32) {
        let Some(probe) = PROBE.with(|slot| slot.borrow().clone()) else { return; };
        let dialog = unsafe { GetLastActivePopup(probe.owner) };
        let mut class = [0u16; 32];
        let length = unsafe { GetClassNameW(dialog, class.as_mut_ptr(), class.len() as i32) };
        if String::from_utf16_lossy(&class[..length as usize]) != "#32770" { return; }
        unsafe { KillTimer(std::ptr::null_mut(), timer); }
        probe.disabled.set(unsafe { IsWindowEnabled(probe.owner) } == 0);
        // A real nested Windows timer callback attempts to show the same error.
        // A second modal dialog would hang here instead of returning.
        for _ in 0..3 {
            error_in(probe.owner as isize, "test.duplicate", "Native error regression (0x80070005)");
        }
        probe.duplicate_returned.set(true);
        probe.observed.set(true);
        unsafe { PostMessageW(dialog, WM_CLOSE, 0, 0); }
    }

    #[test]
    #[ignore = "Requires interactive native dialogs; run alone"]
    fn native_owned_errors_suppress_nested_duplicates_and_allow_later_retry() {
        let owner = windows_window::Window::new("LucidDesk error test")
            .size(320, 160).on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create().unwrap();
        for _ in 0..2 {
            let probe = Rc::new(Probe { owner: owner.hwnd().cast(), disabled: Cell::new(false), duplicate_returned: Cell::new(false), observed: Cell::new(false) });
            PROBE.with(|slot| *slot.borrow_mut() = Some(probe.clone()));
            assert_ne!(unsafe { SetTimer(std::ptr::null_mut(), 0, 100, Some(inspect)) }, 0);
            error_in(owner.hwnd() as isize, "test.duplicate", "Native error regression (0x80070005)");
            assert!(probe.observed.get());
            assert!(probe.disabled.get(), "the initiating window must be disabled while its dialog is open");
            assert!(probe.duplicate_returned.get());
            assert_ne!(unsafe { IsWindowEnabled(owner.hwnd().cast()) }, 0);
            PROBE.with(|slot| slot.borrow_mut().take());
        }
    }
}
