//! Shared classic menu guard and desktop selection support for Peek.
pub(crate) mod expanded;
mod lifetime;
mod peek;
pub mod selection;
pub use peek::{PeekError, peek_desktop_item_with_check};
pub(crate) use selection::update_hints;

use std::cell::Cell;
use windows::Win32::Foundation::{ERROR_BUSY, HWND};
use windows::core::Result;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsWindowVisible, SetForegroundWindow,
};

thread_local! { static ACTIVE: Cell<bool> = const { Cell::new(false) }; }
pub(crate) struct ActiveMenu;
impl ActiveMenu {
    pub(crate) fn acquire() -> Result<Self> {
        if ACTIVE.with(|active| active.replace(true)) {
            return Err(windows::core::Error::from_hresult(
                ERROR_BUSY.to_hresult(),
            ));
        }
        Ok(Self)
    }
}
impl Drop for ActiveMenu {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.set(false));
    }
}

#[cfg(test)]
#[test]
fn menu_guard_rejects_reentry_until_dropped() {
    let active = ActiveMenu::acquire().unwrap();
    assert!(ActiveMenu::acquire().is_err());
    drop(active);
    assert!(ActiveMenu::acquire().is_ok());
}

struct ReturnFocus {
    owner: HWND,
    desktop: HWND,
}
impl Drop for ReturnFocus {
    fn drop(&mut self) {
        unsafe {
            focus_trace("return-before", self.owner, self.desktop, None);
            // A command may have opened Properties or another app, or the user
            // may have switched away. Never steal focus from that destination.
            if !self.owner.0.is_null()
                && IsWindowVisible(self.owner.0) != 0
                && GetForegroundWindow() == self.desktop.0
            {
                let accepted = SetForegroundWindow(self.owner.0);
                focus_trace("return-attempt", self.owner, self.desktop, Some(accepted));
            }
            focus_trace("return-after", self.owner, self.desktop, None);
        }
    }
}

// Opt-in diagnostics contain window classes/handles only, never window titles
// or filenames. Keep filesystem work out of the Explorer hook and paint paths.
fn focus_trace(stage: &str, owner: HWND, desktop: HWND, accepted: Option<i32>) {
    if !luciddesk_diagnostics::enabled(luciddesk_diagnostics::Level::Trace) {
        return;
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GUITHREADINFO, GetClassNameW, GetGUIThreadInfo,
    };
    unsafe {
        let foreground = GetForegroundWindow();
        let mut name = [0u16; 128];
        let len = GetClassNameW(foreground, name.as_mut_ptr(), 128).max(0) as usize;
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let got = GetGUIThreadInfo(0, &raw mut info);
        luciddesk_diagnostics::emit!(
            luciddesk_diagnostics::Level::Trace,
            "shell.menu.focus",
            "{:?} {stage} owner={:?} desktop={:?} foreground={foreground:?} class={} accepted={accepted:?} gui={got} active={:?} focus={:?}",
            std::time::SystemTime::now(),
            owner.0,
            desktop.0,
            String::from_utf16_lossy(&name[..len]),
            info.hwndActive,
            info.hwndFocus
        );
    }
}
