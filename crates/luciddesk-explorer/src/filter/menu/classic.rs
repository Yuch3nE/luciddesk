//! Public Shell menu fallback; selection and command ownership stay isolated.
use super::{MenuContext, lifecycle::Invocation};
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCSTR, Result},
};

struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}
struct Routing<'a>(&'a RefCell<Option<IContextMenu>>);
impl Drop for Routing<'_> {
    fn drop(&mut self) {
        self.0.borrow_mut().take();
    }
}

pub(super) fn show(
    hwnd: windows_sys::Win32::Foundation::HWND,
    menu: &IContextMenu,
    context: MenuContext,
    routing: &RefCell<Option<IContextMenu>>,
    invocation: &Invocation,
) -> Result<()> {
    unsafe {
        invocation.check()?;
        let theme = luciddesk_menu::apply_scoped_theme(hwnd);
        let popup = Popup(windows::checked::create_popup_menu()?);
        menu.QueryContextMenu(popup.0, 0, 1, 0x7fff, CMF_NORMAL | CMF_CANRENAME)
            .ok()?;
        invocation.check()?;
        *routing.borrow_mut() = Some(menu.clone());
        let _routing = Routing(routing);
        let frame = luciddesk_menu::MenuFrame::install(hwnd, windows_sys::Win32::Foundation::POINT {
            x: context.x,
            y: context.y,
        });
        let command = TrackPopupMenuEx(
            popup.0,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            context.x,
            context.y,
            HWND(hwnd),
            None,
        )
        .0;
        drop(frame);
        drop(theme);
        windows_sys::Win32::UI::WindowsAndMessaging::RemovePropW(hwnd, luciddesk_menu::session::EXPANDING);
        super::mark_popup_closed(hwnd);
        invocation.check()?;
        if command != 0 {
            menu.InvokeCommand(&CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                hwnd: HWND(hwnd),
                lpVerb: PCSTR((command as usize - 1) as _),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            })?;
        }
        Ok(())
    }
}
