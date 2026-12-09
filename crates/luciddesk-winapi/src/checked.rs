//! Checked results for Win32 functions whose native return is a handle.

use crate::{
    Win32::{
        Foundation::HGLOBAL,
        System::Memory::{GMEM_MOVEABLE, GlobalAlloc},
        UI::WindowsAndMessaging::{CreatePopupMenu, HMENU},
    },
    core::Result,
};

pub fn create_popup_menu() -> Result<HMENU> {
    unsafe { CreatePopupMenu() }
}

pub fn movable_global_alloc(bytes: usize) -> Result<HGLOBAL> {
    unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }
}
