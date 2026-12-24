//! Coalesce wallpaper-only paints without driving the compositor clock for a
//! shadow fade. Other input can always paint sooner and consume this damage.
use super::{HWND, InvalidateRect, KillTimer, Redraw, SetTimer};
use std::time::{Duration, Instant};

pub(super) const TIMER: usize = 0x4c50_494e;

const TICK: Duration = Duration::from_millis(super::USER_TIMER_MINIMUM as u64);

// A fresh glass frame and an immediate ink Present often compete for the
// same DXGI queue. Use one timer tick for local color changes, preserving
// longer animation delays.
pub(super) fn wallpaper_delay(redraw: Redraw, refracted: bool, delay: Duration) -> Duration {
    if refracted && matches!(redraw, Redraw::Items(_)) {
        delay.max(TICK)
    } else {
        delay
    }
}

#[derive(Default)]
pub(super) struct InkTimer {
    deadline: Option<Instant>,
    deferred: bool,
}

impl InkTimer {
    pub(super) fn after_refraction(&mut self, hwnd: HWND, redraw: Redraw) {
        // A pending fade can become due during the wallpaper submit. Only
        // move it once, even if new frames arrive faster than WM_TIMER.
        if !self.deferred
            && matches!(redraw, Redraw::Items(_))
            && self
                .deadline
                .is_some_and(|due| due <= Instant::now() + Duration::from_millis(2))
        {
            self.cancel(hwnd);
            self.request(hwnd, redraw, TICK);
            self.deferred = self.deadline.is_some();
        }
    }

    pub(super) fn cancel(&mut self, hwnd: HWND) {
        self.deferred = false;
        if self.deadline.take().is_some() {
            unsafe { KillTimer(hwnd, TIMER) };
        }
    }

    pub(super) fn request(&mut self, hwnd: HWND, redraw: Redraw, delay: Duration) {
        if !delay.is_zero() {
            // SetTimer clamps shorter intervals to USER_TIMER_MINIMUM.
            let delay = delay.max(TICK);
            let deadline = Instant::now() + delay;
            // A new sample can bring the paint forward, never starve it by
            // pushing out a deadline that is already scheduled.
            if self.deadline.is_some_and(|old| old <= deadline) {
                return;
            }
            let ms = delay.as_millis() as u32;
            if unsafe { SetTimer(hwnd, TIMER, ms, None) } != 0 {
                self.deadline = Some(deadline);
                return;
            }
        }
        self.cancel(hwnd);
        invalidate_ink(hwnd, redraw);
    }

    pub(super) fn fire(&mut self, hwnd: HWND, redraw: Redraw) {
        if self.deadline.is_some() {
            self.cancel(hwnd);
            invalidate_ink(hwnd, redraw);
        }
    }
}

fn invalidate_ink(hwnd: HWND, redraw: Redraw) {
    if !matches!(redraw, Redraw::Idle) {
        unsafe {
            InvalidateRect(
                hwnd,
                redraw.region().map_or(std::ptr::null(), std::ptr::from_ref),
                0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_ink_after_refraction_needs_a_timer_tick() {
        let local = Redraw::Items(Default::default());
        let tick = Duration::from_millis(10);
        assert_eq!(wallpaper_delay(local, true, Duration::ZERO), tick);
        assert_eq!(wallpaper_delay(local, true, tick * 3), tick * 3);
        assert_eq!(
            wallpaper_delay(local, false, Duration::ZERO),
            Duration::ZERO
        );
        assert_eq!(
            wallpaper_delay(Redraw::Full, true, Duration::ZERO),
            Duration::ZERO
        );
    }

    #[test]
    fn timers_coalesce_and_do_not_rearm_after_cancel_or_fire() {
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Ink timer test")
            .size(16, 16)
            .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        let mut timer = InkTimer::default();
        timer.request(hwnd, Redraw::Full, Duration::from_millis(500));
        let first = timer.deadline.unwrap();
        // A later fade keeps its deadline. An imminent one can move once.
        let local = Redraw::Items(Default::default());
        timer.after_refraction(hwnd, local);
        assert_eq!(timer.deadline, Some(first));
        timer.deadline = Some(Instant::now());
        timer.after_refraction(hwnd, local);
        assert!(timer.deferred);
        let imminent = Instant::now();
        timer.deadline = Some(imminent);
        timer.after_refraction(hwnd, local);
        assert_eq!(timer.deadline, Some(imminent));
        timer.fire(hwnd, local);
        assert!(!timer.deferred);
        timer.request(hwnd, Redraw::Full, Duration::from_millis(500));
        let first = timer.deadline.unwrap();
        timer.request(hwnd, Redraw::Full, Duration::from_secs(1));
        assert_eq!(timer.deadline, Some(first));
        timer.request(hwnd, Redraw::Full, Duration::from_millis(16));
        assert!(timer.deadline.unwrap() < first);
        timer.fire(hwnd, Redraw::Full);
        assert!(timer.deadline.is_none());
        timer.request(hwnd, Redraw::Full, Duration::from_millis(50));
        timer.cancel(hwnd);
        timer.fire(hwnd, Redraw::Full);
        assert!(timer.deadline.is_none());
    }
}
