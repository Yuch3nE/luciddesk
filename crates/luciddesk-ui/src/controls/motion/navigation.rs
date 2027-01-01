use super::CubicBezier;
use crate::control_style::{PILL_HEIGHT, PILL_WIDTH};
use std::time::{Duration, Instant};
use windows::canvas::Rect;

const NAV_DURATION: Duration = Duration::from_millis(600);
const NAV_MORPH: f32 = 1.0 / 3.0;
static NAV_STRETCH: CubicBezier = CubicBezier::new(0.9, 0.1, 1.0, 0.2);
static NAV_SETTLE: CubicBezier = CubicBezier::new(0.1, 0.9, 0.2, 1.0);

/// The current indicator and the fading tail in the host's viewport.
#[derive(Clone, Copy)]
pub struct NavigationIndicator {
    pub pill: Rect,
    pub tail: Option<(Rect, f32)>,
}

impl NavigationIndicator {
    fn at(center: f32, height: f32) -> Self {
        Self {
            pill: Rect::from_xywh(0.0, center - height * 0.5, 0.0, height),
            tail: None,
        }
    }

    fn towards(self, center: f32, end: Rect, t: f32) -> Self {
        let start = self.pill;
        let span = Rect {
            top: start.top.min(end.top),
            bottom: start.bottom.max(end.bottom),
            ..start
        };
        let blend = |a: Rect, b: Rect, amount: f32| Rect {
            top: a.top + (b.top - a.top) * amount,
            bottom: a.bottom + (b.bottom - a.bottom) * amount,
            ..a
        };
        // A reversal can land inside the stretched pill. In that case start
        // contracting at once instead of holding still for the stretch phase.
        // Use the center so press feedback changing the height cannot switch phases.
        if (start.top..=start.bottom).contains(&center) {
            let ease = NAV_SETTLE.sample(t);
            return Self {
                pill: blend(start, end, ease),
                tail: self
                    .tail
                    .map(|(rect, opacity)| (rect, opacity * (1.0 - ease))),
            };
        }
        if t <= NAV_MORPH {
            let p = t / NAV_MORPH;
            Self {
                pill: blend(start, span, NAV_STRETCH.sample(p)),
                tail: self.tail.map(|(rect, opacity)| (rect, opacity * (1.0 - p))),
            }
        } else {
            let p = (t - NAV_MORPH) / (1.0 - NAV_MORPH);
            let ease = NAV_SETTLE.sample(p);
            let pill = blend(span, end, ease);
            let offset = (f32::midpoint(start.top, start.bottom) - center) * p;
            let tail = Rect {
                top: pill.top + offset,
                bottom: pill.bottom + offset,
                ..pill
            };
            Self {
                pill,
                tail: Some((tail, 1.0 - ease)),
            }
        }
    }
}

#[derive(Default)]
pub struct NavigationMotion {
    target: Option<f32>,
    transition: Option<(Instant, NavigationIndicator)>,
}

impl NavigationMotion {
    pub const DURATION: Duration = NAV_DURATION;

    /// Animate in content coordinates so scrolling alone never retargets the indicator.
    pub fn frame(
        &mut self,
        selected: Rect,
        scroll_offset: f32,
        press: f32,
        now: Instant,
        animate: bool,
    ) -> (NavigationIndicator, bool) {
        let center = f32::midpoint(selected.top, selected.bottom) + scroll_offset;
        let height = PILL_HEIGHT - 2.0 * press.clamp(0.0, 1.0);
        let (shape, moving) = self.sample(center, now, animate, height);
        let place = |r: Rect| {
            Rect::from_xywh(
                selected.left + 3.0,
                r.top - scroll_offset,
                PILL_WIDTH,
                r.bottom - r.top,
            )
        };
        (
            NavigationIndicator {
                pill: place(shape.pill),
                tail: shape.tail.map(|(r, alpha)| (place(r), alpha)),
            },
            moving,
        )
    }

    fn sample(
        &mut self,
        target: f32,
        now: Instant,
        animate: bool,
        height: f32,
    ) -> (NavigationIndicator, bool) {
        if !animate {
            self.target = Some(target);
            self.transition = None;
            return (NavigationIndicator::at(target, height), false);
        }
        let previous = *self.target.get_or_insert(target);
        let mut shape = NavigationIndicator::at(previous, height);
        if let Some((started, origin)) = self.transition {
            let elapsed = now.saturating_duration_since(started);
            if elapsed < NAV_DURATION {
                let t = elapsed.as_secs_f32() / NAV_DURATION.as_secs_f32();
                shape = origin.towards(previous, shape.pill, t);
            } else {
                self.transition = None;
            }
        }
        // Retarget from both visible edges and the fading tail, never just the midpoint.
        if (previous - target).abs() > 0.25 {
            self.target = Some(target);
            self.transition = Some((now, shape));
        }
        (shape, self.transition.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nav_retarget_preserves_both_edges_and_tail_in_either_direction() {
        let start = Instant::now();
        for (from, to) in [(66.0, 370.0), (370.0, 66.0)] {
            for ms in [100, 200, 300] {
                let mut track = NavigationMotion::default();
                let frame = |track: &mut NavigationMotion, target, now| {
                    track.sample(target, now, true, PILL_HEIGHT)
                };
                assert!(!frame(&mut track, from, start).1);
                assert!(frame(&mut track, to, start).1);
                let now = start + Duration::from_millis(ms);
                let (before, _) = frame(&mut track, to, now);
                assert!(before.pill.bottom - before.pill.top > PILL_HEIGHT);
                assert_eq!(before.tail.is_some(), ms > 200);
                for target in [from, 180.0, to, from] {
                    let (after, moving) = frame(&mut track, target, now);
                    assert!(moving);
                    assert_eq!(
                        (after.pill.top, after.pill.bottom),
                        (before.pill.top, before.pill.bottom)
                    );
                    let edges = |(r, alpha): (Rect, f32)| (r.top, r.bottom, alpha);
                    assert_eq!(after.tail.map(edges), before.tail.map(edges));
                }
                let (done, moving) = frame(&mut track, from, now + NAV_DURATION);
                assert!(!moving && done.tail.is_none());
                assert_eq!((done.pill.top, done.pill.bottom), (from - 8.0, from + 8.0));
            }
        }
    }
}
