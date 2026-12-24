//! Fluent 2 small TabList chrome.

use super::super::canvas::DrawPass;
use super::super::theme::PanelContrast;
use super::{ColorF, Rect, Result, RoundedRect, canvas_result};
use luciddesk_core::RectDip;
use std::time::{Duration, Instant};

const INDICATOR_HEIGHT: f32 = 2.0;
const INDICATOR_INSET: f32 = 6.0;
const SLIDE: Duration = Duration::from_millis(333);

const SCROLL_DURATION: Duration = Duration::from_millis(240);

fn rgb(hex: u32) -> ColorF {
    ColorF::new(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        1.0,
    )
}

pub(super) struct TabListChrome {
    indicator: ColorF,
    indicator_hover: ColorF,
    ink: f32,
    secondary_alpha: f32,
}

impl TabListChrome {
    pub fn new(contrast: &PanelContrast) -> Self {
        let dark = contrast.light_text;
        Self {
            indicator: rgb(if dark { 0x479e_f5 } else { 0x0f6c_bd }),
            indicator_hover: rgb(if dark { 0x62ab_f5 } else { 0x115e_a3 }),
            ink: contrast.ink(),
            secondary_alpha: if dark { 0xd6 as f32 / 255.0 } else { 1.0 - 0x42 as f32 / 255.0 },
        }
    }

    pub fn text(&self, emphasis: f32) -> ColorF {
        let alpha = self.secondary_alpha + (1.0 - self.secondary_alpha) * emphasis.clamp(0.0, 1.0);
        ColorF::new(self.ink, self.ink, self.ink, alpha)
    }

    pub fn indicator(&self, hover: f32) -> ColorF {
        let t = hover.clamp(0.0, 1.0);
        ColorF::new(
            self.indicator.r + (self.indicator_hover.r - self.indicator.r) * t,
            self.indicator.g + (self.indicator_hover.g - self.indicator.g) * t,
            self.indicator.b + (self.indicator_hover.b - self.indicator.b) * t,
            1.0,
        )
    }
}

pub(super) fn indicator_span(bounds: RectDip) -> (f32, f32) {
    // Preserve at least a dot on compressed left-aligned tabs.
    let inset = INDICATOR_INSET.min((bounds.width - INDICATOR_HEIGHT).max(0.0) * 0.5);
    (bounds.x + inset, bounds.x + bounds.width - inset)
}

pub(super) fn paint_indicator(
    target: &DrawPass<'_>,
    left: f32,
    bottom: f32,
    right: f32,
    opacity: f32,
    color: ColorF,
) -> Result<()> {
    let width = right - left;
    if width <= 0.0 || opacity <= 0.0 {
        return Ok(());
    }
    let brush = canvas_result(target.cached_solid_brush(ColorF::new(
        color.r,
        color.g,
        color.b,
        color.a * opacity,
    )))?;
    let rect = Rect::from_xywh(left, bottom - INDICATOR_HEIGHT, width, INDICATOR_HEIGHT);
    let radius = (INDICATOR_HEIGHT * 0.5).min(width * 0.5);
    target.fill_rounded_rect(
        &RoundedRect {
            rect,
            radius_x: radius,
            radius_y: radius,
        },
        &*brush,
    );
    Ok(())
}

#[derive(Default)]
pub(super) struct IndicatorSlide {
    from: (f32, f32),
    target: (f32, f32),
    started: Option<Instant>,
    initialized: bool,
}

impl IndicatorSlide {
    pub fn sample(
        &mut self,
        target: Option<(f32, f32)>,
        now: Instant,
        animate: bool,
    ) -> (Option<(f32, f32)>, bool) {
        let Some(target) = target else {
            self.initialized = false;
            self.started = None;
            return (None, false);
        };
        if !self.initialized || !animate {
            self.initialized = true;
            self.from = target;
            self.target = target;
            self.started = None;
            return (Some(target), false);
        }
        let (current, playing) = self.value(now);
        if (self.target.0 - target.0).abs() > 0.25 || (self.target.1 - target.1).abs() > 0.25 {
            self.from = current;
            self.target = target;
            self.started = Some(now);
            (Some(current), true)
        } else {
            if !playing {
                self.started = None;
            }
            (Some(current), playing)
        }
    }

    fn value(&self, now: Instant) -> ((f32, f32), bool) {
        let Some(started) = self.started else {
            return (self.target, false);
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= SLIDE {
            return (self.target, false);
        }
        let t = elapsed.as_secs_f32() / SLIDE.as_secs_f32();
        let eased = decelerate_max(t);
        let span = (
            self.from.0 + (self.target.0 - self.from.0) * eased,
            self.from.1 + (self.target.1 - self.from.1) * eased,
        );
        (span, true)
    }
}

fn decelerate_max(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let x = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * 0.1 + 3.0 * v * u * u * 0.2 + u * u * u
    };
    let y = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * 0.9 + 3.0 * v * u * u + u * u * u
    };
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..20 {
        let mid = (low + high) * 0.5;
        if x(mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    y((low + high) * 0.5)
}

pub(super) const PAGE_ENTER: Duration = Duration::from_millis(200);
const PAGE_SHIFT: f32 = 16.0;

#[derive(Default)]
pub(super) struct PageEnter {
    last: Option<luciddesk_core::PanelId>,
    started: Option<(Instant, f32)>,
}

impl PageEnter {
    pub(super) fn transitioning(&self, active: luciddesk_core::PanelId, animated: bool) -> bool {
        animated && (self.started.is_some() || self.last.is_some_and(|id| id != active))
    }

    pub fn sample(
        &mut self,
        now: Instant,
        animate: bool,
        active: luciddesk_core::PanelId,
        tabs: &[(luciddesk_core::PanelId, String)],
    ) -> (Option<(f32, f32, f32)>, bool) {
        if self.last != Some(active) {
            let previous = self.last.replace(active);
            let direction = match (
                previous.and_then(|id| tabs.iter().position(|(tab, _)| *tab == id)),
                tabs.iter().position(|(tab, _)| *tab == active),
            ) {
                (Some(from), Some(to)) => (to as f32 - from as f32).signum(),
                _ => 0.0,
            };
            self.started =
                (animate && previous.is_some() && tabs.len() > 1).then_some((now, direction));
        }
        let Some((started, direction)) = self.started else { return (None, false); };
        if !animate {
            self.started = None;
            return (None, false);
        }
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= PAGE_ENTER {
            self.started = None;
            return (None, false);
        }
        let inv = 1.0 - elapsed.as_secs_f32() / PAGE_ENTER.as_secs_f32();
        let eased = 1.0 - inv * inv * inv;
        let dx = PAGE_SHIFT * direction * (1.0 - eased);
        let dy = if direction == 0.0 { 6.0 * (1.0 - eased) } else { 0.0 };
        (Some((dx, dy, 0.35 + 0.65 * eased)), true)
    }
}

#[derive(Default)]
pub(super) struct ScrollMotion {
    from: f32,
    target: f32,
    started: Option<Instant>,
    context: Option<u64>,
}

impl ScrollMotion {
    pub fn sample(&mut self, target: f32, now: Instant, animate: bool, context: u64) -> (f32, bool) {
        if !animate || self.context != Some(context) {
            self.context = Some(context);
            self.from = target;
            self.target = target;
            self.started = None;
            return (target, false);
        }
        if (target - self.target).abs() > 0.0001 {
            let current = self.position(now);
            self.from = current;
            self.target = target;
            self.started = Some(now);
            return (current, true);
        }
        let Some(started) = self.started else { return (target, false); };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= SCROLL_DURATION {
            self.from = target;
            self.started = None;
            return (target, false);
        }
        let t = elapsed.as_secs_f32() / SCROLL_DURATION.as_secs_f32();
        (self.from + (self.target - self.from) * decelerate_max(t), true)
    }

    fn position(&self, now: Instant) -> f32 {
        let Some(started) = self.started else { return self.target; };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= SCROLL_DURATION { return self.target; }
        let t = elapsed.as_secs_f32() / SCROLL_DURATION.as_secs_f32();
        self.from + (self.target - self.from) * decelerate_max(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_motion_slides_to_target_and_resets_across_contexts() {
        let start = Instant::now();
        let mut motion = ScrollMotion::default();
        assert_eq!(motion.sample(0.0, start, true, 1), (0.0, false));
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(motion.sample(2.0, at(10), true, 1), (0.0, true));
        let mid = motion.sample(2.0, at(130), true, 1);
        assert!(mid.1 && mid.0 > 0.0 && mid.0 < 2.0);
        assert_eq!(motion.sample(2.0, at(260), true, 1), (2.0, false));
        let (snapped, playing) = motion.sample(5.0, at(270), true, 2);
        assert_eq!((snapped, playing), (5.0, false));
        assert_eq!(motion.sample(5.0, at(280), false, 2), (5.0, false));
    }

    #[test]
    fn compressed_tabs_retain_a_visible_indicator() {
        for width in [1.0_f32, 2.0, 8.0, 11.5, 12.0, 14.0, 72.0] {
            let bounds = RectDip { x: 20.0, y: 6.0, width, height: 28.0 };
            let (left, right) = indicator_span(bounds);
            assert!(left >= bounds.x && right <= bounds.x + width);
            assert!(right - left >= width.min(INDICATOR_HEIGHT));
            assert_eq!((left + right) * 0.5, bounds.x + width * 0.5);
        }
    }

    #[test]
    fn indicator_curve_is_decelerating_and_reaches_both_ends() {
        assert!(decelerate_max(0.0).abs() < 0.001);
        assert!((decelerate_max(1.0) - 1.0).abs() < 0.001);
        assert!(decelerate_max(0.25) > 0.55);
        assert!(decelerate_max(0.25) <= decelerate_max(0.5));
        assert!(decelerate_max(0.5) <= decelerate_max(0.75));
    }

    #[test]
    fn indicator_slide_starts_from_previous_tab_and_settles() {
        let start = Instant::now();
        let mut slide = IndicatorSlide::default();
        let (span, playing) = slide.sample(Some((10.0, 50.0)), start, true);
        assert_eq!(span, Some((10.0, 50.0)));
        assert!(!playing);

        let (span, playing) = slide.sample(Some((110.0, 190.0)), start, true);
        assert_eq!(span, Some((10.0, 50.0)));
        assert!(playing);

        let midway = slide.sample(Some((110.0, 190.0)), start + SLIDE / 2, true).0.unwrap();
        assert!(midway.0 > 10.0 && midway.0 < 110.0);
        assert!(midway.1 > 50.0 && midway.1 < 190.0);

        let (span, playing) = slide.sample(Some((110.0, 190.0)), start + SLIDE, true);
        assert_eq!(span, Some((110.0, 190.0)));
        assert!(!playing);
        assert!(!slide.sample(Some((110.0, 190.0)), start + SLIDE * 2, true).1);
    }

    #[test]
    fn page_enter_slides_from_the_tab_direction_and_settles() {
        use luciddesk_core::PanelId;
        let tabs = [(PanelId::new(1), "A".to_owned()), (PanelId::new(2), "B".to_owned()), (PanelId::new(3), "C".to_owned())];
        let start = Instant::now();
        let mut enter = PageEnter::default();
        assert_eq!(enter.sample(start, true, PanelId::new(1), &tabs), (None, false));

        let (frame, playing) = enter.sample(start, true, PanelId::new(3), &tabs);
        let (dx, _, alpha) = frame.unwrap();
        assert!(playing && dx > 15.0 && alpha < 0.4);

        let (frame, playing) = enter.sample(start + PAGE_ENTER / 2, true, PanelId::new(3), &tabs);
        let (dx, _, alpha) = frame.unwrap();
        assert!(playing && dx > 0.0 && dx < 2.5 && alpha > 0.9);

        assert_eq!(enter.sample(start + PAGE_ENTER, true, PanelId::new(3), &tabs), (None, false));

        let (frame, playing) = enter.sample(start + PAGE_ENTER, true, PanelId::new(2), &tabs);
        let (dx, dy, _) = frame.unwrap();
        assert!(playing && dx < -15.0 && dy == 0.0);
        assert_eq!(enter.sample(start + PAGE_ENTER * 2, false, PanelId::new(2), &tabs), (None, false));
    }
}
