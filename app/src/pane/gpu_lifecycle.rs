//! Keep the first frame warm, retire hidden panes after a grace period and
//! restore them transparently until the first successful presentation.
use super::{composition::Surface, visibility::Transition, window::common::invalidate};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, KillTimer, PostMessageW, SIZE_MINIMIZED, SetTimer,
        USER_TIMER_MINIMUM, WM_DESTROY, WM_PAINT, WM_SHOWWINDOW, WM_SIZE, WM_TIMER,
        WM_WINDOWPOSCHANGED,
    },
};

const TIMER: usize = 0x4c50_4748;
const DELAY_MS: u32 = 5_000;

#[derive(Default, PartialEq, Eq)]
enum State {
    #[default]
    Active,
    Retired,
    Restoring,
}

#[derive(Default)]
pub(super) struct PaneGpu {
    idle_at: Option<Instant>,
    state: State,
}

pub(super) fn drawable(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

pub(super) fn visibility_change(hwnd: HWND, msg: u32, wp: usize) -> Option<bool> {
    match msg {
        WM_SHOWWINDOW => Some(wp != 0 && unsafe { IsIconic(hwnd) == 0 }),
        WM_SIZE if wp == SIZE_MINIMIZED as usize => Some(false),
        WM_WINDOWPOSCHANGED | WM_SIZE | super::visibility::RECHECK_VISIBILITY => {
            Some(drawable(hwnd))
        }
        _ => None,
    }
}

impl PaneGpu {
    pub fn active(&self) -> bool {
        self.state == State::Active
    }

    pub fn can_paint(&self, hwnd: HWND) -> bool {
        self.active() || drawable(hwnd)
    }

    pub fn visibility_changed(&mut self, hwnd: HWND, visible: bool, prepared: bool) {
        if visible {
            self.cancel(hwnd);
            if !self.active() {
                invalidate(hwnd);
                if self.state == State::Retired {
                    // A layered editor can cover the owner before Windows queues
                    // its first paint. Request one full frame after the show.
                    self.state = State::Restoring;
                    unsafe {
                        PostMessageW(hwnd, WM_PAINT, 0, 0);
                    }
                }
            }
        } else if prepared
            && self.state != State::Retired
            && self.idle_at.is_none()
            && unsafe { SetTimer(hwnd, TIMER, DELAY_MS, None) } != 0
        {
            self.idle_at = Some(Instant::now() + Duration::from_millis(u64::from(DELAY_MS)));
        }
    }

    fn cancel(&mut self, hwnd: HWND) {
        if self.idle_at.take().is_some() {
            unsafe {
                KillTimer(hwnd, TIMER);
            }
        }
    }

    pub fn message(&mut self, hwnd: HWND, msg: u32, wp: usize, retire: impl FnOnce()) -> bool {
        if msg == WM_DESTROY {
            self.cancel(hwnd);
        }
        if msg != WM_TIMER || wp != TIMER {
            return false;
        }
        if let Some(at) = self.idle_at {
            let now = Instant::now();
            if drawable(hwnd) {
                self.cancel(hwnd);
            } else if now >= at {
                self.cancel(hwnd);
                retire();
                self.state = State::Retired;
            } else {
                let remaining = ((at - now).as_millis() as u32 + 1).max(USER_TIMER_MINIMUM);
                unsafe {
                    SetTimer(hwnd, TIMER, remaining, None);
                }
            }
        }
        true
    }

    pub fn new_surface(&mut self, hwnd: HWND) -> windows::core::Result<Surface> {
        let raw = windows::Win32::Foundation::HWND(hwnd);
        if self.active() {
            return Surface::new_pane(raw);
        }
        let surface = Surface::new_pane_with_opacity(raw, 0.0)?;
        self.state = State::Restoring;
        Ok(surface)
    }

    /// Share the restore fade with a newly created pane awaiting its first lens.
    pub fn defer_glass(&mut self, surface: &Surface) -> windows::core::Result<()> {
        if self.active() && surface.awaiting_first_glass() {
            surface.opacity(0.0)?;
            self.state = State::Restoring;
        }
        Ok(())
    }

    pub fn presented(
        &mut self,
        hwnd: HWND,
        surface: &Surface,
        visibility: &mut Transition,
        animated: bool,
    ) -> windows::core::Result<()> {
        if self.state == State::Restoring {
            visibility.reveal_after_present(hwnd, surface, animated)?;
            self.state = State::Active;
        }
        Ok(())
    }
}
