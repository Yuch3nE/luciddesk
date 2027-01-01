//! Window animations share one compositor wait off the UI thread. Each timer requests
//! its next frame only after dispatch, so a busy window cannot accumulate ticks.
#![expect(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "HWND is an opaque Win32 handle passed by value, never a Rust pointer to dereference"
)]
use std::sync::{
    atomic::{AtomicIsize, Ordering},
    mpsc,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, WAIT_FAILED},
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer, USER_TIMER_MINIMUM, WM_TIMER},
};

type Wait = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;

struct Request {
    hwnd: isize,
    id: usize,
    token: isize,
    frame: u32,
    failed: u32,
}

thread_local! {
    static CLOCK: Option<mpsc::Sender<Request>> = start_clock();
}

fn start_clock() -> Option<mpsc::Sender<Request>> {
    // dcomp is a static dependency, but older Windows builds lack the clock export.
    let wait = unsafe {
        let module = GetModuleHandleW(windows_sys::w!("dcomp.dll"));
        if module.is_null() {
            return None;
        }
        let proc = GetProcAddress(
            module,
            windows_sys::s!("DCompositionWaitForCompositorClock"),
        )?;
        std::mem::transmute::<unsafe extern "system" fn() -> isize, Wait>(proc)
    };
    let (sender, receiver) = mpsc::channel::<Request>();
    std::thread::Builder::new()
        .name("pane-frame-clock".into())
        .spawn(move || {
            let mut batch = Vec::new();
            while let Ok(first) = receiver.recv() {
                batch.push(first);
                // A timeout still advances elapsed-time animations on a sleeping display.
                let result = unsafe { wait(0, std::ptr::null(), 50) };
                batch.extend(receiver.try_iter());
                for request in batch.drain(..) {
                    let msg = if result == WAIT_FAILED {
                        request.failed
                    } else {
                        request.frame
                    };
                    unsafe {
                        PostMessageW(request.hwnd as HWND, msg, request.id, request.token);
                    }
                }
            }
        })
        .ok()?;
    Some(sender)
}

/// A per-window timer. The host reserves the native timer ID and two distinct
/// private messages, dispatches them to `tick`, and calls `stop` when idle.
#[derive(Default)]
pub struct FrameTimer<const ID: usize, const FRAME: u32, const CLOCK_FAILED: u32> {
    // None = idle, 0 = native timer. Tokens distinguish restarts and recycled HWNDs.
    token: Option<isize>,
    last: Option<std::time::Instant>,
}

impl<const ID: usize, const FRAME: u32, const CLOCK_FAILED: u32>
    FrameTimer<ID, FRAME, CLOCK_FAILED>
{
    #[must_use]
    pub fn active(&self) -> bool {
        self.token.is_some()
    }

    /// Start on the owning thread. A null HWND would create a thread timer
    /// whose generated ID cannot be dispatched through this window.
    pub fn start(&mut self, hwnd: HWND) -> bool {
        if hwnd.is_null() {
            return false;
        }
        if self.active() {
            return true;
        }
        if self.request(hwnd) {
            // A nested message pump can consume a posted frame while the window's
            // handler is detached. Keep a slow watchdog only during active animation.
            unsafe {
                SetTimer(hwnd, ID, 100, None);
            }
        } else {
            self.fallback(hwnd);
        }
        self.active()
    }

    fn request(&mut self, hwnd: HWND) -> bool {
        static NEXT: AtomicIsize = AtomicIsize::new(1);
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        let request = Request {
            hwnd: hwnd as isize,
            id: ID,
            frame: FRAME,
            failed: CLOCK_FAILED,
            token,
        };
        if token == 0
            || !CLOCK.with(|clock| {
                clock
                    .as_ref()
                    .is_some_and(|sender| sender.send(request).is_ok())
            })
        {
            return false;
        }
        self.token = Some(token);
        self.last = Some(std::time::Instant::now());
        true
    }

    fn fallback(&mut self, hwnd: HWND) {
        self.last = None;
        self.token = (unsafe { SetTimer(hwnd, ID, USER_TIMER_MINIMUM, None) } != 0).then_some(0);
    }

    pub fn stop(&mut self, hwnd: HWND) {
        self.last = None;
        if self.token.take().is_some() && !hwnd.is_null() {
            unsafe {
                KillTimer(hwnd, ID);
            }
        }
    }

    pub fn tick(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize) -> bool {
        if wp != ID || hwnd.is_null() {
            return false;
        }
        if msg == WM_TIMER {
            if self.token == Some(0) {
                return true;
            }
            if self.last.is_none_or(|at| at.elapsed().as_millis() < 80) {
                return false;
            }
        } else if (msg != FRAME && msg != CLOCK_FAILED) || lp == 0 || self.token != Some(lp) {
            return false;
        }
        if msg == CLOCK_FAILED || !self.request(hwnd) {
            self.fallback(hwnd);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_APP, WM_TIMER, WS_POPUP};
    const FRAME: u32 = WM_APP + 1;
    const CLOCK_FAILED: u32 = WM_APP + 2;
    type FrameTimer<const ID: usize> = super::FrameTimer<ID, FRAME, CLOCK_FAILED>;

    #[test]
    fn cancelled_or_replaced_requests_cannot_restart_a_timer() {
        let mut timer = FrameTimer::<4>::default();
        assert!(!timer.start(std::ptr::null_mut()));
        assert!(!timer.active());
        let window = crate::visibility::HiddenWindow::create(
            "Cancelled frames",
            (16, 16),
            WS_POPUP,
            0,
            std::ptr::null_mut(),
            |_, _, _, _| None,
        )
        .unwrap();
        let hwnd = window.hwnd();
        assert!(!timer.tick(hwnd, FRAME, 4, 6));
        timer.token = Some(7);
        assert!(!timer.tick(hwnd, FRAME, 4, 6));
        assert!(!timer.tick(hwnd, FRAME, 2, 7));
        assert!(!timer.tick(hwnd, CLOCK_FAILED, 4, 6));
        assert!(!timer.tick(hwnd, WM_TIMER, 4, 0));
        assert_eq!(timer.token, Some(7));
    }

    #[test]
    fn watchdog_recovers_a_lost_frame_and_rejects_its_late_delivery() {
        let _sta = crate::composition::ComApartment::enter();
        let window = windows_window::Window::new("Animation clock watchdog")
            .size(16, 16)
            .style(WS_POPUP)
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        let mut timer = FrameTimer::<4> {
            token: Some(-1),
            last: Some(
                std::time::Instant::now()
                    .checked_sub(std::time::Duration::from_millis(120))
                    .unwrap(),
            ),
        };
        assert!(timer.tick(hwnd, WM_TIMER, 4, 0));
        assert!(!timer.tick(hwnd, FRAME, 4, -1));
        timer.stop(hwnd);
        assert!(!timer.active());
    }

    #[test]
    fn clock_failure_falls_back_and_stop_rejects_late_ticks() {
        let _sta = crate::composition::ComApartment::enter();
        let window = windows_window::Window::new("Animation clock fallback")
            .size(16, 16)
            .style(WS_POPUP)
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        let mut timer = FrameTimer::<2> {
            token: Some(9),
            last: None,
        };
        assert!(timer.tick(hwnd, CLOCK_FAILED, 2, 9));
        assert!(timer.tick(hwnd, WM_TIMER, 2, 0));
        timer.stop(hwnd);
        assert!(!timer.tick(hwnd, WM_TIMER, 2, 0));
        assert!(!timer.tick(hwnd, FRAME, 2, 9));
        assert!(!timer.active());
    }
}
