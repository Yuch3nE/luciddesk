//! Common Win32 input and focus rules. The host decides what an activation commits.
use crate::controls::Scrollbar;
use windows::canvas::Rect;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
            TrackMouseEvent,
        },
        WindowsAndMessaging::{
            SIZE_MINIMIZED, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CLOSE,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_SHOWWINDOW, WM_SIZE,
        },
    },
};

/// Request a leave message for the client area. A failed registration may be retried.
pub fn track_leave(hwnd: HWND) -> bool {
    track_mouse(hwnd, TME_LEAVE)
}

pub fn track_non_client_leave(hwnd: HWND) -> bool {
    track_mouse(hwnd, TME_LEAVE | TME_NONCLIENT)
}

fn track_mouse(hwnd: HWND, flags: u32) -> bool {
    let mut tracking = TRACKMOUSEEVENT {
        cbSize: crate::native_size::<TRACKMOUSEEVENT>(),
        dwFlags: flags,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe { TrackMouseEvent(&raw mut tracking) != 0 }
}

pub fn release_capture(hwnd: HWND) {
    // A popup or native editor may already have taken capture.
    unsafe {
        if !hwnd.is_null() && GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureEnd {
    Released,
    Interrupted,
}

impl GestureEnd {
    #[must_use]
    pub fn from_message(msg: u32, wp: usize) -> Option<Self> {
        match msg {
            WM_LBUTTONUP => Some(Self::Released),
            WM_CAPTURECHANGED | WM_CANCELMODE | WM_MOUSEWHEEL | WM_CLOSE => Some(Self::Interrupted),
            WM_SIZE if wp == SIZE_MINIMIZED as usize => Some(Self::Interrupted),
            WM_ACTIVATE if wp & 0xffff == WA_INACTIVE as usize => Some(Self::Interrupted),
            WM_SHOWWINDOW if wp == 0 => Some(Self::Interrupted),
            _ => None,
        }
    }
}

/// Visit each candidate at most once, including the current item after wrapping.
pub fn next_focus(
    count: usize,
    current: Option<usize>,
    backwards: bool,
    mut eligible: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let at = current.filter(|&i| i < count);
    if backwards {
        let end = at.unwrap_or(count);
        (0..end)
            .rev()
            .chain((end..count).rev())
            .find(|&i| eligible(i))
    } else {
        let start = at.map_or(0, |i| i + 1);
        (start..count).chain(0..start).find(|&i| eligible(i))
    }
}

/// Keep keyboard focus in the viewport even during an unfinished scroll.
#[must_use]
pub fn focus_scroll_target(
    bounds: Rect,
    viewport: Rect,
    offset: f32,
    target: f32,
    max: f32,
) -> f32 {
    // Bounds already include the current offset. Keep the pending destination
    // only if the new focus will still be visible when the animation settles.
    let upper = offset + bounds.top - viewport.top - 8.0;
    let lower = offset + bounds.bottom - viewport.bottom + 8.0;
    target.max(lower).min(upper).clamp(0.0, max)
}

/// Signed vertical movement in DIPs, including fractional wheel detents.
#[must_use]
pub fn wheel_delta(wp: usize, distance: f32) -> f32 {
    let bytes = wp.to_le_bytes();
    -f32::from(i16::from_le_bytes([bytes[2], bytes[3]])) / 120.0 * distance
}

/// Hit-test scrollbars in host order, keeping missing entries in the index space.
#[must_use]
pub fn scrollbar_at(bars: &[Option<Scrollbar>], x: f32, y: f32) -> Option<usize> {
    bars.iter()
        .position(|bar| bar.is_some_and(|bar| bar.hit_test(x, y)))
}

/// A drag stays bound to the original scrollbar as the pointer leaves its gutter.
#[derive(Default)]
pub struct ScrollDrag {
    grab: Option<(usize, f32)>,
}

impl ScrollDrag {
    #[must_use]
    pub fn active(&self) -> Option<usize> {
        self.grab.map(|(index, _)| index)
    }

    pub fn cancel(&mut self, hwnd: HWND) {
        if self.grab.take().is_some() {
            release_capture(hwnd);
        }
    }

    #[expect(
        clippy::not_unsafe_ptr_arg_deref,
        reason = "SetCapture accepts an opaque HWND"
    )]
    pub fn pointer(
        &mut self,
        hwnd: HWND,
        bars: &[Option<Scrollbar>],
        msg: u32,
        hover: Option<usize>,
        y: f32,
    ) -> Option<(usize, f32)> {
        let bar = |index: usize| bars.get(index).copied().flatten();
        if msg == WM_LBUTTONDOWN
            && let Some(index) = hover
        {
            self.grab = Some((index, bar(index)?.grab(y)));
            unsafe {
                SetCapture(hwnd);
            }
        }
        let (index, grab) = self.grab?;
        let active = bar(index);
        if msg == WM_LBUTTONUP || active.is_none() {
            self.cancel(hwnd);
        }
        active.map(|bar| (index, bar.drag_to(y, grab)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_focus_retargets_from_visible_bounds_during_scroll() {
        let viewport = Rect::from_xywh(0.0, 40.0, 400.0, 200.0);
        let target = |top, offset, pending| {
            let bounds = Rect::from_xywh(0.0, top, 100.0, 32.0);
            focus_scroll_target(bounds, viewport, offset, pending, 500.0)
        };
        assert_eq!(target(260.0, 20.0, 60.0), 80.0);
        assert_eq!(target(240.0, 40.0, 80.0), 80.0);
        assert_eq!(target(52.0, 40.0, 80.0), 44.0);
        assert_eq!(target(28.0, 100.0, 90.0), 80.0);
        assert_eq!(target(260.0, 490.0, 500.0), 500.0);
    }

    #[test]
    fn focus_wraps_in_both_directions_and_skips_ineligible_controls() {
        let eligible = |index| matches!(index, 1 | 3);
        assert_eq!(next_focus(0, None, false, eligible), None);
        assert_eq!(next_focus(4, Some(3), false, eligible), Some(1));
        assert_eq!(next_focus(4, Some(1), true, eligible), Some(3));
        assert_eq!(next_focus(4, Some(7), true, eligible), Some(3));
        assert_eq!(next_focus(4, None, false, eligible), Some(1));
        assert_eq!(next_focus(4, Some(1), true, |i| i == 1), Some(1));
        assert_eq!(next_focus(4, Some(1), false, |_| false), None);
    }

    #[test]
    fn cancellation_and_release_have_distinct_commit_semantics() {
        use GestureEnd::{Interrupted, Released};
        assert_eq!(GestureEnd::from_message(WM_LBUTTONUP, 0), Some(Released));
        for message in [
            WM_CAPTURECHANGED,
            WM_CANCELMODE,
            WM_MOUSEWHEEL,
            WM_CLOSE,
            WM_SHOWWINDOW,
        ] {
            assert_eq!(GestureEnd::from_message(message, 0), Some(Interrupted));
        }
        assert_eq!(
            GestureEnd::from_message(WM_ACTIVATE, 1 << 16),
            Some(Interrupted)
        );
        assert_eq!(
            GestureEnd::from_message(WM_SIZE, SIZE_MINIMIZED as usize),
            Some(Interrupted)
        );
        for (msg, wp) in [
            (WM_SHOWWINDOW, 1),
            (WM_ACTIVATE, 1),
            (WM_SIZE, 0),
            (WM_LBUTTONDOWN, 0),
        ] {
            assert_eq!(GestureEnd::from_message(msg, wp), None);
        }
    }

    #[test]
    fn wheel_decodes_signed_fractional_detents_without_modifier_bits() {
        assert_eq!(wheel_delta((60 << 16) | 8, 64.0), -32.0);
        assert_eq!(wheel_delta((0xff88 << 16) | 4, 64.0), 64.0);
        assert_eq!(wheel_delta(0, 64.0), 0.0);
    }
}
