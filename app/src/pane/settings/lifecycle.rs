//! Deferred error reporting and startup operation scheduling.
use super::*;

// A closing window must finish destroying its native resources before a modal
// error starts another message loop. Keep the callback owned and borrow-free.
pub(super) fn report_close_errors(errors: &[String], report: impl FnOnce(&str, &str) + 'static) {
    if errors.is_empty() {
        return;
    }
    // Record each cause in English before joining UI strings. Keep the
    // diagnostic available even if Windows cannot schedule the dialog.
    let diagnostic = errors.iter().map(|error| crate::error_report::diagnostic(error)).collect::<Vec<_>>().join("\n");
    let details = crate::error_report::record("settings.close", &diagnostic);
    let message = errors.iter().map(|error| crate::error_report::user_reason_and_detail(error).0).collect::<Vec<_>>().join("\n");
    window::defer_action(move || report(&message, &details));
}

pub(super) fn watch_startup(hwnd: windows_sys::Win32::Foundation::HWND) -> Result<(), String> {
    if unsafe { SetTimer(hwnd, STARTUP_TIMER, 150, None) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    super::super::window::common::invalidate(hwnd);
    Ok(())
}

pub(super) fn start_login_operation(
    controller: &mut crate::startup::Controller,
    hwnd: windows_sys::Win32::Foundation::HWND,
    request: crate::startup::Request,
) -> Result<(), String> {
    let polling = controller.needs_poll();
    if !polling {
        watch_startup(hwnd)?;
    }
    let result = controller.start(request);
    if !polling && result.is_err() {
        unsafe {
            KillTimer(hwnd, STARTUP_TIMER);
        }
    }
    result
}

#[derive(Default)]
pub(super) struct PendingStyles {
    pub material: Option<Backdrop>,
    pub accent: Option<luciddesk_core::AccentColor>,
    pub radius: Option<f32>,
    pub grid: Option<f32>,
    pub snap_gap: Option<u32>,
}

impl PendingStyles {
    pub fn finish(&mut self, state: &Rc<RefCell<PaneApp>>, hwnd: windows_sys::Win32::Foundation::HWND) {
        if self.material.is_none()
            && self.accent.is_none()
            && self.radius.is_none()
            && self.grid.is_none()
            && self.snap_gap.is_none()
        {
            return;
        }
        // A nested message can arrive during another workspace operation.
        // Keep the pending values for the next paint or close in that case.
        let Ok(mut owner) = state.try_borrow_mut() else {
            super::super::window::common::invalidate(hwnd);
            return;
        };
        let errors = self.commit(&mut owner);
        drop(owner);
        for error in errors {
            crate::error_report::error_in(hwnd as isize, "settings.apply", &error);
        }
    }

    // Global settings persist the last visible value even on capture loss.
    pub fn commit(&mut self, owner: &mut PaneApp) -> Vec<String> {
        let mut errors = Vec::new();
        if let Some(original) = self.material.take() {
            if let Err(error) = events::commit_material(owner, original) {
                errors.push(error);
            }
        }
        if let Some(original) = self.accent.take() {
            if let Err(error) = events::commit_accent_color(owner, original) {
                errors.push(error);
            }
        }
        if let Some(original) = self.radius.take() {
            if let Err(error) = events::commit_radius(owner, original) {
                errors.push(error);
            }
        }
        if let Some(original) = self.grid.take() {
            if let Err(error) = events::commit_grid(owner, original) {
                errors.push(error);
            }
        }
        if let Some(value) = self.snap_gap.take()
            && value != snap::gap()
            && let Err(error) = snap::save_gap(&owner.store, value)
        {
            errors.push(error);
        }
        errors
    }
}

pub(super) fn stop_window(hwnd: windows_sys::Win32::Foundation::HWND) {
    controls::cancel_dropdown(hwnd);
    input::release_capture(hwnd);
    unsafe {
        KillTimer(hwnd, CONTROL_MOTION_TIMER);
        KillTimer(hwnd, SELECT_SETTING_TIMER);
        KillTimer(hwnd, REVEAL_TIMER);
    }
}

/// Return false when a caller still owns app state; retry on a later message.
pub(super) fn close(
    state: &Rc<RefCell<PaneApp>>,
    hwnd: windows_sys::Win32::Foundation::HWND,
    pending: &mut PendingStyles,
) -> bool {
    let Ok(mut owner) = state.try_borrow_mut() else {
        return false;
    };
    let errors = pending.commit(&mut owner);
    let window = if owner
        .settings
        .as_ref()
        .is_some_and(|window| window.hwnd().cast() == hwnd)
    {
        owner.settings.take()
    } else {
        None
    };
    drop(owner);
    stop_window(hwnd);
    unsafe {
        KillTimer(hwnd, FONT_LOAD_TIMER);
        KillTimer(hwnd, UPDATE_TIMER);
        KillTimer(hwnd, STARTUP_TIMER);
    }
    // Drop outside the PaneApp borrow: native destruction can send
    // focus messages to other panes. The callback's render resources
    // are released when this invocation returns.
    drop(window);
    report_close_errors(&errors, |message, details| {
        crate::error_report::show_recorded(0, crate::i18n::text("error-operation-title"), message, details);
    });
    true
}
