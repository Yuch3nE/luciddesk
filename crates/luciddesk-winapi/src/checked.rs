//! Checked results for Win32 functions whose native return is a handle.

use crate::{
    Win32::{
        Foundation::HGLOBAL,
        System::Memory::{GMEM_MOVEABLE, GlobalAlloc},
        UI::WindowsAndMessaging::{CreatePopupMenu, HICON, HMENU},
    },
    core::{Error, Result},
};

pub fn create_popup_menu() -> Result<HMENU> {
    let menu = unsafe { CreatePopupMenu() };
    if menu.0.is_null() {
        Err(Error::from_thread())
    } else {
        Ok(menu)
    }
}

pub fn movable_global_alloc(bytes: usize) -> Result<HGLOBAL> {
    let allocation = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) };
    if allocation.0.is_null() {
        Err(Error::from_thread())
    } else {
        Ok(allocation)
    }
}

impl HICON {
    pub fn is_invalid(&self) -> bool {
        self.0.is_null() || self.0 as isize == -1
    }
}
