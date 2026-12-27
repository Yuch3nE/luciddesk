//! Deferred error reporting and startup operation scheduling.
use super::*;

// A closing window must finish destroying its native resources before a modal
// error starts another message loop. Keep the callback owned and borrow-free.
pub(super) fn report_close_errors(errors: Vec<String>, report: impl FnOnce(&str) + 'static) {
    if errors.is_empty() {
        return;
    }
    let message = errors.join("\n");
    let pending = message.clone();
    if !window::defer_action(move || report(&pending)) {
        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "settings.close", &message);
    }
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
}

impl PendingStyles {
    pub fn finish(&mut self, state: &Rc<RefCell<PaneApp>>, hwnd: windows_sys::Win32::Foundation::HWND) {
        if self.material.is_none()
            && self.accent.is_none()
            && self.radius.is_none()
            && self.grid.is_none()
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
            window::error_for(hwnd, &error);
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
        errors
    }
}

pub(super) fn stop_window(hwnd: windows_sys::Win32::Foundation::HWND) {
    controls::cancel_dropdown(hwnd);
    interaction::release_capture(hwnd);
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
    report_close_errors(errors, window::error);
    true
}
