//! Keep only the probes for visible text and header icons. A new wallpaper frame alone is
//! not a reason to repaint the content swap chain.
use std::collections::HashMap;
use super::{Brush, ColorF, RECT, Rect, Redraw, Result, canvas, canvas_result};
use crate::pane::acrylic::refraction::Sample;
use luciddesk_window::controls::motion::ScalarMotion;
use std::time::{Duration, Instant};

const FADE: Duration = Duration::from_millis(180);
const EDGE_SLIDE: Duration = Duration::from_millis(32);
const SHADOW_FADE: Duration = Duration::from_millis(100);

// Contrast hysteresis uses the destination, never the intermediate gray.
struct Probe {
    // A luminance probe can be narrower than the layout it colors.
    painted: RECT,
    light: bool,
    tone: f32,
    fade: Option<(Instant, f32)>,
    shadow: f32,
    opacity: ScalarMotion,
    split: Option<(f32, bool)>,
    edge: ScalarMotion,
}

impl Probe {
    fn frame(&mut self, now: Option<Instant>) -> f32 {
        let goal = if self.light { 1.0 } else { 0.0 };
        if let Some(now) = now
            && self.tone != goal
        {
            let (start, from) = *self.fade.get_or_insert((now, self.tone));
            let t = now.saturating_duration_since(start).as_secs_f32() / FADE.as_secs_f32();
            if t < 1.0 {
                // Ease both ends so even the first frame stays close to the last visible tone.
                self.tone = from + (goal - from) * t * t * (3.0 - 2.0 * t);
                return self.tone;
            }
        }
        self.fade = None;
        self.tone = goal;
        goal
    }
}

type Area = [i32; 4];

// The most time-sensitive change wins when several labels share a paint.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Motion {
    #[default]
    Shadow,
    Tone,
    Edge,
}

impl Motion {
    fn interval(self, busy: bool) -> Duration {
        let ms = match (self, busy) {
            (Self::Edge, false) => 16,
            (Self::Tone, false) | (Self::Edge, true) => 33,
            (Self::Shadow, false) | (Self::Tone, true) => 50,
            (Self::Shadow, true) => 67,
        };
        Duration::from_millis(ms)
    }
}

#[derive(Default)]
pub(super) struct Ink {
    sample: Option<Sample>,
    areas: HashMap<(Area, bool), Probe>,
    previous: HashMap<(Area, bool), Probe>,
    pub(super) pending: Redraw,
    motion: Motion,
    last_paint: Option<Instant>,
    busy_until: Option<Instant>,
    scale: f32,
    default_tone: f32,
    adaptive_shadow: bool,
    frame: Option<Instant>,
    from_theme: Option<f32>,
}

impl Ink {
    pub(super) fn has_live_sample(&self) -> bool {
        self.sample.as_ref().is_some_and(Sample::is_live)
    }

    pub(super) fn queue_busy(&mut self, now: Instant) {
        // The surface owns the actual retry. Ease the following ink-only frames.
        self.busy_until = Some(now + Duration::from_millis(300));
    }

    pub(super) fn delay(&self, now: Instant) -> Duration {
        let Some(last) = self.last_paint else {
            return Duration::ZERO;
        };
        if !matches!(self.pending, Redraw::Items(_)) {
            return Duration::ZERO;
        }
        let busy = self.busy_until.is_some_and(|until| now < until);
        self.motion
            .interval(busy)
            .saturating_sub(now.saturating_duration_since(last))
    }

    pub(super) fn sync(&mut self, sample: Option<Sample>) -> bool {
        let changed = match (&self.sample, &sample) {
            (None, None) => false,
            (Some(old), Some(new)) if old.same(new) => false,
            (Some(_), Some(new)) => {
                // Sample once per wallpaper update. Animation frames only interpolate.
                let mut changed = false;
                for (&(area, text), probe) in &mut self.areas {
                    let bounds = area.map(|n| n as f32);
                    let (light, shadow, split) = new.evaluate(bounds, Some(probe.light), text);
                    if split != probe.split
                        || (split.is_none() && light != probe.light)
                        || (self.adaptive_shadow && shadow != probe.shadow)
                    {
                        self.pending.include_rect(probe.painted);
                        changed = true;
                    }
                    if split != probe.split {
                        self.motion = Motion::Edge;
                        // Small steps already look continuous. Keep up with the wallpaper
                        // and snap on large jumps such as moving a pane to another screen.
                        if let Some((x, side)) = split
                            && probe.split.is_none_or(|(prev, old)| {
                                side != old || !(5.0..=18.0).contains(&(prev - x).abs())
                            })
                        {
                            probe.edge = ScalarMotion::settled(x);
                        }
                        // A moving boundary already transitions the line. Never fade
                        // the whole line through gray while it enters or leaves.
                        probe.tone = if light { 1. } else { 0. };
                        probe.fade = None;
                        probe.split = split;
                    }
                    probe.shadow = shadow;
                    if light != probe.light {
                        self.motion = self.motion.max(Motion::Tone);
                        // Retarget from the last displayed tone, including mid-fade reversals.
                        probe.light = light;
                        probe.fade = None;
                    }
                }
                changed
            }
            _ => {
                // Gaining or losing the source can change every visible probe.
                self.pending = Redraw::Full;
                true
            }
        };
        if self.sample.is_none() && sample.is_some() && self.frame.is_some() {
            // The wallpaper decoder finished after the initial theme-colored frame.
            self.from_theme = Some(self.default_tone);
        }
        if changed && let Some(sample) = &sample {
            sample.ink_changed();
        }
        self.sample = sample;
        changed
    }

    pub(super) fn begin(
        &mut self,
        full: bool,
        scale: f32,
        default_tone: f32,
        adaptive_shadow: bool,
        frame: Option<Instant>,
    ) {
        if full {
            std::mem::swap(&mut self.areas, &mut self.previous);
            self.areas.clear();
            if self.sample.is_none() {
                self.previous.clear();
            }
        }
        // paint_to includes all pending probes in this frame, even if Windows
        // originally requested a smaller hover region. Collect only future ticks.
        self.pending = Redraw::Idle;
        self.motion = Motion::Shadow;
        self.last_paint = Some(frame.unwrap_or_else(Instant::now));
        self.scale = scale;
        self.default_tone = default_tone;
        self.adaptive_shadow = adaptive_shadow;
        self.frame = frame;
    }

    pub(super) fn finish(&mut self) -> bool {
        self.from_theme = None;
        !matches!(self.pending, Redraw::Idle)
    }

    pub(super) fn restore(&mut self, target: &canvas::DrawPass<'_>) {
        target.select_text_shadow(self.default_tone, None);
    }

    // Paint one shaped layout twice through complementary aliased clips.
    // Even a glyph crossing the edge retains its original advances and coverage.
    pub(super) fn draw(
        &mut self,
        target: &canvas::DrawPass<'_>,
        bounds: [f32; 4],
        alpha: f32,
        fallback: &Brush,
        paint: impl FnMut(&Brush) -> Result<()>,
    ) -> Result<()> {
        let [x, y, w, h] = bounds;
        self.draw_clipped(
            target,
            bounds,
            Rect::from_xywh(x, y, w, h),
            alpha,
            fallback,
            paint,
        )
    }

    pub(super) fn draw_clipped(
        &mut self,
        target: &canvas::DrawPass<'_>,
        bounds: [f32; 4],
        painted: Rect,
        alpha: f32,
        fallback: &Brush,
        mut paint: impl FnMut(&Brush) -> Result<()>,
    ) -> Result<()> {
        let (tone, opacity, split) = self.style(bounds, Some(painted));
        let mut draw = |tone: f32| {
            target.select_text_shadow(tone, opacity);
            if tone == self.default_tone {
                return paint(fallback);
            }
            let brush =
                canvas_result(target.cached_solid_brush(ColorF::new(tone, tone, tone, alpha)))?;
            paint(&brush)
        };
        let Some((edge, left_light)) = split else {
            return draw(tone);
        };
        let left_tone = if left_light { 1. } else { 0. };
        // The probe may cover only part of a clipped cell. Extend to the outer clip.
        let (width, height) = target.size_dip();
        for (left, right, ink) in [(0., edge, left_tone), (edge, width, 1. - left_tone)] {
            target.push_clip(&Rect {
                left,
                top: 0.,
                right,
                bottom: height,
            });
            let result = draw(ink);
            target.pop_clip();
            result?;
        }
        Ok(())
    }

    pub(super) fn tone(&mut self, target: &canvas::DrawPass<'_>, bounds: [f32; 4]) -> f32 {
        let (tone, opacity) = self.sample_style(bounds);
        target.select_text_shadow(tone, opacity);
        tone
    }

    fn sample_style(&mut self, bounds: [f32; 4]) -> (f32, Option<f32>) {
        let (tone, opacity, _) = self.style(bounds, None);
        (tone, opacity)
    }

    pub(super) fn style(
        &mut self,
        bounds: [f32; 4],
        layout: Option<Rect>,
    ) -> (f32, Option<f32>, Option<(f32, bool)>) {
        let Some(sample) = &self.sample else {
            return (self.default_tone, None, None);
        };
        let key = bounds.map(|n| n.round() as i32);
        let area = key.map(|n| n as f32);
        let text = layout.is_some();
        let key = (key, text);
        let probe = self.areas.entry(key).or_insert_with(|| {
            self.previous.remove(&key).unwrap_or_else(|| {
                let (light, shadow, split) = sample.evaluate(area, None, text);
                let tone = if light { 1.0 } else { 0.0 };
                let tone = if split.is_some() {
                    tone
                } else {
                    self.from_theme.unwrap_or(tone)
                };
                Probe {
                    painted: RECT::default(),
                    light,
                    tone,
                    fade: None,
                    shadow,
                    opacity: ScalarMotion::settled(shadow),
                    split,
                    edge: ScalarMotion::settled(split.map_or(0., |s| s.0)),
                }
            })
        });
        // Cover shadow taps, subpixel alignment and the pressed button offset.
        let [x, y, w, h] = bounds;
        let rect = layout.unwrap_or_else(|| Rect::from_xywh(x, y, w, h));
        let scale = self.scale;
        let pad = 2.0 * scale + 1.0;
        probe.painted = RECT {
            left: (rect.left * scale - pad).floor() as i32,
            top: (rect.top * scale - pad).floor() as i32,
            right: (rect.right * scale + pad).ceil() as i32,
            bottom: (rect.bottom * scale + pad).ceil() as i32,
        };
        let tone = probe.frame(self.frame.filter(|_| probe.split.is_none()));
        let mut animating = probe.fade.is_some();
        if animating {
            self.motion = self.motion.max(Motion::Tone);
        }
        let opacity = self.adaptive_shadow.then(|| {
            if let Some(now) = self.frame {
                let (opacity, playing) =
                    probe.opacity.retarget(probe.shadow, now, true, SHADOW_FADE);
                animating |= playing;
                opacity
            } else {
                probe.opacity = ScalarMotion::settled(probe.shadow);
                probe.shadow
            }
        });
        let split = probe.split.map(|(x, light)| {
            let Some(now) = self.frame else {
                probe.edge = ScalarMotion::settled(x);
                return (x, light);
            };
            let (edge, playing) = probe.edge.retarget(x, now, true, EDGE_SLIDE);
            if playing {
                self.motion = Motion::Edge;
            }
            animating |= playing;
            (edge, light)
        });
        if animating {
            self.pending.include_rect(probe.painted);
        }
        (tone, opacity, split)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ink: &mut Ink, now: Option<Instant>) -> (f32, bool) {
        ink.begin(true, 1., 1.0, true, now);
        let tone = ink.sample_style([80., 0., 40., 20.]).0;
        // This label stays on the dark half for the entire test.
        let expected = ink.sample.as_ref().map(|_| 0.0);
        assert_eq!(ink.sample_style([0., 0., 20., 20.]), (1.0, expected));
        (tone, ink.finish())
    }

    #[test]
    fn cadence_tracks_motion_and_recovers_from_queue_pressure() {
        let mut ink = Ink::default();
        let now = Instant::now();
        let ms = Duration::from_millis;
        let area = [0., 0., 100., 24.];
        let text = Some(Rect::from_xywh(0., 0., 100., 24.));
        ink.sync(Some(Sample::split_at(120.)));
        ink.begin(true, 1., 1., true, Some(now));
        ink.style(area, None);
        ink.style([120., 0., 100., 24.], text);
        assert!(!ink.finish());
        assert_eq!(ink.delay(now), Duration::ZERO);

        // A change to the supporting shadow alone is the least urgent.
        assert!(ink.sync(Some(Sample::split_at(75.))));
        assert_eq!(ink.delay(now), ms(50));
        assert!(ink.sync(Some(Sample::split_at(-10.))));
        assert_eq!(ink.delay(now + ms(10)), ms(23));
        // New samples cannot postpone a scheduled paint. A moving split takes priority.
        assert!(ink.sync(Some(Sample::split_at(175.))));
        assert_eq!(ink.delay(now + ms(10)), ms(6));
        ink.queue_busy(now);
        assert_eq!(ink.delay(now + ms(10)), ms(23));
        assert_eq!(ink.delay(now + ms(33)), Duration::ZERO);
        let later = now + ms(310);
        ink.begin(false, 1., 1., true, Some(later));
        ink.style([120., 0., 100., 24.], text);
        ink.style(area, None);
        ink.finish();
        ink.sync(Some(Sample::split_at(185.)));
        assert_eq!(ink.delay(later), ms(16));
        ink.sync(None);
        assert_eq!(ink.delay(later), Duration::ZERO);
    }

    #[test]
    fn paced_tone_fade_reaches_endpoint_after_wallpaper_stops() {
        let mut ink = Ink::default();
        let mut now = Instant::now();
        ink.sync(Some(Sample::split_at(150.)));
        assert_eq!(frame(&mut ink, Some(now)), (1., false));
        ink.sync(Some(Sample::split_at(50.)));
        let start = now;
        let mut previous = 1.;
        for _ in 0..8 {
            let (tone, active) = frame(&mut ink, Some(now));
            assert!(tone <= previous);
            previous = tone;
            if !active {
                assert_eq!(tone, 0.);
                assert!(now - start >= FADE);
                assert_eq!(ink.delay(now), Duration::ZERO);
                return;
            }
            let delay = ink.delay(now);
            assert_eq!(delay, Duration::from_millis(33));
            now += delay;
        }
        panic!("fade never settled");
    }

    #[test]
    fn text_boundary_moves_even_if_the_dominant_color_stays_the_same() {
        let mut ink = Ink::default();
        let now = Instant::now();
        let area = [0., 0., 100., 24.];
        ink.sync(Some(Sample::split_at(65.)));
        ink.begin(true, 1., 1., false, Some(now));
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))).2,
            Some((65., true))
        );
        assert_eq!(ink.style(area, None).2, None);
        assert!(!ink.finish());
        assert!(ink.sync(Some(Sample::split_at(75.))));
        ink.begin(true, 1., 1., false, Some(now));
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))).2,
            Some((65., true))
        );
        assert!(ink.finish());
        ink.begin(true, 1., 1., false, Some(now + EDGE_SLIDE / 2));
        let (edge, light) = ink
            .style(area, Some(Rect::from_xywh(0., 0., 100., 24.)))
            .2
            .unwrap();
        assert!(light && edge > 65. && edge < 75.);
        assert!(ink.finish());
        ink.begin(true, 1., 1., false, None);
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))).2,
            Some((75., true))
        );
        assert!(!ink.finish());
        assert!(!ink.sync(Some(Sample::split_at(75.))));
        assert!(ink.sync(Some(Sample::split_at(105.))));
        ink.begin(true, 1., 1., false, Some(now + FADE));
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))),
            (1., None, None)
        );
        assert!(!ink.finish());
    }

    #[test]
    fn a_moving_edge_can_change_just_the_shadow() {
        let mut ink = Ink::default();
        let area = [0., 0., 100., 24.];
        let now = Instant::now();
        ink.sync(Some(Sample::split_at(120.)));
        ink.begin(true, 1., 1., true, Some(now));
        assert_eq!(ink.sample_style(area), (1., Some(0.)));
        assert!(!ink.finish());
        assert!(ink.sync(Some(Sample::split_at(75.))));
        ink.begin(true, 1., 1., true, Some(now));
        assert_eq!(ink.sample_style(area), (1., Some(0.)));
        assert!(ink.finish());
        ink.begin(true, 1., 1., true, Some(now + SHADOW_FADE));
        let (tone, shadow) = ink.sample_style(area);
        assert_eq!(tone, 1.);
        assert!(shadow.unwrap() > 0.);
        assert!(!ink.finish());
        // Fixed shadow on or off uses the canvas setting and needs no shadow-only frames.
        ink.begin(true, 1., 1., false, Some(now + SHADOW_FADE));
        assert_eq!(ink.sample_style(area), (1., None));
        assert!(!ink.finish());
        assert!(!ink.sync(Some(Sample::split_at(120.))));
    }

    #[test]
    fn fade_reverses_from_current_tone_and_finishes_without_more_wallpaper_frames() {
        let start = Instant::now();
        let mut ink = Ink::default();
        assert!(ink.sync(Some(Sample::split_at(150.))));
        assert_eq!(frame(&mut ink, Some(start)), (1.0, false));
        assert!(ink.sync(Some(Sample::split_at(50.))));
        assert_eq!(frame(&mut ink, Some(start)), (1.0, true));
        let (early, playing) = frame(&mut ink, Some(start + FADE / 6));
        assert!(playing && early > 0.9 && early < 1.0);
        let midway = start + FADE / 2;
        let (gray, playing) = frame(&mut ink, Some(midway));
        assert!(playing && (gray - 0.5).abs() < 0.001);
        assert!(!ink.sync(Some(Sample::split_at(55.))));
        assert!(ink.sync(Some(Sample::split_at(150.))));
        assert_eq!(frame(&mut ink, Some(midway)), (gray, true));
        let (lighter, playing) = frame(&mut ink, Some(midway + FADE / 2));
        assert!(playing && lighter > gray && lighter < 1.0);
        assert_eq!(frame(&mut ink, Some(midway + FADE)), (1.0, false));
    }

    #[test]
    fn first_sample_fades_from_theme_and_disabling_motion_settles_immediately() {
        let mut ink = Ink::default();
        let start = Instant::now();
        assert_eq!(frame(&mut ink, Some(start)), (1.0, false));
        assert!(ink.sync(Some(Sample::split_at(50.))));
        assert_eq!(frame(&mut ink, Some(start)), (1.0, true));
        assert_eq!(frame(&mut ink, None), (0.0, false));
        assert_eq!(frame(&mut ink, Some(start + FADE / 2)), (0.0, false));
    }
}
