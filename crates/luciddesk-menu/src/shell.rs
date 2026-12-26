//! Forward owner-drawn items and lazy submenus through the original Shell
//! provider. Its COM interfaces and subclass stay on the calling STA.
use std::rc::Rc;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{IContextMenu, IContextMenu2, IContextMenu3},
            WindowsAndMessaging::HMENU,
        },
    },
    core::{Interface, Result},
};
use windows_sys::Win32::{
    Foundation::HWND as RawWindow,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_NCDESTROY,
        },
    },
};

enum Handler {
    V3(IContextMenu3),
    V2(IContextMenu2),
}

impl Handler {
    fn for_menu(menu: &IContextMenu) -> Option<Self> {
        menu.cast()
            .map(Self::V3)
            .or_else(|_| menu.cast().map(Self::V2))
            .ok()
    }

    unsafe fn dispatch(&self, message: u32, wp: usize, lp: isize) -> Option<isize> {
        let owner_draw = matches!(message, WM_DRAWITEM | WM_MEASUREITEM);
        if owner_draw && (wp != 0 || lp == 0) {
            return None;
        }
        let (wp, lp) = (WPARAM(wp), LPARAM(lp));
        unsafe {
            match self {
                Self::V3(menu) => {
                    let mut result = LRESULT::default();
                    menu.HandleMenuMsg2(message, wp, lp, Some(&raw mut result))
                        .ok()?;
                    Some(if owner_draw { 1 } else { result.0 })
                }
                Self::V2(menu) if message != WM_MENUCHAR => {
                    menu.HandleMenuMsg(message, wp, lp).ok()?;
                    Some(isize::from(owner_draw))
                }
                Self::V2(_) => None,
            }
        }
    }
}

/// Populate a lazy submenu when building the Windows 11 flyout.
///
/// # Safety
/// The submenu and position must belong to the supplied live context menu.
pub unsafe fn initialize_submenu(menu: &IContextMenu, submenu: HMENU, position: u32) {
    // The low word is the zero-based position. The high word must stay zero
    // because this is not the window's system menu.
    if let Ok(index) = u16::try_from(position)
        && let Some(handler) = Handler::for_menu(menu)
    {
        unsafe {
            handler.dispatch(
                WM_INITMENUPOPUP,
                submenu.0 as usize,
                usize::from(index).cast_signed(),
            )
        };
    }
}

/// Routes native popup messages until the owner is destroyed or the guard drops.
pub struct MenuMessages {
    owner: HWND,
    handler: Rc<Handler>,
}

impl MenuMessages {
    /// Query the provider once for the whole popup. Plain `IContextMenu`
    /// implementations need no subclass.
    ///
    /// # Errors
    /// Returns a Windows error if the owner cannot be subclassed.
    pub fn install(owner: HWND, menu: &IContextMenu) -> Result<Option<Self>> {
        let Some(handler) = Handler::for_menu(menu).map(Rc::new) else {
            return Ok(None);
        };
        // The registration owns a reference. Its address distinguishes it from
        // any later registration on an HWND that Windows may have recycled.
        let registered = Rc::into_raw(Rc::clone(&handler));
        if unsafe {
            SetWindowSubclass(
                owner.0,
                Some(forward),
                registered as usize,
                registered as usize,
            )
        } == 0
        {
            let error = windows::core::Error::from_thread();
            unsafe { drop(Rc::from_raw(registered)) };
            return Err(error);
        }
        Ok(Some(Self { owner, handler }))
    }
}

impl Drop for MenuMessages {
    fn drop(&mut self) {
        unsafe { detach(self.owner.0, Rc::as_ptr(&self.handler)) };
    }
}

unsafe fn detach(hwnd: RawWindow, registered: *const Handler) {
    unsafe {
        if RemoveWindowSubclass(hwnd, Some(forward), registered as usize) != 0 {
            drop(Rc::from_raw(registered));
        }
    }
}

unsafe extern "system" fn forward(
    hwnd: RawWindow,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    let registered = data as *const Handler;
    unsafe {
        match msg {
            WM_NCDESTROY => detach(hwnd, registered),
            WM_DRAWITEM | WM_INITMENUPOPUP | WM_MEASUREITEM | WM_MENUCHAR => {
                // Calling a handler may synchronously destroy the owner.
                Rc::increment_strong_count(registered);
                let handler = Rc::from_raw(registered);
                if let Some(result) = handler.dispatch(msg, wp, lp) {
                    return result;
                }
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}
