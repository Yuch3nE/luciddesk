//! Only the desktop STA owns the pending receiver and publishes `MENU_HOST`.
//! A late wake cannot complete an aborted request or overwrite a newer ACK.
use super::{
    MENU_HOST, MENU_TIMER, OWNER,
    menu::worker::{Preparation, Worker},
    wire, work_message,
};
use windows::{
    Win32::Foundation::{E_ABORT, E_FAIL, E_INVALIDARG},
    core::Result,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        GetPropW, GetWindowThreadProcessId, IsWindow, KillTimer, RemovePropW, SetPropW, SetTimer,
    },
};

#[derive(Default)]
pub(super) enum MenuSession {
    #[default]
    Empty,
    Idle(Worker),
    Preparing(Worker, Preparation),
    Prepared(Worker),
}

impl MenuSession {
    pub(super) fn preparing(&self) -> bool {
        matches!(self, Self::Preparing(..))
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self, Self::Preparing(..) | Self::Prepared(_))
    }

    pub(super) fn prepare(
        &mut self,
        view: HWND,
        owner: HWND,
        request: &wire::Request,
    ) -> Result<()> {
        let context = request.menu.ok_or(E_INVALIDARG)?;
        let mut requested_pid = 0;
        let mut owner_pid = 0;
        unsafe {
            GetWindowThreadProcessId(context.owner as _, &raw mut requested_pid);
            GetWindowThreadProcessId(owner, &raw mut owner_pid);
            if requested_pid == 0 || requested_pid != owner_pid || self.busy() {
                return Err(E_INVALIDARG.into());
            }
            RemovePropW(view, MENU_HOST);
        }
        let worker = match std::mem::take(self) {
            Self::Idle(worker) if worker.is_alive() => worker,
            _ => Worker::create()?,
        };
        let pending = worker.begin_prepare(
            &request.names,
            context,
            request.sequence,
            view as isize,
            work_message(),
            MENU_TIMER,
        )?;
        // Return to Explorer's message loop. The worker posts an immediate
        // wake, and the timer covers lost/reentrant wakes and stalled workers.
        if unsafe { SetTimer(view, MENU_TIMER, 50, None) } == 0 {
            return Err(E_FAIL.into());
        }
        *self = Self::Preparing(worker, pending);
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        view: HWND,
        owner: HWND,
        recovering: bool,
    ) -> Option<(u32, Result<()>)> {
        let Self::Preparing(worker, pending) = self else {
            return None;
        };
        let result = pending.poll(worker)?;
        let sequence = pending.sequence;
        unsafe {
            KillTimer(view, MENU_TIMER);
        }
        let published = result.and_then(|host| unsafe {
            if recovering || IsWindow(owner) == 0 || GetPropW(view, OWNER) != owner {
                return Err(E_ABORT.into());
            }
            if IsWindow(host as _) == 0 || SetPropW(view, MENU_HOST, host as _) == 0 {
                return Err(E_FAIL.into());
            }
            Ok(())
        });
        // Before OPEN, dropping the worker cancels its token and queues shutdown.
        // Never wait a second time for a blocked Shell extension.
        if let Self::Preparing(worker, _) = std::mem::take(self)
            && published.is_ok()
        {
            *self = Self::Prepared(worker);
        }
        Some((sequence, published))
    }

    pub(super) fn abort(&mut self, view: HWND) {
        unsafe {
            KillTimer(view, MENU_TIMER);
        }
        *self = Self::Empty;
    }

    pub(super) fn finish(&mut self, view: HWND, cancel: bool) -> Result<()> {
        unsafe {
            RemovePropW(view, MENU_HOST);
        }
        match std::mem::take(self) {
            Self::Prepared(worker) | Self::Idle(worker) => {
                worker.finish(cancel)?;
                // A cancelled presenter and its STA must never be reused.
                if !cancel {
                    *self = Self::Idle(worker);
                }
            }
            Self::Preparing(..) => unsafe {
                KillTimer(view, MENU_TIMER);
            },
            Self::Empty => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::client::test_windows::Window;
    use std::ptr::null_mut;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, WM_TIMER,
    };

    #[test]
    #[ignore = "creates an isolated Windows Shell view using a temporary file"]
    fn async_menu_publishes_only_the_current_selection() {
        let view = Window::new();
        let owner = Window::new();
        view.owner(owner.hwnd);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("selection.txt");
        std::fs::write(&path, b"test").unwrap();
        let mut menu = MenuSession::default();
        let mut request = wire::Request {
            op: wire::MENU_PREPARE,
            sequence: 38,
            names: vec![path.to_string_lossy().into_owned()],
            menu: Some(wire::MenuContext {
                owner: owner.hwnd as u64,
                x: 10,
                y: 10,
            }),
            drops: vec![],
        };
        menu.prepare(view.hwnd, owner.hwnd, &request).unwrap();
        assert!(menu.preparing());
        assert!(menu.prepare(view.hwnd, owner.hwnd, &request).is_err());
        menu.abort(view.hwnd);
        assert!(menu.poll(view.hwnd, owner.hwnd, false).is_none());
        for sequence in [39, 40] {
            request.sequence = sequence;
            menu.prepare(view.hwnd, owner.hwnd, &request).unwrap();
            assert!(unsafe { GetPropW(view.hwnd, MENU_HOST) }.is_null());
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                assert!(Instant::now() < deadline, "missing menu wake");
                let mut msg = MSG::default();
                unsafe {
                    if PeekMessageW(&raw mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    if msg.hwnd != view.hwnd
                        || msg.wParam != MENU_TIMER
                        || (msg.message != work_message() && msg.message != WM_TIMER)
                    {
                        DispatchMessageW(&raw const msg);
                        continue;
                    }
                }
                if let Some((ack, result)) = menu.poll(view.hwnd, owner.hwnd, false) {
                    result.unwrap();
                    assert_eq!(ack, sequence);
                    break;
                }
            }
            assert!(menu.busy() && !menu.preparing());
            assert_ne!(unsafe { IsWindow(GetPropW(view.hwnd, MENU_HOST)) }, 0);
            assert!(menu.poll(view.hwnd, owner.hwnd, false).is_none());
            menu.finish(view.hwnd, sequence == 40).unwrap();
            assert!(!menu.busy());
            assert!(unsafe { GetPropW(view.hwnd, MENU_HOST) }.is_null());
        }
        assert!(matches!(menu, MenuSession::Empty));
    }
}
