//! Native Shell menus and desktop selection support for Peek.
pub(crate) mod batch;
pub(crate) mod classic;
pub(crate) mod commands;
mod lifetime;
mod peek;
pub(crate) mod popup;
mod selection;
pub(crate) mod site;
pub use peek::{PeekError, peek_desktop_item_with_check};
pub(crate) use selection::update_hints;

use std::cell::Cell;
use windows::Win32::Foundation::ERROR_BUSY;
use windows::Win32::UI::WindowsAndMessaging::{DestroyMenu, HMENU};
use windows::core::Result;
thread_local! { static ACTIVE: Cell<bool> = const { Cell::new(false) }; }
pub(crate) struct ActiveMenu;
impl ActiveMenu {
    pub(crate) fn acquire() -> Result<Self> {
        if ACTIVE.with(|active| active.replace(true)) {
            return Err(windows::core::Error::from_hresult(ERROR_BUSY.to_hresult()));
        }
        Ok(Self)
    }
}
impl Drop for ActiveMenu {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.set(false));
    }
}

pub(crate) struct Menu(pub(crate) HMENU);

impl Menu {
    pub(crate) fn new() -> Result<Self> {
        windows::checked::create_popup_menu().map(Self)
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}
