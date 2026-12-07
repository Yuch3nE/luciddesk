//! Window messages and properties shared by the menu STA and its observer.
use windows_sys::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetPropW},
    core::PCWSTR,
};

pub const OPEN: PCWSTR = windows_sys::w!("LucidDesk.IsolatedMenu.Open.v2");
pub const DISMISS: PCWSTR = windows_sys::w!("LucidDesk.IsolatedMenu.Dismiss.v1");
pub const INVOCATION: PCWSTR = windows_sys::w!("LucidDesk.Menu.Invocation.v1");
pub const CLOSED: PCWSTR = windows_sys::w!("LucidDesk.Menu.Closed.v1");
pub const EXPANDING: PCWSTR = windows_sys::w!("LucidDesk.Menu.Expanding.v1");
pub const OPEN_ERROR: PCWSTR = windows_sys::w!("LucidDesk.Menu.OpenError.v1");
pub const DISMISS_REQUESTED: PCWSTR = windows_sys::w!("LucidDesk.Menu.DismissRequested.v1");
pub const ROUTING_COMMAND: PCWSTR = windows_sys::w!("LucidDesk.Menu.RoutingCommand.v1");
pub const COMMAND_STARTED: PCWSTR = windows_sys::w!("LucidDesk.Menu.CommandStarted.v1");
pub const RENAME: PCWSTR = windows_sys::w!("LucidDesk.Menu.Rename.v1");

#[must_use]
pub fn rename_requested(hwnd: HWND, invocation: usize) -> bool {
    invocation != 0
        && unsafe {
            GetPropW(hwnd, INVOCATION) as usize == invocation
                && GetPropW(hwnd, RENAME) as usize == invocation
        }
}
