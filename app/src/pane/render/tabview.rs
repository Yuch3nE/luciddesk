//! Fluent 2 tab indicators and page transitions.

use super::super::animation::CubicBezier;
use super::super::canvas::DrawPass;
use super::super::theme::PanelContrast;
use super::{ColorF, Rect, Result, RoundedRect, canvas_result};
use crate::pane::{
    GroupModel,
    tabs::{TabStrip, drag::Lift},
};
use luciddesk_core::{PanelId, RectDip};
use luciddesk_window::control_style::Palette;
use luciddesk_window::controls::motion::ScalarMotion;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// WinUI 3 / Fluent 2 SelectorBar selection indicator thickness (3 DIP circular pill).
const INDICATOR_HEIGHT: f32 = 3.0;
const INDICATOR_INSET: f32 = 10.0;
const SLIDE: Duration = Duration::from_millis(280);
static INDICATOR_LEAD: CubicBezier = CubicBezier::new(0.1, 0.9, 0.2, 1.0);
static INDICATOR_TRAIL: CubicBezier = CubicBezier::new(0.75, 0.0, 0.45, 1.0);

const SCROLL_DURATION: Duration = Duration::from_millis(240);
const LIFT_DURATION: Duration = Duration::from_millis(110);
const REORDER_DURATION: Duration = Duration::from_millis(160);

/// Retain positions by identity through the index change on mouse-up.
/// Reversing direction retargets each neighbor from its current position.
#[derive(Default)]
pub(super) struct Reorder {
    raised: Option<PanelId>,
    elevation: ScalarMotion,
    positions: HashMap<PanelId, ScalarMotion>,
}

#[derive(Default)]
pub(super) struct ReorderFrame {
    pub raised: Option<(PanelId, RectDip)>,
    pub elevation: f32,
    pub playing: bool,
}

impl Reorder {
    pub fn active(&self) -> bool {
        self.raised.is_some()
    }

    pub fn frame(
        &mut self,
        model: &GroupModel,
        strip: &mut TabStrip<'_>,
        width: f32,
        lift: Option<Lift>,
        now: Instant,
        animate: bool,
    ) -> ReorderFrame {
        if lift.is_none() && !self.active() {
            return ReorderFrame::default();
        }
        let same_tabs = self.positions.len() == strip.tabs.len()
            && strip.tabs.iter().all(|(id, _)| self.positions.contains_key(id));
        if !same_tabs || lift.is_some_and(|l| self.raised != Some(l.tab)) {
            *self = Self::default();
            let Some(lift) = lift.filter(|l| strip.tabs.iter().any(|(id, _)| *id == l.tab)) else {
                return ReorderFrame::default();
            };
            self.raised = Some(lift.tab);
            self.positions.extend(
                strip.tabs.iter().zip(&strip.bounds)
                    .map(|((id, _), r)| (*id, ScalarMotion::settled(r.x))),
            );
        }
        let (elevation, mut playing) = self.elevation.retarget(
            if lift.is_some() { 1.0 } else { 0.0 },
            now,
            animate,
            LIFT_DURATION,
        );
        if let Some(lift) = lift {
            lift.arrange(model, strip, width, elevation);
        }
        let mut raised = None;
        for ((id, _), rect) in strip.tabs.iter().zip(&mut strip.bounds) {
            let floating = self.raised == Some(*id);
            let motion = self.positions.get_mut(id).unwrap();
            // Never ease the pointer itself. After release, settle the dragged
            // tab into the chosen gap, even if the user released very early.
            let follow = floating && lift.is_some();
            let (x, moving) = motion.retarget(rect.x, now, animate && !follow, REORDER_DURATION);
            rect.x = x;
            playing |= moving;
            if floating {
                if !follow {
                    rect.y -= Lift::RISE * elevation;
                }
                raised = Some((*id, *rect));
            }
        }
        if lift.is_none() && !playing {
            *self = Self::default();
            return ReorderFrame::default();
        }
        ReorderFrame { raised, elevation, playing }
    }
}

fn rgb(hex: u32) -> ColorF {
    let [r, g, b] = Palette::unpack_rgb(hex);
    ColorF::new(r, g, b, 1.0)
}

pub(super) struct TabListChrome {
    indicator: ColorF,
    indicator_hover: ColorF,
    ink: f32,
    secondary_alpha: f32,
    hover_text_alpha: f32,
    hover_fill_alpha: f32,
    hover_indicator_alpha: f32,
}

impl TabListChrome {
    pub fn new(contrast: &PanelContrast, controls: &Palette) -> Self {
        let dark = contrast.light_text;
        Self {
            indicator: rgb(controls.accent),
            indicator_hover: rgb(controls.primary_hover),
            ink: contrast.ink(),
            // Fluent 2 TextFillColorSecondary / SubtleFillColorSecondary tokens.
            secondary_alpha: if dark { 0.72 } else { 0.62 },
            hover_text_alpha: if dark { 0.90 } else { 0.86 },
            hover_fill_alpha: if dark { 0.0605 } else { 0.0373 },
            hover_indicator_alpha: if dark { 0.26 } else { 0.20 },
        }
    }

    pub fn text(&self, selected: f32, hover: f32) -> ColorF {
        let s = selected.clamp(0.0, 1.0);
        let h = hover.clamp(0.0, 1.0) * (1.0 - s);
        let rest = self.secondary_alpha + (self.hover_text_alpha - self.secondary_alpha) * h;
        let alpha = rest + (1.0 - rest) * s;
        ColorF::new(self.ink, self.ink, self.ink, alpha)
    }

    pub fn hover_fill(&self, hover: f32) -> Option<ColorF> {
        let h = hover.clamp(0.0, 1.0);
        (h > 0.001).then(|| ColorF::new(self.ink, self.ink, self.ink, self.hover_fill_alpha * h))
    }

    pub fn hover_indicator(&self, hover: f32) -> Option<ColorF> {
        let h = hover.clamp(0.0, 1.0);
        (h > 0.001)
            .then(|| ColorF::new(self.ink, self.ink, self.ink, self.hover_indicator_alpha * h))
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
    // Preserve at least a circular dot on compressed left-aligned tabs.
    let inset = INDICATOR_INSET.min((bounds.width - INDICATOR_HEIGHT).max(0.0) * 0.5);
    (bounds.x + inset, bounds.x + bounds.width - inset)
}

pub(super) fn paint_indicator(
    target: &DrawPass<'_>,
    left: f32,
    bottom: f32,
    right: f32,
    scale: f32,
    opacity: f32,
    color: ColorF,
) -> Result<()> {
    let width = right - left;
    if width <= 0.0 || opacity <= 0.0 {
        return Ok(());
    }
    let snap = |v: f32| (v * scale).round() / scale;
    let snapped_bottom = snap(bottom);
    let top = snap(bottom - INDICATOR_HEIGHT);
    let height = (snapped_bottom - top).max(1.0 / scale);
    let brush = canvas_result(target.cached_solid_brush(ColorF::new(
        color.r,
        color.g,
        color.b,
        color.a * opacity,
    )))?;
    let rect = Rect::from_xywh(left, top, width, height);
    let radius = (height * 0.5).min(width * 0.5);
    target.fill_rounded_rect(&RoundedRect::uniform(rect, radius), &*brush);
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
        let lead = INDICATOR_LEAD.sample(t);
        let trail = INDICATOR_TRAIL.sample(t);
        let from_center = (self.from.0 + self.from.1) * 0.5;
        let target_center = (self.target.0 + self.target.1) * 0.5;
        let (left_t, right_t) = if target_center > from_center + 0.25 {
            (trail, lead)
        } else if target_center < from_center - 0.25 {
            (lead, trail)
        } else {
            (lead, lead)
        };
        let span = (
            self.from.0 + (self.target.0 - self.from.0) * left_t,
            self.from.1 + (self.target.1 - self.from.1) * right_t,
        );
        (span, true)
    }
}

fn decelerate_max(t: f32) -> f32 {
    INDICATOR_LEAD.sample(t)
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
    ) -> Option<(f32, f32, f32)> {
        let previous = self.last.replace(active);
        if !animate {
            self.started = None;
            return None;
        }
        if previous != Some(active) {
            self.started = previous.filter(|_| tabs.len() > 1).map(|from| {
                let index = |id| tabs.iter().position(|(tab, _)| *tab == id);
                let direction = match (index(from), index(active)) {
                    (Some(from), Some(to)) => (to as f32 - from as f32).signum(),
                    _ => 0.0,
                };
                (now, direction)
            });
        }
        let (started, direction) = self.started?;
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= PAGE_ENTER {
            self.started = None;
            return None;
        }
        let inv = 1.0 - elapsed.as_secs_f32() / PAGE_ENTER.as_secs_f32();
        let eased = 1.0 - inv * inv * inv;
        let dx = PAGE_SHIFT * direction * (1.0 - eased);
        let dy = if direction == 0.0 { 6.0 * (1.0 - eased) } else { 0.0 };
        Some((dx, dy, 0.35 + 0.65 * eased))
    }
}

#[derive(Default)]
pub(super) struct ScrollMotion {
    from: f32,
    target: f32,
    started: Option<Instant>,
}

impl ScrollMotion {
    pub fn sample(&mut self, target: f32, now: Instant, animate: bool) -> (f32, bool) {
        if !animate {
            self.from = target;
            self.target = target;
            self.started = None;
            return (target, false);
        }
        let elapsed = self.started
            .map(|started| now.saturating_duration_since(started))
            .filter(|&elapsed| elapsed < SCROLL_DURATION);
        let current = elapsed.map_or(self.target, |time| {
            let t = time.as_secs_f32() / SCROLL_DURATION.as_secs_f32();
            self.from + (self.target - self.from) * decelerate_max(t)
        });
        if (target - self.target).abs() > 0.0001 {
            self.from = current;
            self.target = target;
            self.started = Some(now);
        } else if elapsed.is_none() {
            self.started = None;
            return (target, false);
        }
        (current, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_retarget_without_jumps_and_finish_after_early_release() {
        use crate::pane::{tabs::visible_strip, tests::test_model};
        let _sta = crate::pane::test_support::apartment();
        let mut model = test_model("A");
        let [a, b, c] = [1, 2, 3].map(PanelId::new);
        model.tabs = vec![(a, "A".into()), (b, "B".into()), (c, "C".into())];
        let width = 420.0;
        let mut motion = Reorder::default();
        let start = Instant::now();
        let mut tick = |model: &GroupModel, lift, ms, animate| {
            let mut strip = visible_strip(model, width, false);
            let frame = motion.frame(model, &mut strip, width, lift, start + Duration::from_millis(ms), animate);
            (strip.bounds, frame.playing)
        };
        let (rest, _) = tick(&model, None, 0, true);
        let right = Some(Lift::new(a, 2, 60.0));
        let (first, moving) = tick(&model, right, 10, true);
        assert!(moving);
        assert_eq!(first[0].x, rest[0].x + 60.0);
        assert_eq!(first[1].x, rest[1].x);
        let (mid, moving) = tick(&model, right, 50, true);
        assert!(moving && mid[1].x > rest[0].x && mid[1].x < rest[1].x);
        let back = Some(Lift::new(a, 1, 15.0));
        let (reversed, _) = tick(&model, back, 50, true);
        assert_eq!(reversed[1].x, mid[1].x);
        assert_eq!(reversed[0].x, rest[0].x + 15.0);
        let (returning, _) = tick(&model, back, 90, true);
        assert!(returning[1].x > reversed[1].x);
        let (last, _) = tick(&model, right, 110, true);
        model.tabs.swap(0, 1);
        let (released, moving) = tick(&model, None, 110, true);
        assert!(moving);
        assert_eq!(released[0].x, last[1].x);
        assert_eq!(released[1].x, last[0].x);
        assert_eq!(tick(&model, None, 300, true), (rest.clone(), false));
        let (instant, moving) = tick(&model, Some(Lift::new(b, 2, 60.0)), 400, false);
        assert!(!moving);
        assert!((instant[1].x - rest[0].x).abs() < 0.01);
        assert_eq!(tick(&model, None, 410, false), (rest, false));
    }

    #[test]
    fn scroll_motion_slides_to_target_and_resets_when_disabled() {
        let start = Instant::now();
        let mut motion = ScrollMotion::default();
        assert_eq!(motion.sample(0.0, start, false), (0.0, false));
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(motion.sample(2.0, at(10), true), (0.0, true));
        let mid = motion.sample(2.0, at(130), true);
        assert!(mid.1 && mid.0 > 0.0 && mid.0 < 2.0);
        assert_eq!(motion.sample(2.0, at(260), true), (2.0, false));
        let (snapped, playing) = motion.sample(5.0, at(270), false);
        assert_eq!((snapped, playing), (5.0, false));
        assert_eq!(motion.sample(5.0, at(280), false), (5.0, false));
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
        // Elastic Fluent 2 slide stretches wider than either endpoint mid-flight.
        assert!(midway.1 - midway.0 > 80.0);

        let (span, playing) = slide.sample(Some((110.0, 190.0)), start + SLIDE, true);
        assert_eq!(span, Some((110.0, 190.0)));
        assert!(!playing);
        assert!(!slide.sample(Some((110.0, 190.0)), start + SLIDE * 2, true).1);

        // Reversing leftward stretches the left edge ahead of the right edge.
        let (_, playing) = slide.sample(Some((10.0, 50.0)), start + SLIDE * 2, true);
        assert!(playing);
        let back = slide.sample(Some((10.0, 50.0)), start + SLIDE * 2 + SLIDE / 2, true).0.unwrap();
        assert!(back.0 > 10.0 && back.0 < 110.0);
        assert!(back.1 > 50.0 && back.1 < 190.0);
        assert!(back.1 - back.0 > 80.0);
    }

    #[test]
    fn tab_list_chrome_follows_control_palette_accent_and_hover_tokens() {
        for dark in [false, true] {
            let contrast = PanelContrast { light_text: dark, scrim: 0.0 };
            let mut palette = Palette::for_theme(dark);
            palette.accent = 0x12_34_56;
            palette.primary_hover = 0x65_43_21;
            let chrome = TabListChrome::new(&contrast, &palette);
            let rest = chrome.indicator(0.0);
            let hover = chrome.indicator(1.0);
            assert!((rest.r - 0x12 as f32 / 255.0).abs() < 0.002);
            assert!((rest.g - 0x34 as f32 / 255.0).abs() < 0.002);
            assert!((rest.b - 0x56 as f32 / 255.0).abs() < 0.002);
            assert!((hover.r - 0x65 as f32 / 255.0).abs() < 0.002);
            assert!(chrome.text(1.0, 0.0).a > chrome.text(0.0, 1.0).a);
            assert!(chrome.text(0.0, 1.0).a > chrome.text(0.0, 0.0).a);
            assert!(chrome.hover_fill(0.0).is_none() && chrome.hover_fill(1.0).is_some());
            assert!(chrome.hover_indicator(0.0).is_none() && chrome.hover_indicator(1.0).is_some());
        }
    }

    #[test]
    fn page_enter_slides_from_the_tab_direction_and_settles() {
        use luciddesk_core::PanelId;
        let tabs = [(PanelId::new(1), "A".to_owned()), (PanelId::new(2), "B".to_owned()), (PanelId::new(3), "C".to_owned())];
        let start = Instant::now();
        let mut enter = PageEnter::default();
        assert_eq!(enter.sample(start, true, PanelId::new(1), &tabs), None);

        let (dx, _, alpha) = enter.sample(start, true, PanelId::new(3), &tabs).unwrap();
        assert!(dx > 15.0 && alpha < 0.4);

        let (dx, _, alpha) = enter.sample(start + PAGE_ENTER / 2, true, PanelId::new(3), &tabs).unwrap();
        assert!(dx > 0.0 && dx < 2.5 && alpha > 0.9);

        assert_eq!(enter.sample(start + PAGE_ENTER, true, PanelId::new(3), &tabs), None);

        let (dx, dy, _) = enter.sample(start + PAGE_ENTER, true, PanelId::new(2), &tabs).unwrap();
        assert!(dx < -15.0 && dy == 0.0);
        assert_eq!(enter.sample(start + PAGE_ENTER * 2, false, PanelId::new(2), &tabs), None);
    }
}
