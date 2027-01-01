use super::WINDOW_FADE_DURATION;
use std::time::Instant;
use windows::canvas::Rect;

/// Interpolate the horizontal offset and width together relative to the track.
#[derive(Default)]
pub struct SegmentMotion {
    from: (f32, f32),
    target: (f32, f32),
    started: Option<Instant>,
    count: Option<usize>,
}

impl SegmentMotion {
    pub fn frame(
        &mut self,
        track: Rect,
        selected: Rect,
        count: usize,
        now: Instant,
        animate: bool,
    ) -> (Rect, bool) {
        let target = (selected.left - track.left, selected.right - selected.left);
        let current = if !animate || self.count != Some(count) {
            self.count = Some(count);
            self.target = target;
            self.started = None;
            target
        } else {
            let current = self.sample(now);
            if (self.target.0 - target.0).abs() > 0.25 || (self.target.1 - target.1).abs() > 0.25 {
                self.from = current;
                self.target = target;
                self.started = Some(now);
            }
            current
        };
        let pill = Rect::from_xywh(
            track.left + current.0,
            selected.top,
            current.1,
            selected.bottom - selected.top,
        );
        (pill, self.started.is_some())
    }

    fn sample(&mut self, now: Instant) -> (f32, f32) {
        let Some(started) = self.started else {
            return self.target;
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= WINDOW_FADE_DURATION {
            self.started = None;
            return self.target;
        }
        let inv = 1.0 - elapsed.as_secs_f32() / WINDOW_FADE_DURATION.as_secs_f32();
        let eased = 1.0 - inv * inv * inv;
        (
            self.from.0 + (self.target.0 - self.from.0) * eased,
            self.from.1 + (self.target.1 - self.from.1) * eased,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_preserves_both_edges_and_resets_when_items_change() {
        let start = Instant::now();
        let track = Rect::from_xywh(40.0, 12.0, 182.0, 32.0);
        let first = Rect::from_xywh(43.0, 15.0, 72.0, 26.0);
        let last = Rect::from_xywh(117.0, 15.0, 102.0, 26.0);
        let mut motion = SegmentMotion::default();
        assert!(!motion.frame(track, first, 2, start, true).1);
        assert!(motion.frame(track, last, 2, start, true).1);
        let now = start + WINDOW_FADE_DURATION / 2;
        let (mid, moving) = motion.frame(track, last, 2, now, true);
        assert!(moving && mid.left > first.left && mid.right < last.right);
        let (reverse, moving) = motion.frame(track, first, 2, now, true);
        assert!(moving);
        assert_eq!((mid.left, mid.right), (reverse.left, reverse.right));
        let (reset, moving) = motion.frame(track, last, 3, now, true);
        assert!(!moving);
        assert_eq!((reset.left, reset.right), (last.left, last.right));
        let (instant, moving) = motion.frame(track, first, 3, now, false);
        assert!(!moving);
        assert_eq!((instant.left, instant.right), (first.left, first.right));
    }
}
