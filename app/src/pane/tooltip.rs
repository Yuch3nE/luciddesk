//! Supply the app's current typography and system-theme fallback to the shared tooltip.
pub(super) use luciddesk_ui::tooltip::Tooltip;
use windows_sys::Win32::Foundation::HWND;

pub(super) fn create(owner: HWND) -> Option<Tooltip> {
    Tooltip::new(owner, super::fonts::family, || {
        super::theme::is_dark(luciddesk_core::PanelTheme::System)
    })
}
