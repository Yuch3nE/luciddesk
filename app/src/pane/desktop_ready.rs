//! Initial desktop inventory. COM objects never leave the worker STA.
use super::{
    PaneApp,
    hybrid::inventory::{self, Inventory},
    wake::Wake,
};
use luciddesk_core::ShellIdentity;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetParent, GetWindowThreadProcessId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Desktop {
    pub(super) view: isize,
    parent: isize,
    process: u32,
    thread: u32,
}

impl Desktop {
    pub(super) fn current() -> Result<Self, String> {
        let view = luciddesk_explorer::desktop_view()
            .inspect_err(|error| {
                super::diagnostics::failure(super::diagnostics::Operation::DiscoverView, error)
            })
            .map_err(|_| crate::i18n::text("ui-desktop-read-failed"))?;
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(view as _, &mut process) };
        let parent = unsafe { GetParent(view as _) } as isize;
        if process == 0 || thread == 0 || parent == 0 {
            return Err("Desktop window is no longer available".into());
        }
        Ok(Self {
            view,
            parent,
            process,
            thread,
        })
    }

    pub fn validate(self) -> Result<(), String> {
        if Self::current()? != self {
            return Err("Desktop changed during readiness detection; retrying".into());
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ConnectError {
    Stale(String),
    Attach(super::diagnostics::Operation, String),
    Occupied(String),
    Sync(String),
}

pub(super) type Finish =
    Box<dyn FnOnce(&Rc<RefCell<PaneApp>>, Inventory) -> Result<(), ConnectError>>;

pub(super) struct Probe {
    receiver: Receiver<Result<Inventory, String>>,
    finish: Option<Finish>,
}

impl Probe {
    #[cfg(test)]
    pub fn pending() -> (Self, mpsc::Sender<Result<Inventory, String>>) {
        Self::pending_with(|_, _| panic!("failed probe must not attach"))
    }

    #[cfg(test)]
    pub fn pending_with(
        finish: impl FnOnce(&Rc<RefCell<PaneApp>>, Inventory) -> Result<(), ConnectError> + 'static,
    ) -> (Self, mpsc::Sender<Result<Inventory, String>>) {
        let (sender, receiver) = mpsc::channel();
        (
            Self {
                receiver,
                finish: Some(Box::new(finish)),
            },
            sender,
        )
    }

    pub fn start(
        wake: Wake,
        desktop: Desktop,
        managed: Vec<ShellIdentity>,
        finish: impl FnOnce(&Rc<RefCell<PaneApp>>, Inventory) -> Result<(), ConnectError> + 'static,
    ) -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("desktop-ready".into())
            .spawn(move || {
                // Wake on success, failure and unwind, after publishing/disconnecting.
                let _notify = wake.on_drop();
                let sender = sender;
                let started = std::time::Instant::now();
                let result = luciddesk_shell::ShellApartment::initialize_sta()
                    .map_err(|error| error.to_string())
                    .and_then(|_apartment| {
                        inventory::capture_for_view(&managed, desktop.parent)
                    })
                    .inspect_err(|error| {
                        super::diagnostics::failure(
                            super::diagnostics::Operation::InitialInventory,
                            error,
                        )
                    });
                luciddesk_diagnostics::emit!(
                    luciddesk_diagnostics::Level::Info,
                    "desktop.readiness",
                    "outcome={} elapsed_ms={}",
                    if result.is_ok() { "ready" } else { "waiting" },
                    started.elapsed().as_millis()
                );
                let _ = sender.send(result);
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            receiver,
            finish: Some(Box::new(finish)),
        })
    }

    pub fn poll(&self) -> Option<Result<Inventory, String>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("Desktop readiness worker disconnected".into()))
            }
        }
    }
    /// Release the UI observer while the receiver still tracks native work.
    pub fn take_finish(&mut self) -> Option<Finish> {
        self.finish.take()
    }
}

pub(super) fn desktop_inventory_error(error: luciddesk_shell::NativeDesktopError) -> String {
    crate::i18n::text(if error.is_changed() {
        "ui-desktop-is-changing-group-refresh-deferred"
    } else {
        "ui-desktop-read-failed"
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_probe_is_nonblocking_and_preserves_result() {
        let (probe, sender) = Probe::pending();
        assert!(probe.poll().is_none());
        let inventory = Inventory {
            icon_size: 42,
            dpi: 96,
            spacing: (64, 64),
            items: Vec::new(),
        };
        sender.send(Ok(inventory)).unwrap();
        assert_eq!(probe.poll().unwrap().unwrap().icon_size, 42);
    }

    #[test]
    fn probe_reports_failure_and_worker_disconnect() {
        let (probe, sender) = Probe::pending();
        sender.send(Err("Shell not ready".into())).unwrap();
        assert!(matches!(probe.poll(), Some(Err(error)) if error == "Shell not ready"));
        drop(sender);
        assert!(probe.poll().unwrap().is_err());
    }

    #[test]
    fn stale_desktop_cannot_pass_validation() {
        assert!(
            Desktop {
                view: 0,
                parent: 0,
                process: 0,
                thread: 0
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    #[ignore = "requires the interactive Explorer desktop"]
    fn real_desktop_interfaces_are_ready() {
        let desktop = Desktop::current().unwrap();
        let _apartment = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
        inventory::capture_for_view(&[], desktop.parent).unwrap();
        desktop.validate().unwrap();
    }
}
