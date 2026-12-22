use crate::controls::motion::{WINDOW_FADE_DURATION, animations_enabled};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

pub(super) const TIMER: usize = 0x4c4a;
const DISMISS_DURATION: Duration = Duration::from_millis(110);
const INITIAL_STEP: Duration = Duration::from_millis(8);
const REVEAL_SLIDE_DIP: f32 = 8.0;
const DISMISS_SLIDE_DIP: f32 = 4.0;

#[derive(Clone, Copy)]
struct Fade {
    started: Option<Instant>,
    duration: Duration,
    from: u8,
    opacity: u8,
    anchor: Option<(i32, i32)>,
    start_offset: i32,
    target_offset: i32,
    last_offset: i32,
    result: Option<isize>,
    layered: bool,
}

#[derive(Default)]
pub(super) struct DialogMotion {
    fade: Cell<Option<Fade>>,
}

impl DialogMotion {
    pub(super) fn active(&self) -> bool {
        self.fade.get().is_some()
    }

    pub(super) fn opacity(&self) -> u8 {
        self.fade.get().map_or(255, |fade| fade.opacity)
    }

    pub(super) fn closing(&self) -> bool {
        self.fade.get().is_some_and(|fade| fade.result.is_some())
    }

    pub(super) fn cancel_slide(&self) {
        if let Some(mut fade) = self.fade.get() {
            fade.anchor = None;
            self.fade.set(Some(fade));
        }
    }

    pub(super) fn reveal(&self, hwnd: HWND, scale: f32, layered: bool) -> bool {
        self.start(hwnd, scale, None, layered)
    }

    pub(super) fn dismiss(&self, hwnd: HWND, scale: f32, result: isize, layered: bool) {
        if !self.closing() && !self.start(hwnd, scale, Some(result), layered) {
            unsafe {
                EndDialog(hwnd, result);
            }
        }
    }

    fn start(&self, hwnd: HWND, scale: f32, result: Option<isize>, layered: bool) -> bool {
        if !animations_enabled() || result.is_some() && unsafe { IsWindowVisible(hwnd) } == 0 {
            return false;
        }
        let current = self.fade.get();
        let layered = current.map_or(layered, |fade| fade.layered);
        let from = current.map_or(if result.is_some() { 255 } else { 0 }, |fade| fade.opacity);
        let duration = if result.is_some() {
            DISMISS_DURATION.mul_f32(f32::from(from) / 255.0)
        } else {
            WINDOW_FADE_DURATION
        };
        if duration.is_zero() {
            return false;
        }
        let mut rect = RECT::default();
        let has_rect = unsafe { GetWindowRect(hwnd, &raw mut rect) } != 0;
        let (anchor, start_offset, target_offset) = if result.is_some() {
            let slide = (DISMISS_SLIDE_DIP * scale).round() as i32;
            match current.and_then(|fade| fade.anchor.map(|anchor| (anchor, fade.last_offset))) {
                Some((anchor, offset)) => (Some(anchor), offset, offset + slide),
                None if has_rect => (Some((rect.left, rect.top)), 0, slide),
                None => (None, 0, 0),
            }
        } else if has_rect {
            let slide = (REVEAL_SLIDE_DIP * scale).round() as i32;
            (Some((rect.left, rect.top)), slide, 0)
        } else {
            (None, 0, 0)
        };
        unsafe {
            if current.is_none() {
                if layered {
                    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                    if style & WS_EX_LAYERED != 0 {
                        return false;
                    }
                    SetWindowLongW(hwnd, GWL_EXSTYLE, (style | WS_EX_LAYERED) as i32);
                    if SetLayeredWindowAttributes(hwnd, 0, from, LWA_ALPHA) == 0 {
                        restore_style(hwnd);
                        return false;
                    }
                }
                if SetTimer(hwnd, TIMER, USER_TIMER_MINIMUM, None) == 0 {
                    if layered {
                        restore_style(hwnd);
                    }
                    return false;
                }
            }
            if let Some((ax, ay)) = anchor
                && result.is_none()
                && start_offset != 0
            {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    ax,
                    ay + start_offset,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        // Defer the animation clock until the first WM_TIMER tick so initial
        // window presentation (ShowWindow / WM_PAINT / RichEdit layout) and
        // layered backing redraws never consume reveal or dismiss frames.
        self.fade.set(Some(Fade {
            started: None,
            duration,
            from,
            opacity: from,
            anchor,
            start_offset,
            target_offset,
            last_offset: start_offset,
            result,
            layered,
        }));
        if layered && result.is_some() && current.is_none() {
            // Switching a visible window to layered rendering can replace its
            // backing bitmap. Populate it before the first fading frame.
            redraw_layered_backing(hwnd);
        }
        true
    }

    /// Advances the active fade. Returns `true` when a reveal animation just finished.
    pub(super) fn tick(&self, hwnd: HWND, animate: bool) -> bool {
        let Some(mut fade) = self.fade.get() else {
            return false;
        };
        let now = Instant::now();
        let elapsed = fade.advance_elapsed(now);
        if animate && elapsed < fade.duration && animations_enabled() {
            let time = (elapsed.as_secs_f32() / fade.duration.as_secs_f32()).clamp(0.0, 1.0);
            let (opacity, offset) = sample_frame(
                time,
                fade.from,
                fade.start_offset,
                fade.target_offset,
                fade.result.is_some(),
            );
            fade.opacity = opacity;
            let moved = fade.anchor.filter(|_| offset != fade.last_offset);
            if moved.is_some() {
                fade.last_offset = offset;
            }
            // Store the new opacity before SetWindowPos so WM_WINDOWPOSCHANGED
            // updates backdrop/corner overlays once at the exact frame opacity.
            self.fade.set(Some(fade));
            unsafe {
                if let Some((ax, ay)) = moved {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        ax,
                        ay + offset,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if !fade.layered || SetLayeredWindowAttributes(hwnd, 0, fade.opacity, LWA_ALPHA) != 0 {
                    return false;
                }
            }
        }
        self.fade.set(None);
        unsafe {
            KillTimer(hwnd, TIMER);
            if let Some(result) = fade.result {
                EndDialog(hwnd, result);
                false
            } else {
                if let Some((ax, ay)) = fade.anchor
                    && fade.last_offset != fade.target_offset
                {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        ax,
                        ay + fade.target_offset,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if fade.layered {
                    SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                    restore_style(hwnd);
                }
                true
            }
        }
    }
}

impl Fade {
    fn advance_elapsed(&mut self, now: Instant) -> Duration {
        let started = *self.started.get_or_insert_with(|| {
            let step = INITIAL_STEP.min(self.duration / 4);
            now.checked_sub(step).unwrap_or(now)
        });
        now.saturating_duration_since(started)
    }
}

fn ease_out_cubic(time: f32) -> f32 {
    let remaining = 1.0 - time.clamp(0.0, 1.0);
    1.0 - remaining * remaining * remaining
}

fn ease_out_quad(time: f32) -> f32 {
    let remaining = 1.0 - time.clamp(0.0, 1.0);
    1.0 - remaining * remaining
}

fn sample_frame(
    time: f32,
    from: u8,
    start_offset: i32,
    target_offset: i32,
    dismissing: bool,
) -> (u8, i32) {
    let eased = if dismissing {
        ease_out_quad(time)
    } else {
        ease_out_cubic(time)
    };
    let opacity = if dismissing {
        (f32::from(from) * (1.0 - eased)).round() as u8
    } else {
        (f32::from(from) + f32::from(255u8.saturating_sub(from)) * eased).round() as u8
    };
    let offset = (start_offset as f32 + (target_offset - start_offset) as f32 * eased).round() as i32;
    (opacity, offset)
}

unsafe fn restore_style(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongW(hwnd, GWL_EXSTYLE, (style & !WS_EX_LAYERED) as i32);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

fn redraw_layered_backing(hwnd: HWND) {
    unsafe {
        InvalidateRect(hwnd, null(), 1);
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_eases_in_smoothly_and_settles_at_anchor() {
        let (a0, y0) = sample_frame(0.0, 0, 8, 0, false);
        let (a_mid, y_mid) = sample_frame(0.5, 0, 8, 0, false);
        let (a1, y1) = sample_frame(1.0, 0, 8, 0, false);
        assert_eq!((a0, y0), (0, 8));
        // Cubic ease-out at t=0.5 is 0.875.
        assert!(a_mid >= 220 && a_mid <= 226, "expected ~223, got {a_mid}");
        assert_eq!(y_mid, 1);
        assert_eq!((a1, y1), (255, 0));
    }

    #[test]
    fn dismiss_responds_immediately_and_continues_without_jump_from_mid_reveal() {
        let (a_early, y_early) = sample_frame(0.25, 255, 0, 4, true);
        assert!(a_early < 160, "dismiss should visibly drop right away, got {a_early}");
        assert!(y_early > 0 && y_early <= 4);

        let (mid_alpha, mid_offset) = sample_frame(0.35, 0, 8, 0, false);
        let (dismiss_start_alpha, dismiss_start_offset) =
            sample_frame(0.0, mid_alpha, mid_offset, mid_offset + 4, true);
        assert_eq!(dismiss_start_alpha, mid_alpha);
        assert_eq!(dismiss_start_offset, mid_offset);
        assert_eq!(
            sample_frame(1.0, mid_alpha, mid_offset, mid_offset + 4, true),
            (0, mid_offset + 4)
        );
    }

    #[test]
    fn deferred_clock_starts_on_first_tick_so_initial_paint_never_skips_animation() {
        let created = Instant::now();
        let mut fade = Fade {
            started: None,
            duration: WINDOW_FADE_DURATION,
            from: 0,
            opacity: 0,
            anchor: Some((0, 0)),
            start_offset: 8,
            target_offset: 0,
            last_offset: 8,
            result: None,
            layered: true,
        };
        // Even if ShowWindow + initial WM_PAINT took 300ms before the first WM_TIMER,
        // the first tick begins smoothly near the start of the reveal curve.
        let first_tick = created + Duration::from_millis(300);
        let elapsed = fade.advance_elapsed(first_tick);
        assert_eq!(elapsed, INITIAL_STEP);
        assert!(elapsed < fade.duration);
        let (opacity, offset) = sample_frame(
            elapsed.as_secs_f32() / fade.duration.as_secs_f32(),
            fade.from,
            fade.start_offset,
            fade.target_offset,
            false,
        );
        assert!(opacity > 0 && opacity < 80, "expected gentle opening frame, got {opacity}");
        assert!(offset > 0 && offset <= 8);
        assert!(fade.advance_elapsed(first_tick + WINDOW_FADE_DURATION) >= fade.duration);
    }
}
