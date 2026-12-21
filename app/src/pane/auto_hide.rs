//! A single native deadline per hover transition. Only timer messages commit
//! folds, since position and activation messages can reenter the app.
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::{GetCursorPos, KillTimer, SetTimer, WindowFromPoint},
};

pub(super) const TIMER: usize = 3;
const EXPAND: Duration = Duration::from_millis(120);
const COLLAPSE: Duration = Duration::from_millis(600);

/// Who owns the fold while the pointer is over the pane.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Restore {
    Off,
    /// Auto-hide owns both directions: hover expands, leaving folds.
    AutoHide,
    /// A manual fold opens on hover and folds again once the pointer leaves.
    Manual,
}

#[derive(Default)]
pub(super) struct AutoHide {
    pending: Option<(bool, Instant)>,
    wait_for_exit: bool,
    restored: bool,
}

#[derive(Debug, PartialEq)]
enum Action {
    Idle,
    Cancel,
    Arm(Duration),
    Apply(bool),
}

impl AutoHide {
    pub(super) fn cancel(&mut self, hwnd: HWND) {
        if self.pending.take().is_some() {
            unsafe { KillTimer(hwnd, TIMER); }
        }
    }

    pub(super) fn reset(&mut self, hwnd: HWND, manual_collapse: bool) {
        self.cancel(hwnd);
        self.wait_for_exit = manual_collapse;
        self.restored = false;
    }

    pub(super) fn sync(&mut self, hwnd: HWND, collapsed: bool, restore: Restore, tick: bool) -> Option<bool> {
        let mut cursor = POINT::default();
        let hovered = unsafe { GetCursorPos(&raw mut cursor) != 0 && WindowFromPoint(cursor) == hwnd };
        match self.update(collapsed, hovered, restore, tick, Instant::now()) {
            Action::Idle => {}
            Action::Cancel => unsafe { KillTimer(hwnd, TIMER); },
            Action::Arm(delay) => {
                let ms = delay.as_millis().max(1) as u32;
                if unsafe { SetTimer(hwnd, TIMER, ms, None) } == 0 {
                    self.cancel(hwnd);
                }
            }
            Action::Apply(value) => {
                unsafe { KillTimer(hwnd, TIMER); }
                self.restored = restore == Restore::Manual && !value;
                return Some(value);
            }
        }
        None
    }

    fn update(&mut self, collapsed: bool, hovered: bool, restore: Restore, tick: bool, now: Instant) -> Action {
        // A manual fold under the pointer must survive the current hover.
        if !hovered || !collapsed {
            self.wait_for_exit = false;
        }
        let target = if self.wait_for_exit {
            None
        } else {
            match restore {
                Restore::Off => None,
                Restore::AutoHide => (collapsed == hovered).then_some(!hovered),
                Restore::Manual if collapsed => hovered.then_some(false),
                Restore::Manual if self.restored => (!hovered).then_some(true),
                Restore::Manual => None,
            }
        };
        let Some(target) = target else {
            return if self.pending.take().is_some() { Action::Cancel } else { Action::Idle };
        };
        if let Some((pending, deadline)) = self.pending && pending == target {
            if !tick { return Action::Idle; }
            if now < deadline { return Action::Arm(deadline - now); }
            self.pending = None;
            return Action::Apply(target);
        }
        let delay = if target { COLLAPSE } else { EXPAND };
        self.pending = Some((target, now + delay));
        Action::Arm(delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_never_rearms_a_running_or_due_timer() {
        let cases = [
            (true, true, Restore::AutoHide, false),
            (false, false, Restore::AutoHide, true),
            (true, true, Restore::Manual, false),
            (false, false, Restore::Manual, true),
        ];
        for (collapsed, hovered, restore, target) in cases {
            let delay = if target { COLLAPSE } else { EXPAND };
            let mut state = AutoHide::default();
            state.restored = restore == Restore::Manual && target;
            let now = Instant::now();
            assert_eq!(state.update(collapsed, hovered, restore, false, now), Action::Arm(delay));
            for ms in 1..=650 {
                assert_eq!(state.update(collapsed, hovered, restore, false, now + Duration::from_millis(ms)), Action::Idle);
            }
            assert_eq!(state.update(collapsed, hovered, restore, true, now + Duration::from_millis(651)), Action::Apply(target));
            assert_eq!(state.update(target, hovered, restore, false, now + Duration::from_secs(1)), Action::Idle);
            assert!(state.pending.is_none());
        }
    }

    #[test]
    fn native_deadline_survives_pointer_updates_and_stops_on_suspension() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let window = windows_window::Window::new("Auto hide timer test")
            .quit_on_close(false).style(WS_POPUP).size(10, 10).create().unwrap();
        let hwnd = window.hwnd().cast();
        let mut state = AutoHide::default();
        assert_eq!(state.sync(hwnd, false, Restore::AutoHide, false), None);
        state.cancel(hwnd);
        assert!(state.pending.is_none());
        assert_eq!(state.sync(hwnd, false, Restore::AutoHide, false), None);
        let mut msg = MSG::default();
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < until, "continuous updates postponed the native timer");
            assert_eq!(state.sync(hwnd, false, Restore::AutoHide, false), None);
            if unsafe { PeekMessageW(&raw mut msg, hwnd, WM_TIMER, WM_TIMER, PM_REMOVE) } != 0
                && msg.wParam == TIMER && state.sync(hwnd, false, Restore::AutoHide, true) == Some(true)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert!(state.pending.is_none());
    }

    #[test]
    fn leaving_and_stale_ticks_cannot_shorten_the_next_dwell() {
        let mut state = AutoHide::default();
        let now = Instant::now();
        assert_eq!(state.update(true, true, Restore::AutoHide, false, now), Action::Arm(EXPAND));
        assert_eq!(state.update(true, false, Restore::AutoHide, false, now), Action::Cancel);
        let next = now + Duration::from_millis(100);
        assert_eq!(state.update(true, true, Restore::AutoHide, false, next), Action::Arm(EXPAND));
        assert_eq!(state.update(true, true, Restore::AutoHide, true, now + EXPAND), Action::Arm(Duration::from_millis(100)));
        assert_eq!(state.update(true, true, Restore::AutoHide, true, next + EXPAND), Action::Apply(false));
    }

    #[test]
    fn manual_collapse_requires_a_new_hover() {
        let mut state = AutoHide::default();
        let now = Instant::now();
        state.reset(std::ptr::null_mut(), true);
        assert_eq!(state.update(true, true, Restore::AutoHide, false, now), Action::Idle);
        assert_eq!(state.update(true, true, Restore::AutoHide, true, now + EXPAND), Action::Idle);
        assert_eq!(state.update(true, false, Restore::AutoHide, false, now + EXPAND), Action::Idle);
        let next = now + COLLAPSE;
        assert_eq!(state.update(true, true, Restore::AutoHide, false, next), Action::Arm(EXPAND));
        assert_eq!(state.update(true, true, Restore::AutoHide, true, next + EXPAND), Action::Apply(false));
    }

    #[test]
    fn manual_fold_opens_on_hover_and_folds_after_leaving() {
        let mut state = AutoHide::default();
        let now = Instant::now();
        // A regular expanded pane ignores the pointer.
        assert_eq!(state.update(false, true, Restore::Manual, false, now), Action::Idle);
        assert_eq!(state.update(false, false, Restore::Manual, false, now), Action::Idle);
        assert_eq!(state.update(true, true, Restore::Manual, false, now), Action::Arm(EXPAND));
        assert_eq!(state.update(true, true, Restore::Manual, true, now + EXPAND), Action::Apply(false));
        state.restored = true;
        assert_eq!(state.update(false, true, Restore::Manual, false, now), Action::Idle);
        assert_eq!(state.update(false, false, Restore::Manual, false, now), Action::Arm(COLLAPSE));
        assert_eq!(state.update(false, false, Restore::Manual, true, now + COLLAPSE), Action::Apply(true));
        state.restored = false;
        // The fold it caused does not reopen until the pointer enters again.
        assert_eq!(state.update(true, false, Restore::Manual, false, now), Action::Idle);
    }
}