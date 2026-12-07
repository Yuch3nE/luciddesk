use windows::{
    Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        UI::Shell::{IContextMenu, IContextMenu2, IContextMenu3},
    },
    core::Interface,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
};

/// Forwards popup messages to the Shell context menu and returns its window result.
///
/// # Safety
/// The message parameters must be valid for the original window message.
pub unsafe fn dispatch_shell_menu_message(
    menu: &IContextMenu,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> Option<isize> {
    let owner_draw = matches!(message, WM_DRAWITEM | WM_MEASUREITEM);
    if !matches!(
        message,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) || (owner_draw && (wparam != 0 || lparam == 0))
    {
        return None;
    }

    let wparam = WPARAM(wparam);
    let lparam = LPARAM(lparam);
    unsafe {
        if let Ok(menu) = menu.cast::<IContextMenu3>() {
            let mut result = LRESULT::default();
            menu.HandleMenuMsg2(message, wparam, lparam, Some(&raw mut result))
                .ok()
                .ok()?;
            Some(if owner_draw { 1 } else { result.0 })
        } else if message != WM_MENUCHAR {
            menu.cast::<IContextMenu2>()
                .ok()?
                .HandleMenuMsg(message, wparam, lparam)
                .ok()
                .ok()?;
            Some(isize::from(owner_draw))
        } else {
            None
        }
    }
}
