use luciddesk_menu::session;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetPropW, RemovePropW, SetPropW},
};

/// The desktop thread cancels through an atomic token even while a Shell
/// extension blocks the menu STA. Each preparation receives a fresh token.
#[derive(Clone)]
pub(super) struct Invocation(Rc<RefCell<Arc<AtomicBool>>>);
impl Invocation {
    pub fn new(token: Arc<AtomicBool>) -> Self {
        Self(Rc::new(RefCell::new(token)))
    }
    pub fn reset(&self, token: Arc<AtomicBool>) {
        self.cancel();
        *self.0.borrow_mut() = token;
    }
    pub fn cancelled(&self) -> bool {
        self.0.borrow().load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        self.0.borrow().store(true, Ordering::Release);
    }
    pub fn check(&self) -> windows::core::Result<()> {
        if self.cancelled() {
            Err(windows::Win32::Foundation::E_ABORT.into())
        } else {
            Ok(())
        }
    }
    pub fn check_fn(&self) -> Rc<dyn Fn() -> bool> {
        let this = self.clone();
        Rc::new(move || this.cancelled())
    }
    pub fn check_current_fn(&self) -> Rc<dyn Fn() -> bool> {
        let token = Arc::clone(&self.0.borrow());
        Rc::new(move || token.load(Ordering::Acquire))
    }
    pub fn ticket(&self, hwnd: HWND) -> Ticket {
        Ticket {
            hwnd,
            id: unsafe { GetPropW(hwnd, session::INVOCATION) } as usize,
            cancelled: self.check_current_fn(),
        }
    }
}

/// Captures the current invocation before executing a potentially re-entrant Shell call.
pub(super) struct Ticket {
    hwnd: HWND,
    id: usize,
    cancelled: Rc<dyn Fn() -> bool>,
}
impl Ticket {
    #[cfg(test)]
    pub fn detached(cancelled: Rc<dyn Fn() -> bool>) -> Self {
        Self {
            hwnd: std::ptr::null_mut(),
            id: 0,
            cancelled,
        }
    }

    fn matches_host(&self) -> bool {
        self.id != 0 && unsafe { GetPropW(self.hwnd, session::INVOCATION) as usize == self.id }
    }
    pub fn active(&self) -> bool {
        !(self.cancelled)() && (self.hwnd.is_null() || self.matches_host())
    }
    pub fn set(&self, property: windows_sys::core::PCWSTR, value: usize) -> bool {
        !self.hwnd.is_null()
            && self.active()
            && unsafe { SetPropW(self.hwnd, property, value as _) != 0 }
    }
    pub fn rename(&self) -> windows::core::Result<()> {
        if !self.active() {
            return Err(windows::Win32::Foundation::E_ABORT.into());
        }
        if !self.hwnd.is_null()
            && unsafe { SetPropW(self.hwnd, session::RENAME, self.id as _) } == 0
        {
            return Err(windows::core::Error::from_thread());
        }
        Ok(())
    }
    pub fn route(&self) -> Routing<'_> {
        self.set(session::COMMAND_STARTED, self.id);
        self.set(session::ROUTING_COMMAND, self.id);
        Routing(self)
    }
    pub fn finish_routing(&self) {
        if self.matches_host() {
            unsafe { RemovePropW(self.hwnd, session::ROUTING_COMMAND) };
        }
    }
}

pub(super) struct Routing<'a>(&'a Ticket);
impl Drop for Routing<'_> {
    fn drop(&mut self) {
        self.0.finish_routing();
    }
}

#[cfg(test)]
#[test]
fn a_reused_presenter_cannot_reenable_commands_from_a_canceled_invocation() {
    let invocation = Invocation::new(Arc::new(AtomicBool::new(false)));
    let presenter = invocation.check_fn();
    let old_command = invocation.check_current_fn();
    invocation.cancel();
    assert!(presenter() && old_command());
    invocation.reset(Arc::new(AtomicBool::new(false)));
    assert!(!presenter());
    assert!(old_command());
    assert!(!invocation.check_current_fn()());
}
