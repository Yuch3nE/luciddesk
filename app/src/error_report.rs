//! Consistent presentation; operation-specific causes remain intact.
mod english;
pub(crate) use english::diagnostic;
use luciddesk_diagnostics::{Level, capture_failure, error_chain};
use luciddesk_window::MessageKind;
use windows_sys::Win32::Foundation::HWND;

#[track_caller]
pub(crate) fn show(owner: isize, component: &str, title: &str, message: &str, kind: MessageKind) {
    let message = nonempty(message);
    let details = match kind {
        MessageKind::Error => Some(record(component, message)),
        MessageKind::Warning => Some(capture_failure(Level::Warn, component, &diagnostic(message)).details()),
        MessageKind::Information => None,
    };
    prepare();
    if let Some(details) = details {
        luciddesk_window::show_message_with_details(owner, title, message, kind, &details);
    } else {
        luciddesk_window::show_message(owner, title, message, kind);
    }
}

fn nonempty(message: &str) -> &str {
    let message = message.trim();
    if message.is_empty() { crate::i18n::text("error-unknown") } else { message }
}

fn prepare() {
    luciddesk_window::set_message_labels(
        crate::i18n::text("dialog-confirm"), crate::i18n::text("dialog-cancel"),
        crate::i18n::text("ui-copy"), crate::i18n::text("copy-retry"),
    );
    crate::pane::with_interface_font(luciddesk_window::set_message_font);
}

pub(crate) fn input_hint(owner: HWND, message: &str) {
    prepare();
    luciddesk_window::show_message(owner as isize, crate::i18n::text("input-check-title"), message, MessageKind::Information);
}

pub(crate) fn open_failed(action: &str) -> String {
    crate::i18n::format("error-open-action", &[("action", action.into())])
}

pub(crate) fn confirm(owner: isize, title: &str, message: &str) -> bool {
    prepare();
    luciddesk_window::confirm_message(owner, title, message, MessageKind::Warning)
}

pub(crate) fn confirm_action(owner: isize, title: &str, message: &str, action: &str) -> bool {
    prepare();
    luciddesk_window::confirm_action(owner, title, message, MessageKind::Warning, action)
}

pub(crate) fn confirm_details(
    owner: isize,
    title: &str,
    intro: &str,
    details: &[luciddesk_window::ConfirmDetail<'_>],
    note: &str,
    kind: MessageKind,
    action: &str,
) -> bool {
    prepare();
    luciddesk_window::confirm_details(owner, title, intro, details, note, kind, action)
}

#[track_caller]
pub(crate) fn error_in(owner: isize, component: &str, message: &str) {
    let details = record(component, message);
    show_recorded(owner, crate::i18n::text("error-operation-title"), message, &details);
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
    luciddesk_window::show_message_with_details(owner, title, nonempty(message), kind, details);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::{Cell, RefCell}, rc::Rc};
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
