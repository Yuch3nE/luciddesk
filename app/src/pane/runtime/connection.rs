//! Link a desktop outage, its warning and the copied diagnostic.
use super::{PaneApp, State, desktop_ready::ConnectError, diagnostics, maintain, window};
use luciddesk_diagnostics::{FailureReport, Level};
use std::{cell::{Cell, RefCell}, fmt::Write, rc::Rc, time::{Duration, Instant}};

const GRACE: Duration = Duration::from_secs(30);

const LOCALIZED_CONNECT_KEYS: &[&str] = &[
    "ui-desktop-read-failed",
    "ui-desktop-is-changing-group-refresh-deferred",
    "ui-explorer-disconnected-waiting-to-reconnect",
    "ui-explorer-view-filter-disconnected",
];

fn localized_connect_cause(message: &str) -> &'static str {
    let head = message.split_once("; object_count=").map_or(message, |(reason, _)| reason);
    if let Some(key) = native_connect_key(head) {
        return crate::i18n::text(key);
    }
    // A pending incident can outlive a change of the interface language.
    if let Some(english) = crate::i18n::english_error(head) {
        for key in LOCALIZED_CONNECT_KEYS {
            if english == crate::i18n::english(key, &[]) {
                return crate::i18n::text(key);
            }
        }
    }
    crate::i18n::text("desktop-connect-cause-generic")
}

fn native_connect_key(message: &str) -> Option<&'static str> {
    match message {
        "Desktop window is no longer available" => return Some("ui-desktop-read-failed"),
        "Desktop changed during readiness detection; retrying" => {
            return Some("ui-desktop-is-changing-group-refresh-deferred");
        }
        "Desktop readiness worker disconnected" => {
            return Some("ui-explorer-disconnected-waiting-to-reconnect");
        }
        _ => {}
    }
    let (english_reason, suffix) = crate::error_report::native_reason_match(message)?;
    if let Some(inner) = suffix.strip_prefix(": ")
        && let Some(inner_key) = native_connect_key(inner)
    {
        return Some(inner_key);
    }
    let key = match english_reason {
        "Desktop component cache mismatch" => "desktop-connect-cache-mismatch",
        "Desktop component deployment is in progress or the lock is unavailable" => "desktop-connect-component-busy",
        "Could not verify that Explorer released the desktop component"
        | "Explorer has not released the previous LucidDesk desktop component" => "desktop-connect-old-component",
        "Explorer did not acknowledge the desktop filter connection within 3 seconds"
        | "Desktop filter connection timed out, waiting to reconnect"
        | "Desktop group synchronization acknowledgement timed out"
        | "Desktop item update response timed out"
        | "Desktop filter response timed out" => "desktop-connect-timeout",
        "Desktop filter connection failed" => "desktop-connect-handshake-failed",
        "Desktop group synchronization is pending"
        | "Desktop group synchronization is pending, retry later" => "desktop-connect-sync-busy",
        "Identity update already active"
        | "Desktop filter request in progress, reentrant submission rejected"
        | "Shutdown interrupted the desktop handshake"
        | "Shutdown interrupted the desktop item update" => "desktop-connect-request-busy",
        "Desktop filter request incomplete"
        | "Failed to send the desktop filter request, outcome unknown"
        | "Desktop visibility request failed"
        | "Desktop item update failed"
        | "Desktop filter failed, requested native item restoration" => "desktop-connect-request-failed",
        "Explorer rejected the desktop filter request" => "desktop-connect-rejected",
        "Invalid desktop filter request"
        | "Invalid desktop item position"
        | "Invalid desktop item identity"
        | "Desktop item identity is too long"
        | "Desktop filter request is too large" => "desktop-connect-invalid",
        "Could not locate the application directory"
        | "Could not read the MSIX marker"
        | "MSIX marker must be a regular file"
        | "Could not read the packaged desktop component"
        | "Could not query the MSIX package identity"
        | "Could not locate MSIX LocalState"
        | "Desktop component is too large"
        | "Desktop component SHA256 calculation failed"
        | "Invalid desktop component cache path or reparse point"
        | "Failed to deploy the MSIX desktop component"
        | "Failed to resolve the desktop component path"
        | "Could not identify the Explorer process"
        | "Failed to prepare the desktop connection (Component)" => "desktop-connect-component-failed",
        "The desktop window is no longer valid" | "Invalid desktop or controller window" => "ui-desktop-read-failed",
        "Persistent desktop item count mismatch"
        | "Desktop filter inventory changed while being read, write deferred"
        | "Desktop or controller window lost during handshake"
        | "Desktop view replaced during handshake"
        | "Desktop window changed, retrying" => "ui-desktop-is-changing-group-refresh-deferred",
        "Desktop filter disconnected" | "Desktop filter disconnected while waiting for acknowledgement" => {
            "ui-explorer-disconnected-waiting-to-reconnect"
        }
        _ => return None,
    };
    Some(key)
}

impl ConnectError {
    fn message(&self) -> &'static str {
        match self {
            Self::Sync(_) => crate::i18n::text("desktop-sync-failed"),
            Self::Occupied(_) => crate::i18n::text("desktop-owner-busy"),
            Self::Stale(message) | Self::Attach(_, message) => localized_connect_cause(message),
        }
    }

    fn record(&self, manager: Option<&str>) -> FailureReport {
        let (component, cause) = match self {
            Self::Occupied(details) => (diagnostics::Operation::Conflict.id(),
                format!("category=compatibility reason=desktop_owned_or_restoring {details}")),
            Self::Sync(details) => ("desktop.sync", crate::error_report::diagnostic(details)),
            Self::Stale(message) => ("desktop.readiness", crate::error_report::diagnostic(message)),
            Self::Attach(operation, message) => (operation.id(), crate::error_report::diagnostic(message)),
        };
        let message = match manager {
            Some(name) => format!("{cause} observed_extension={name:?} attribution=unknown"),
            None => cause,
        };
        luciddesk_diagnostics::capture_failure(Level::Error, component, &message)
    }
}

fn manager_guidance(manager: &str) -> String {
    crate::i18n::format("desktop-manager-guidance", &[("manager", manager.into())])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alert {
    Silent,
    Pending,
    Showing,
    Shown,
}

struct Incident {
    cause: ConnectError,
    report: FailureReport,
    manager: Option<&'static str>,
    started: Instant,
    last_record: Instant,
    attempts: u64,
    alert: Rc<Cell<Alert>>,
}

impl Incident {
    fn needs_warning(&self, manual: bool, elapsed: Duration) -> bool {
        match self.alert.get() {
            Alert::Pending | Alert::Showing => false,
            Alert::Shown => manual,
            Alert::Silent => manual || !matches!(self.cause, ConnectError::Stale(_)) || elapsed >= GRACE,
        }
    }

    fn summary(&self) -> String {
        format!("id={} attempts={} elapsed_ms={} notice={:?}",
            self.report.id(), self.attempts, self.started.elapsed().as_millis(), self.alert.get())
    }

    fn warning(&self) -> String {
        let mut text = self.cause.message().to_owned();
        if let Some(manager) = self.manager {
            text.push_str("\n\n");
            text.push_str(&manager_guidance(manager));
        }
        let mut log = crate::i18n::format("desktop-diagnostic-id", &[("id", self.report.id())]);
        if let Some(error) = self.report.write_error() {
            log.push('\n');
            log.push_str(&crate::i18n::format("ui-desktop-log-failed", &[("error", error.into())]));
        }
        crate::i18n::format("ui-desktop-connection-warning", &[("error", text), ("log", log)])
    }

    fn schedule(&self) -> bool {
        if matches!(self.alert.get(), Alert::Pending | Alert::Showing) { return true; }
        let previous = self.alert.replace(Alert::Pending);
        // Only this incident owns the strong reference. Recovery, a changed
        // cause or shutdown cancels the queued dialog without borrowing PaneApp.
        let alert = Rc::downgrade(&self.alert);
        let message = self.warning();
        let details = self.report.details();
        let owner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() } as isize;
        let queued = window::try_defer_action(move || {
            let Some(alert) = alert.upgrade() else { return; };
            // A modal dialog pumps reconnect callbacks while it is visible.
            alert.set(Alert::Showing);
            crate::error_report::show_details(owner, crate::i18n::text("error-connection-title"),
                &message, luciddesk_ui::dialogs::MessageKind::Warning, &details);
            alert.set(Alert::Shown);
        });
        if let Err(error) = queued {
            self.alert.set(previous);
            crate::error_report::log("desktop.notice.schedule", &format!("id={} error={error}", self.report.id()));
            return false;
        }
        true
    }
}

#[derive(Default)]
pub(super) struct ConnectionNotice {
    active: Option<Incident>,
    manual: bool,
    last_recovery: Option<String>,
}

impl ConnectionNotice {
    pub(super) fn active(&self) -> bool {
        self.active.is_some()
    }

    fn needs_record(&self, cause: &ConnectError) -> bool {
        self.active.as_ref().is_none_or(|old| old.cause != *cause ||
            (old.report.write_error().is_some() && old.last_record.elapsed() >= Duration::from_secs(5)))
    }

    fn failed(
        &mut self, cause: ConnectError, report: Option<FailureReport>, manager: Option<&'static str>,
    ) -> Option<&Incident> {
        if let Some(old) = &mut self.active && old.cause == cause {
            old.attempts = old.attempts.saturating_add(1);
            if let Some(report) = report {
                old.report = report;
                old.manager = manager;
                old.last_record = Instant::now();
            }
        } else {
            let old = self.active.as_ref();
            let shown = old.is_some_and(|old| matches!(old.alert.get(), Alert::Showing | Alert::Shown));
            let now = Instant::now();
            self.active = Some(Incident {
                cause, report: report?, manager,
                started: old.map_or(now, |old| old.started),
                last_record: now,
                attempts: old.map_or(1, |old| old.attempts.saturating_add(1)),
                alert: Rc::new(Cell::new(if shown { Alert::Shown } else { Alert::Silent })),
            });
        }
        self.active.as_ref()
    }
}

impl State {
    pub(in crate::pane) fn connecting(&self) -> bool {
        self.reconnecting || self.readiness.is_some()
    }

    // Properties from a previous owner can describe an old detach. Make
    // it explicit when this process has not acquired the view.
    pub(in crate::pane) fn blocked_filter(&self) -> Option<String> {
        let issue = self.notice.active.as_ref()?;
        match &issue.cause {
            ConnectError::Occupied(details) => Some(format!("Desktop already owned or restoring: id={} {details}", issue.report.id())),
            ConnectError::Sync(_) => Some(format!("Desktop synchronization failed: id={} {}", issue.report.id(), issue.report.message())),
            _ => None,
        }
    }

    pub(in crate::pane) fn desktop_error(&self) -> Option<&'static str> {
        self.notice.active.as_ref().map(|issue| issue.cause.message())
    }

    pub(in crate::pane) fn desktop_diagnostic(&self) -> Option<&str> {
        self.notice.active.as_ref().map(|issue| issue.report.message())
    }

    pub(in crate::pane) fn connection_report(&self) -> String {
        let mut text = format!("Manual reconnect pending: {}\n", self.notice.manual);
        if let Some(issue) = &self.notice.active {
            writeln!(text, "Active desktop failure: {}", issue.summary()).unwrap();
            if let Some(manager) = issue.manager {
                writeln!(text, "Detected extension (cause unconfirmed): {manager}").unwrap();
            }
        }
        if let Some(last) = &self.notice.last_recovery {
            writeln!(text, "Last desktop recovery: {last}").unwrap();
        }
        text
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::pane) enum DesktopStatus {
    Connected,
    Reconnecting,
    Failure { occupied: bool, manager: Option<&'static str> },
    Unavailable,
}

impl DesktopStatus {
    pub(in crate::pane) fn guidance(self) -> Option<String> {
        match self {
            Self::Failure { manager: Some(name), .. } => Some(manager_guidance(name)),
            Self::Failure { occupied: true, .. } => Some(crate::i18n::text("desktop-owner-busy").into()),
            _ => None,
        }
    }
}

pub(in crate::pane) fn desktop_status(app: &PaneApp) -> DesktopStatus {
    if app.session.is_some() {
        return if app.runtime.as_ref().is_some_and(|runtime| runtime.notice.active()) {
            DesktopStatus::Reconnecting
        } else { DesktopStatus::Connected };
    }
    if let Some(runtime) = &app.runtime {
        if runtime.notice.manual { return DesktopStatus::Reconnecting; }
        if let Some(issue) = &runtime.notice.active {
            return DesktopStatus::Failure {
                occupied: matches!(issue.cause, ConnectError::Occupied(_)),
                manager: issue.manager,
            };
        }
    }
    DesktopStatus::Unavailable
}

fn unavailable(error: &str) -> String {
    let header = crate::i18n::text("desktop-groups-unavailable");
    let error = error.trim_end();
    if error.is_empty() { header.into() } else { format!("{header}\n{error}") }
}

pub(in crate::pane) fn status(s: &PaneApp) -> String {
    match desktop_status(s) {
        DesktopStatus::Connected => return crate::i18n::text("ui-desktop-groups-connected").into(),
        DesktopStatus::Reconnecting => return crate::i18n::text("desktop-status-reconnecting").into(),
        _ => {}
    }
    unavailable(s.runtime.as_ref().and_then(State::desktop_error).unwrap_or_default())
}

pub(in crate::pane) fn explain_unavailable(s: &PaneApp) -> bool {
    s.runtime.as_ref().and_then(|r| r.notice.active.as_ref()).is_some_and(Incident::schedule)
}

pub(in crate::pane) fn retry_desktop(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    {
        let mut app = state.borrow_mut();
        if app.session.is_some() { return Ok(()); }
        let Some(runtime) = &mut app.runtime else { return Err(status(&app)); };
        // The inventory probe returns asynchronously. Show the new outcome,
        // never the stale error that happens to be on screen when clicked.
        runtime.notice.manual = true;
        super::invalidate_connection(&app);
    }
    maintain(state, true).inspect_err(|_| {
        if let Some(r) = &mut state.borrow_mut().runtime { r.notice.manual = false; }
    })
}

pub(super) fn notify_connection(state: &Rc<RefCell<PaneApp>>, cause: Option<ConnectError>) {
    let path = {
        let app = state.borrow();
        super::invalidate_connection(&app);
        let Some(r) = &app.runtime else { return; };
        cause.as_ref().filter(|c| r.notice.needs_record(c)).map(|_| r.path.clone())
    };
    // Initializing the log may call back into the host. Release the app borrow first.
    // Product names are diagnostic context only, never a prerequisite for
    // connecting. Skip discovery entirely on success and repeated retries.
    let mut manager = None;
    let report = path.zip(cause.as_ref()).map(|(path, cause)| {
        crate::init_logging(&path);
        if !matches!(cause, ConnectError::Stale(_)) {
            manager = luciddesk_explorer::desktop_manager_hint();
        }
        cause.record(manager)
    });
    let mut app = state.borrow_mut();
    let Some(r) = &mut app.runtime else { return; };
    let manual = std::mem::take(&mut r.notice.manual);
    if let Some(cause) = cause {
        if let Some(issue) = r.notice.failed(cause, report, manager)
            && issue.needs_warning(manual, r.readiness_since.elapsed())
        {
            issue.schedule();
        }
    } else if let Some(issue) = r.notice.active.take() {
        r.reconnect_failures = 0;
        let summary = format!("{} {}", luciddesk_diagnostics::local_timestamp(), issue.summary());
        r.notice.last_recovery = Some(summary.clone());
        drop(app);
        luciddesk_diagnostics::log(Level::Info, "desktop.connection.recovered", &summary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{desktop_ready, reconnect};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn state(dir: &tempfile::TempDir) -> Rc<RefCell<PaneApp>> {
        let mut app = crate::pane::tests::test_state();
        app.runtime = Some(State::new(dir.path().join("workspace.db")));
        Rc::new(RefCell::new(app))
    }

    fn fail(notice: &mut ConnectionNotice, cause: ConnectError) -> &Incident {
        let report = notice.needs_record(&cause).then(|| cause.record(None));
        notice.failed(cause, report, None).unwrap()
    }

    #[test]
    fn localized_desktop_status_and_english_diagnostic_share_the_same_incident() {
        let dir = tempfile::tempdir().unwrap();
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let state = state(&dir);
                let header = crate::i18n::english("desktop-groups-unavailable", &[]);
                assert_eq!(crate::error_report::diagnostic(&status(&state.borrow())), header);
                let key = "ui-desktop-read-failed";
                let display = crate::i18n::text(key);
                let english = crate::i18n::english(key, &[]);
                notify_connection(&state, Some(ConnectError::Stale(display.into())));
                let app = state.borrow();
                let runtime = app.runtime.as_ref().unwrap();
                let issue = runtime.notice.active.as_ref().unwrap();
                let warning = issue.warning();
                assert!(warning.contains(display));
                assert!(warning.contains(&issue.report.id()));
                assert_eq!(status(&app), unavailable(display));
                assert_eq!(crate::error_report::diagnostic(&status(&app)), format!("{header}\n{english}"));
                assert_eq!(runtime.desktop_diagnostic(), Some(english.as_str()));
                let snapshot = diagnostics::Snapshot::capture(&app);
                let id = issue.report.id();
                drop(app);
                let report = snapshot.report().replace("\r\n", "\n");
                assert!(report.contains(&format!("Current desktop connection error:\n{english}")));
                assert!(report.contains(&format!("Active desktop failure: id={id}")));
            });
        }
    }

    #[test]
    fn transient_failures_share_grace_and_changed_causes_do_not_repeat_a_shown_warning() {
        let mut notice = ConnectionNotice::default();
        for error in [ConnectError::Stale("Shell not ready".into()), ConnectError::Stale("Hook not ready".into())] {
            let issue = fail(&mut notice, error);
            assert!(!issue.needs_warning(false, GRACE.saturating_sub(Duration::from_millis(1))));
            assert!(issue.needs_warning(false, GRACE));
            assert!(issue.needs_warning(true, Duration::ZERO));
        }
        let first = notice.active.as_ref().unwrap();
        let id = first.report.id();
        first.alert.set(Alert::Shown);
        let changed = fail(&mut notice, ConnectError::Attach(diagnostics::Operation::PublishMembership, "Synchronization timeout".into()));
        assert_ne!(changed.report.id(), id);
        assert!(!changed.needs_warning(false, GRACE));
        assert!(changed.needs_warning(true, Duration::ZERO));
        notice.active.take();
        let next = fail(&mut notice, ConnectError::Stale("Inventory changed".into()));
        assert!(!next.needs_warning(false, Duration::ZERO));
        assert!(next.needs_warning(false, GRACE));
    }

    #[test]
    fn controller_and_sync_failures_do_not_wait_for_the_readiness_grace_period() {
        let dir = tempfile::tempdir().unwrap();
        let state = state(&dir);
        super::super::reconnect_with(&state, |_, _| {
            Err(ConnectError::Attach(diagnostics::Operation::Controller, "CreateWindowExW (0x80070005)".into()))
        });
        let first = {
            let app = state.borrow();
            let runtime = app.runtime.as_ref().unwrap();
            assert!(!runtime.waiting_for_desktop);
            let issue = runtime.notice.active.as_ref().unwrap();
            assert!(issue.report.details().contains("desktop.controller.create"));
            assert_eq!(issue.alert.get(), Alert::Pending);
            Rc::downgrade(&issue.alert)
        };
        notify_connection(&state, Some(ConnectError::Sync("membership_ack_timeout sequence=8".into())));
        assert!(first.upgrade().is_none(), "superseded warning must not appear");
        {
            let app = state.borrow();
            let runtime = app.runtime.as_ref().unwrap();
            let issue = runtime.notice.active.as_ref().unwrap();
            assert_eq!(issue.alert.get(), Alert::Pending);
            assert!(runtime.blocked_filter().unwrap().contains("membership_ack_timeout sequence=8"));
            assert!(!issue.warning().contains("membership_ack_timeout"));
        }
        notify_connection(&state, None);
    }

    #[test]
    fn ownership_failure_warns_immediately_and_keeps_one_report_until_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let state = state(&dir);
        notify_connection(&state, Some(ConnectError::Occupied("view=123".into())));
        let (id, queued) = {
            let app = state.borrow();
            assert!(matches!(desktop_status(&app), DesktopStatus::Failure { occupied: true, .. }));
            let issue = app.runtime.as_ref().unwrap().notice.active.as_ref().unwrap();
            assert_eq!(issue.alert.get(), Alert::Pending);
            assert!(!issue.needs_warning(true, GRACE));
            let warning = issue.warning();
            assert!(warning.contains(crate::i18n::text("desktop-owner-busy")));
            let details = issue.report.details();
            assert!(details.contains("reason=desktop_owned_or_restoring"));
            assert!(details.contains(&issue.report.id()));
            (issue.report.id(), Rc::downgrade(&issue.alert))
        };
        for _ in 0..10 {
            notify_connection(&state, Some(ConnectError::Occupied("view=123".into())));
        }
        let snapshot = diagnostics::Snapshot::capture(&state.borrow()).report();
        assert!(snapshot.contains(&format!("id={id} attempts=11")));
        assert!(snapshot.contains(&format!("Desktop already owned or restoring: id={id} view=123")));
        notify_connection(&state, None);
        assert!(queued.upgrade().is_none(), "stale warning must not open after recovery");
        assert_eq!(desktop_status(&state.borrow()), DesktopStatus::Unavailable);
        notify_connection(&state, Some(ConnectError::Occupied("view=123".into())));
        let app = state.borrow();
        let next = app.runtime.as_ref().unwrap().notice.active.as_ref().unwrap();
        assert_eq!(next.alert.get(), Alert::Pending);
    }

    #[test]
    fn an_observed_manager_only_adds_context_to_a_real_failure() {
        for name in [None, Some("Stardock Fences")] {
            let mut notice = ConnectionNotice::default();
            let error = ConnectError::Attach(diagnostics::Operation::AttachHook, "Native failure 0x80070005; object_count=1, stage=Attach".into());
            let report = error.record(name);
            let issue = notice.failed(error, Some(report), name).unwrap();
            assert!(issue.needs_warning(false, Duration::ZERO));
            let warning = issue.warning();
            assert!(warning.contains(crate::i18n::text("desktop-connect-cause-generic")));
            assert!(!warning.contains("object_count"));
            assert_eq!(warning.contains("Stardock Fences"), name.is_some());
            assert!(issue.report.details().contains("stage=Attach"));
        }
    }

    #[test]
    fn manual_retry_waits_for_the_current_probe_before_showing_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let state = state(&dir);
        notify_connection(&state, Some(ConnectError::Stale("Previous failure".into())));
        let (probe, sender) = desktop_ready::Probe::pending();
        state.borrow_mut().runtime.as_mut().unwrap().readiness = Some(probe);
        retry_desktop(&state).unwrap();
        {
            let app = state.borrow();
            assert_eq!(desktop_status(&app), DesktopStatus::Reconnecting);
            let r = app.runtime.as_ref().unwrap();
            assert!(r.connecting());
            assert!(r.connection_report().contains("notice=Silent"));
        }
        sender.send(Err("New failure".into())).unwrap();
        reconnect(&state);
        let app = state.borrow();
        assert!(matches!(desktop_status(&app), DesktopStatus::Failure { .. }));
        let r = app.runtime.as_ref().unwrap();
        assert!(!r.connecting());
        assert_eq!(r.desktop_error(), Some(crate::i18n::text("desktop-connect-cause-generic")));
        assert!(r.connection_report().contains("notice=Pending"));
    }

    #[test]
    fn connection_reason_follows_language_switch_from_english() {
        for key in LOCALIZED_CONNECT_KEYS {
            let previous = crate::i18n::with_locale(2, || crate::i18n::text(key));
            crate::i18n::with_locale(0, || {
                assert_eq!(localized_connect_cause(previous), crate::i18n::text(key));
            });
        }
    }

    #[test]
    fn native_causes_localize_body_and_keep_english_diagnostic_details() {
        let cases: &[(&str, &str)] = &[
            ("桌面连接准备失败 (Component): 无法部署 MSIX 桌面组件: 桌面组件缓存内容不匹配", "desktop-connect-cache-mismatch"),
            ("桌面连接准备失败 (Component): msix 必须是普通文件", "desktop-connect-component-failed"),
            ("桌面过滤连接失败 (0x80070005); object_count=8; stage=4", "desktop-connect-handshake-failed"),
            ("Explorer 在 3 秒内未确认桌面过滤连接; view=1", "desktop-connect-timeout"),
            ("Explorer 拒绝桌面过滤请求", "desktop-connect-rejected"),
            ("桌面过滤请求过大", "desktop-connect-invalid"),
            ("Desktop window is no longer available", "ui-desktop-read-failed"),
            ("Desktop readiness worker disconnected", "ui-explorer-disconnected-waiting-to-reconnect"),
        ];
        for (raw, expected_key) in cases {
            for locale in 0..7 {
                crate::i18n::with_locale(locale, || {
                    let mut notice = ConnectionNotice::default();
                    let cause = ConnectError::Attach(diagnostics::Operation::AttachHook, (*raw).to_owned());
                    let report = cause.record(None);
                    let issue = notice.failed(cause, Some(report), None).unwrap();
                    let warning = issue.warning();
                    assert!(warning.contains(crate::i18n::text(expected_key)), "{locale}/{expected_key}: {warning}");
                    assert!(!warning.contains("object_count"));
                    assert!(!warning.contains("MSIX 标记") && !warning.contains("必须是普通文件"));
                    let details = issue.report.details();
                    assert!(details.contains("Diagnostic ID:") && details.contains("event_id="));
                    assert!(details.is_ascii(), "{details}");
                });
            }
        }
        crate::i18n::with_locale(0, || {
            let mut notice = ConnectionNotice::default();
            let cause = ConnectError::Stale("未知中文底层错误 0x80070005".into());
            let report = cause.record(None);
            let issue = notice.failed(cause, Some(report), None).unwrap();
            assert!(issue.warning().contains(crate::i18n::text("desktop-connect-cause-generic")));
            assert!(!issue.warning().contains("未知中文底层错误"));
        });
    }

    #[test]
    #[ignore = "Opens a native startup warning. Run on an isolated desktop."]
    fn native_startup_warning_is_shown_once_and_manual_action_can_redisplay_it() {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
        thread_local! { static COUNT: Cell<u32> = const { Cell::new(0) }; }
        unsafe extern "system" fn dismiss(_: HWND, _: u32, _: usize, _: u32) {
            let dialog = unsafe { GetActiveWindow() };
            let mut class = [0u16; 32];
            let len = unsafe { GetClassNameW(dialog, class.as_mut_ptr(), 32) };
            if String::from_utf16_lossy(&class[..len as usize]) == "#32770" {
                COUNT.with(|n| n.set(n.get() + 1));
                unsafe { PostMessageW(dialog, WM_CLOSE, 0, 0); }
            }
        }
        let _apartment = crate::pane::test_support::apartment();
        let dir = tempfile::tempdir().unwrap();
        let state = state(&dir);
        let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, 100, Some(dismiss)) };
        assert_ne!(timer, 0);
        let wait = |n| crate::pane::test_support::pump_until(|| COUNT.with(Cell::get) >= n, "warning missing");
        notify_connection(&state, Some(ConnectError::Occupied("view=123".into())));
        notify_connection(&state, None);
        notify_connection(&state, Some(ConnectError::Occupied("view=123".into())));
        wait(1);
        for _ in 0..3 {
            notify_connection(&state, Some(ConnectError::Occupied("view=123".into())));
            assert!(state.borrow().runtime.as_ref().unwrap().connection_report().contains("notice=Shown"));
        }
        assert!(explain_unavailable(&state.borrow()));
        wait(2);
        unsafe { KillTimer(std::ptr::null_mut(), timer); }
        assert_eq!(COUNT.with(Cell::get), 2);
    }
}
