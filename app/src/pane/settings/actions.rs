//! Execute settings controls; local UI changes stay separate from app borrows.
use super::*;
use crate::error_report::{error_in, open_failed, with_cause};
use crate::updates::dialog::{self, ShowError};
use luciddesk_ui::control_style as icon;
use windows::{Win32::Foundation::HWND as WindowHandle, checked::copy_text};
use windows_sys::Win32::Foundation::HWND;

#[track_caller]
pub(super) fn setting_failure(
    hwnd: HWND,
    component: &str,
    message: &'static str,
    cause: &(dyn std::error::Error + 'static),
) {
    with_cause(
        hwnd as isize,
        component,
        crate::i18n::text("error-operation-title"),
        crate::i18n::text(message),
        cause,
    );
}

#[track_caller]
pub(super) fn copy_setting(hwnd: HWND, component: &str, text: &str) -> bool {
    if let Err(error) = copy_text(WindowHandle(hwnd), text) {
        setting_failure(hwnd, component, "error-copy-clipboard", &error);
        return false;
    }
    true
}

/// Value snapshot for commands which can post work or open a modal window.
/// Keep no scene references or app borrows across the callback boundary.
#[derive(Clone, Copy)]
pub(super) struct Target<'a> {
    pub state: &'a Rc<RefCell<PaneApp>>,
    pub hwnd: HWND,
    pub appearance: (PanelTheme, Backdrop),
}

impl Target<'_> {
    pub(super) fn open_organizer(self) {
        if let Err(error) = classification::show_organize_preview(self.state, self.hwnd) {
            error_in(self.hwnd as isize, "settings.organizer.open", &error);
        }
    }

    pub(super) fn classification_auto(self, enabled: bool) {
        if let Err(error) = classification::set_auto_organize(self.state, enabled) {
            error_in(self.hwnd as isize, "settings.classification.auto", &error);
        }
    }

    pub(super) fn plugin_enabled(self, id: &str, enabled: bool) {
        if let Err(error) = plugin_page::set_enabled(self.state, id, enabled) {
            crate::error_report::plugin_error_in(self.hwnd as isize, "settings.plugin.enable", &error);
        }
    }

    pub(super) fn plugin_action(self, selected: PanelId, id: &str, action: &serde_json::Value) {
        if let Err(error) = plugin_content::execute(self.state, selected, id, action.clone()) {
            crate::error_report::plugin_error_in(self.hwnd as isize, "settings.plugin.action", &error);
        }
    }

    pub(super) fn reload_config(self, feedback: &Rc<std::cell::Cell<bool>>) {
        let Self { state, hwnd, .. } = self;
        feedback.set(false);
        let feedback = Rc::downgrade(feedback);
        recovery::request_with_success(state, &Event::ReloadConfig, move || {
            if let Some(feedback) = feedback.upgrade() {
                feedback.set(true);
                unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
        });
    }

    pub(super) fn panel_hotkey(self, reset: bool) {
        let (saved, component) = {
            let app = self.state.borrow();
            if reset {
                (show_hotkey::save(&app.store, show_hotkey::default_shortcut()), "settings.hotkey.reset")
            } else {
                let enabled = !show_hotkey::enabled(&app.store);
                (show_hotkey::set_enabled(&app.store, enabled), "settings.hotkey")
            }
        };
        if let Err(error) = saved {
            error_in(self.hwnd as isize, component, &error);
        }
    }

    pub(super) fn graphics(self, key: &str, value: &str, component: &'static str) {
        if let Err(error) = graphics::save(self.state, key, value) {
            error_in(self.hwnd as isize, component, &error);
        }
    }

    pub(super) fn panel_dark(self, fallback: bool) -> bool {
        self.state.borrow().workspace.panel_theme_override().map_or(fallback, theme::is_dark)
    }

    pub(super) fn accent(self, selected: PanelId, value: luciddesk_core::AccentColor) -> bool {
        if let Err(error) = handle(self.state, selected, Event::SetAccentColor(value)) {
            error_in(self.hwnd as isize, "settings.accent", &error);
            return false;
        }
        true
    }

    pub(super) fn material(self, selected: PanelId, value: Backdrop, component: &'static str) {
        if let Err(error) = handle(self.state, selected, Event::Material(value)) {
            error_in(self.hwnd as isize, component, &error);
        }
    }

    pub(super) fn backup_status(self, backup_view: &recovery::View) {
        let Self { hwnd, .. } = self;
        let message = backup_view.status.clone();
        if let Err(error) = window::try_defer_action(move || {
            crate::error_report::show(
                hwnd as isize,
                "settings.backup",
                crate::i18n::text("ui-view-details"),
                &message.render(),
                luciddesk_ui::dialogs::MessageKind::Information,
            );
        }) {
            setting_failure(hwnd, "settings.backup.status", "backup-request-not-scheduled", &error);
        }
    }

    pub(super) fn backup_record(self, path: &std::path::Path, bounds: Option<Rect>, scale: f32) {
        let Self { state, hwnd, appearance, .. } = self;
        let state = Rc::clone(state);
        let path = path.to_owned();
        let anchor = if let Some(bounds) = bounds {
            crate::pane::menu::Anchor::Button(controls::screen_anchor(hwnd, bounds, scale))
        } else {
            let mut point = windows_sys::Win32::Foundation::POINT::default();
            unsafe {
                GetCursorPos(&raw mut point);
            }
            crate::pane::menu::Anchor::Point(point)
        };
        if let Err(error) = window::try_defer_action(move || {
            if unsafe { IsWindow(hwnd) } == 0 {
                return;
            }
            let rows = vec![
                crate::pane::menu::entry(2, crate::i18n::text("ui-export"), icon::EXPORT_ICON, ""),
                crate::pane::menu::entry(0, "", "", ""),
                crate::pane::menu::entry(3, crate::i18n::text("ui-delete"), icon::DELETE, ""),
            ];
            let result = crate::pane::menu::show_entries(
                hwnd,
                anchor,
                appearance.0,
                crate::pane::menu::FlyoutMaterial::Standard(appearance.1),
                rows,
            );
            let event = match result {
                2 => Some(Event::ExportBackupPath(path)),
                3 => Some(Event::DeleteBackup(path)),
                _ => None,
            };
            if let Some(event) = event {
                recovery::request(&state, &event);
            }
        }) {
            setting_failure(hwnd, "settings.backup.menu", "backup-request-not-scheduled", &error);
        }
    }

    pub(super) fn startup_transfer(
        self,
        startup: &crate::startup::Controller,
        sender: &std::sync::mpsc::Sender<Action>,
    ) {
        let Self { hwnd, .. } = self;
        let sender = sender.clone();
        let confirmation = startup.confirmation();
        if let Err(error) = window::try_defer_action(move || {
            if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } {
                return;
            }
            let transfer = match crate::startup::Transfer::preview() {
                Ok(transfer) => transfer,
                Err(error) => {
                    controls::post_setting_action(hwnd, &sender, Action::RefreshStartup(false));
                    crate::error_report::startup_error_in(hwnd as isize, "startup.transfer.preview", &error);
                    return;
                }
            };
            let from = transfer.from().display().to_string();
            let to = transfer.to().display().to_string();
            if crate::error_report::confirm_details(
                hwnd as isize,
                crate::i18n::text("startup-transfer-title"),
                crate::i18n::text("startup-transfer-intro"),
                &[
                    luciddesk_ui::dialogs::ConfirmDetail {
                        label: crate::i18n::text("startup-transfer-from"),
                        value: &from,
                    },
                    luciddesk_ui::dialogs::ConfirmDetail {
                        label: crate::i18n::text("startup-transfer-to"),
                        value: &to,
                    },
                ],
                crate::i18n::text("startup-transfer-note"),
                luciddesk_ui::dialogs::MessageKind::Information,
                crate::i18n::text("startup-transfer-action"),
            ) && let Err(error) = confirmation.submit(transfer, || watch_startup(hwnd))
            {
                if unsafe { IsWindow(hwnd) != 0 } {
                    crate::error_report::startup_error_in(hwnd as isize, "startup.transfer", &error);
                } else {
                    crate::error_report::log("startup.transfer", &error);
                }
            }
        }) {
            with_cause(
                hwnd as isize,
                "startup.transfer.schedule",
                crate::i18n::text("error-operation-title"),
                &open_failed(crate::i18n::text("startup-transfer-title")),
                &error,
            );
        }
    }

    pub(super) fn notes(self) {
        let Self { hwnd, appearance, .. } = self;
        if let Err(error) = window::try_defer_action(move || {
            if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } {
                return;
            }
            if !crate::updates::dialog::show_current_notes(hwnd as isize, appearance.1.kind()) {
                crate::error_report::with_detail(
                    hwnd as isize,
                    "update.notes.open",
                    crate::i18n::text("error-operation-title"),
                    &open_failed(crate::i18n::text("update-current-notes")),
                    "Could not open current release notes",
                );
            }
        }) {
            with_cause(
                hwnd as isize,
                "update.notes.schedule",
                crate::i18n::text("error-operation-title"),
                &open_failed(crate::i18n::text("update-current-notes")),
                &error,
            );
        }
    }

    pub(super) fn show_update(self, updates: &Rc<RefCell<crate::updates::Controller>>) {
        let Self { state, hwnd, appearance, .. } = self;
        let updates = Rc::clone(updates);
        let state = Rc::clone(state);
        if let Err(error) = window::try_defer_action(move || {
            if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } {
                return;
            }
            let owner = hwnd as isize;
            let result = dialog::show(owner, &updates, appearance.1.kind());
            if unsafe { IsWindow(hwnd) } == 0 {
                return;
            }
            match result {
                Err(ShowError::Create) => crate::error_report::with_detail(
                    owner,
                    "update.dialog",
                    crate::i18n::text("error-operation-title"),
                    &open_failed(crate::i18n::text("update-title")),
                    "Could not open the update dialog",
                ),
                Err(ShowError::Action(error)) => crate::error_report::reason_in(
                    owner,
                    "update.dialog",
                    crate::i18n::text("update-operation-failed"),
                    &error,
                ),
                Ok(()) => {}
            }
            if state.borrow().runtime.is_none()
                && updates.borrow().busy()
                && unsafe { SetTimer(hwnd, UPDATE_TIMER, 200, None) } == 0
            {
                setting_failure(hwnd, "update.dialog.timer", "update-failed", &std::io::Error::last_os_error());
            }
            state.borrow().wake.notify();
            refresh_snapshot(hwnd);
        }) {
            with_cause(
                hwnd as isize,
                "update.dialog.schedule",
                crate::i18n::text("error-operation-title"),
                &open_failed(crate::i18n::text("update-title")),
                &error,
            );
        }
    }

    pub(super) fn link(self, url: &str) {
        let Self { hwnd, .. } = self;
        let open = |url: &str| {
            luciddesk_shell::open_shell_identity(
                hwnd as isize,
                &luciddesk_core::ShellIdentity::Namespace { parsing_name: url.into() },
            )
        };
        let result = match open(url) {
            Err(_) if url == crate::updates::STORE_PAGE => open(crate::updates::STORE_WEB_PAGE),
            result => result,
        };
        if let Err(error) = result {
            setting_failure(hwnd, "settings.link.open", "error-open-link", &error);
        }
    }

    pub(super) fn check_updates(self, updates: &Rc<RefCell<crate::updates::Controller>>) -> bool {
        let Self { state, hwnd, .. } = self;
        let mut invalidate = false;
        if !updates.borrow().busy() {
            if state.borrow().runtime.is_none() && unsafe { SetTimer(hwnd, UPDATE_TIMER, 200, None) } == 0 {
                setting_failure(hwnd, "update.check.timer", "update-failed", &std::io::Error::last_os_error());
            } else {
                let result = updates.borrow_mut().check();
                if let Err(error) = result {
                    crate::error_report::reason_in(
                        hwnd as isize,
                        "update.check",
                        crate::i18n::text("update-failed"),
                        &error,
                    );
                }
                state.borrow().wake.notify();
            }
            invalidate = true;
        }
        invalidate
    }

    pub(super) fn cancel_update(self, updates: &Rc<RefCell<crate::updates::Controller>>) {
        let Self { state, hwnd, .. } = self;
        let result = updates.borrow_mut().cancel_install();
        if let Err(error) = result {
            crate::error_report::reason_in(
                hwnd as isize,
                "update.cancel",
                crate::i18n::text("update-operation-failed"),
                &error,
            );
        }
        state.borrow().wake.notify();
    }

    pub(super) fn update_route(
        self,
        updates: &Rc<RefCell<crate::updates::Controller>>,
        key: &'static str,
    ) -> bool {
        let Self { state, hwnd, .. } = self;
        let mut invalidate = false;
        if !updates.borrow().installer_running() {
            let result = state.borrow().store.save_preference("update_route", key);
            match result {
                Ok(()) => {
                    updates.borrow_mut().set_route(key);
                    state.borrow().wake.notify();
                }
                Err(error) => setting_failure(hwnd, "update.route", "error-save-setting", &error),
            }
            invalidate = true;
        }
        invalidate
    }

    pub(super) fn automatic_updates(self, updates: &Rc<RefCell<crate::updates::Controller>>, enabled: bool) {
        let Self { state, hwnd, .. } = self;
        let result = state.borrow().store.save_preference("auto_check_updates", &enabled.to_string());
        match result {
            Ok(()) => {
                updates.borrow_mut().set_automatic_enabled(enabled, std::time::Instant::now());
                state.borrow().wake.notify();
            }
            Err(error) => setting_failure(hwnd, "update.automatic", "error-save-setting", &error),
        }
    }

    pub(super) fn desktop_double_click(self, enabled: bool) {
        let Self { state, hwnd, .. } = self;
        let result = state
            .borrow()
            .store
            .save_preference(desktop_toggle::PREFERENCE, if enabled { "1" } else { "0" })
            .map_err(|error| error.to_string());
        if let Err(error) = result.and_then(|()| desktop_toggle::maintain(state)) {
            error_in(hwnd as isize, "settings.desktop_gesture", &error);
        }
    }

    pub(super) fn startup(self, startup: &mut crate::startup::Controller, enabled: bool) {
        let Self { hwnd, .. } = self;
        let request = crate::startup::Request::SetEnabled { enabled, expected: startup.state().status };
        if let Err(error) = start_login_operation(startup, hwnd, request) {
            crate::error_report::startup_error_in(hwnd as isize, "startup.set", &error);
        }
    }

    pub(super) fn refresh_startup(self, startup: &mut crate::startup::Controller, report_error: bool) {
        let Self { hwnd, .. } = self;
        if let Err(error) = start_login_operation(startup, hwnd, crate::startup::Request::Refresh { report_error })
        {
            crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
        }
    }

    pub(super) fn cli_enabled(self, enabled: bool) {
        let Self { state, hwnd, .. } = self;
        let result = state.borrow().store.save_preference("cli_enabled", &enabled.to_string());
        if let Err(error) = result {
            setting_failure(hwnd, "settings.cli", "error-save-setting", &error);
        }
    }

    pub(super) fn copy_prompt(self, copied: &mut bool) {
        let Self { hwnd, .. } = self;
        *copied = match agent::installation_prompt() {
            Ok(prompt) => copy_setting(hwnd, "settings.skill.copy", &prompt),
            Err(error) => {
                error_in(hwnd as isize, "settings.skill.prepare", &error);
                false
            }
        };
    }

    pub(super) fn log_level(self, level: luciddesk_diagnostics::Level) {
        let Self { state, hwnd, .. } = self;
        let result = state.borrow().store.save_preference("log_level", &level.label().to_ascii_lowercase());
        match result {
            Ok(()) => luciddesk_diagnostics::set_level(level),
            Err(error) => setting_failure(hwnd, "settings.log_level", "error-save-setting", &error),
        }
    }

    pub(super) fn language(self, code: &str) {
        let Self { state, hwnd, .. } = self;
        let result = state.borrow().store.save_preference("language", code);
        if let Err(error) = result {
            setting_failure(hwnd, "settings.language", "error-save-setting", &error);
        }
    }

    pub(super) fn copy_diagnostics(self, copied: &mut bool) {
        let Self { state, hwnd, .. } = self;
        let snapshot = diagnostics::Snapshot::capture(&state.borrow());
        let report = snapshot.report();
        *copied = copy_setting(hwnd, "settings.diagnostics.copy", &report);
    }

    pub(super) fn folder_mode(self, current: &mut folder::EntryMode, value: folder::EntryMode) -> bool {
        let Self { state, hwnd, .. } = self;
        let mut invalidate = false;
        let saved = value.save(&state.borrow().store);
        match saved {
            Ok(()) => {
                *current = value;
                state.borrow().refresh_panel_settings();
                invalidate = true;
            }
            Err(error) => error_in(hwnd as isize, "settings.folder.entry", &error),
        }
        invalidate
    }

    pub(super) fn arrangement(self, current: &mut layout_defaults::Mode, value: layout_defaults::Mode) -> bool {
        let Self { state, hwnd, .. } = self;
        let mut invalidate = false;
        if *current == value {
            return false;
        }
        let saved = events::view_defaults::arrangement(&mut state.borrow_mut(), value);
        match saved {
            Ok(()) => {
                *current = value;
                invalidate = true;
            }
            Err(error) => error_in(hwnd as isize, "settings.layout", &error),
        }
        invalidate
    }

    pub(super) fn folder_defaults(self, current: &mut folder::Defaults, value: folder::Defaults) -> bool {
        let Self { state, hwnd, .. } = self;
        let mut invalidate = false;
        let saved = events::view_defaults::folders(&mut state.borrow_mut(), value);
        match saved {
            Ok(()) => {
                *current = value;
                invalidate = true;
            }
            Err(error) => error_in(hwnd as isize, "settings.folder.defaults", &error),
        }
        invalidate
    }

    pub(super) fn backup_policy(self, current: &mut recovery::Policy, value: recovery::Policy) -> bool {
        let Self { state, hwnd, .. } = self;
        let mut invalidate = false;
        let saved = value.save(&state.borrow().store);
        match saved {
            Ok(()) => {
                *current = value;
                invalidate = true;
            }
            Err(error) => error_in(hwnd as isize, "settings.backup.policy", &error),
        }
        invalidate
    }

    pub(super) fn font(self, host: &mut WindowHost, name: &str) {
        let Self { state, hwnd, .. } = self;
        let result = (|| -> Result<(), String> {
            fonts::save(&state.borrow().store, name)?;
            host.refresh_typography().map_err(|e| e.to_string())?;
            refresh_font_views(state, rename::cancel);
            Ok(())
        })();
        if let Err(error) = result {
            error_in(hwnd as isize, "settings.font", &error);
        }
    }
}

/// Destroying a focused editor can synchronously reenter the owning pane.
pub(super) fn refresh_font_views(
    state: &Rc<RefCell<PaneApp>>,
    mut cancel: impl FnMut(windows_sys::Win32::Foundation::HWND),
) {
    let windows: Vec<_> = state.borrow().views.iter().map(|view| view.window.hwnd().cast()).collect();
    for hwnd in windows {
        cancel(hwnd);
    }
    let mut owner = state.borrow_mut();
    refresh_changed_views(&mut owner, true);
    for view in &owner.views {
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    if let Some((_, panel)) = &owner.panel_settings {
        window::common::invalidate(panel.hwnd());
    }
    if let Some(organizer) = &owner.organizer {
        window::common::invalidate(organizer.hwnd().cast());
    }
    owner.wake.notify();
}
