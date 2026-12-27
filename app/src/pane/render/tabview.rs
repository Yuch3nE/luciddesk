//! Fluent 2 tab indicators and page transitions.

use super::super::animation::CubicBezier;
use super::super::canvas::DrawPass;
use super::super::theme::{self, PanelContrast};
use super::{ColorF, Rect, Result, RoundedRect, canvas_result};
use crate::pane::{
    GroupModel,
    tabs::{TabStrip, drag::Lift},
};
use luciddesk_core::{Backdrop, PanelId, RectDip};
use luciddesk_window::control_style::ElevationGradient;
use luciddesk_window::controls::motion::ScalarMotion;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const INDICATOR_HEIGHT: f32 = 2.5;
const INDICATOR_WIDTH: f32 = 28.0;
const GLASS_INDICATOR_WIDTH: f32 = 23.0;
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

/// Both tab styles share a neutral text hierarchy. The surface follows
/// the backdrop, while labels and the selection mark follow text contrast.
pub(super) struct TabChrome {
    pub buttons: bool,
    pub glass: bool,
    pub radius: f32,
    pub material: theme::MaterialChrome,
    ink: f32,
    text: [f32; 3],
    indicator_alpha: f32,
}

impl TabChrome {
    pub fn new(contrast: &PanelContrast, backdrop: Backdrop, dark: bool, buttons: bool) -> Self {
        let glass = backdrop.base() == Backdrop::LiquidGlass;
        Self {
            buttons,
            glass,
            radius: if buttons { 9.0 } else { 6.0 },
            material: theme::material_chrome(backdrop, dark),
            ink: contrast.ink(),
            text: if glass {
                // Adaptive ink can switch polarity independently of the theme.
                [0.78, 0.91, 1.0]
            } else if contrast.light_text {
                [0.73, 0.89, 0.98]
            } else {
                [theme::DARK_INK_HINT_ALPHA, 0.84, 0.93]
            },
            indicator_alpha: if glass { 0.90 } else if contrast.light_text { 0.86 } else { 0.72 },
        }
    }

    pub fn text_alpha(&self, selected: f32, hover: f32) -> f32 {
        let [rest, over, active] = self.text;
        let base = rest + (over - rest) * hover;
        base + (active - base) * selected
    }

    pub fn indicator(&self, hover: f32) -> ColorF {
        ColorF::new(self.ink, self.ink, self.ink, self.indicator_alpha + 0.09 * hover)
    }

    pub fn fill(&self, selected: f32, hover: f32, lift: f32) -> ColorF {
        let mut tint = self.material.tab_active;
        let selected = if self.buttons { selected } else { 0.0 };
        let rest = self.material.tab_hover.a * hover;
        if self.glass {
            tint.a = rest + (tint.a * (1.0 + 0.09 * hover) - rest) * selected + 0.05 * lift;
            return tint;
        }
        tint.a = rest + (tint.a - rest) * selected + 0.034 * lift;
        tint
    }

    pub fn paint_fill(&self, target: &DrawPass<'_>, shape: &RoundedRect, tint: ColorF) -> Result<()> {
        if self.glass {
            // A bright lip and a translucent neutral body keep the wallpaper
            // visible. The lower half still reads against nearly white glass.
            const FROST: ElevationGradient = ElevationGradient {
                top: [0.94, 0.94, 0.94, 1.0],
                mid: [0.69, 0.69, 0.69, 0.82],
                bottom: [0.61, 0.61, 0.61, 0.72],
                stop: 0.28,
            };
            target.fill_linear_gradient_rounded_rect(shape, FROST, false, tint.a);
        } else {
            let brush = canvas_result(target.cached_solid_brush(tint))?;
            target.fill_rounded_rect(shape, &*brush);
        }
        Ok(())
    }

    pub fn border(&self, selected: f32, hover: f32) -> ElevationGradient {
        if self.glass {
            return ElevationGradient {
                top: [1.0, 1.0, 1.0, (0.41 + 0.10 * hover) * selected],
                mid: [1.0, 1.0, 1.0, 0.15 * selected],
                bottom: [0.10, 0.10, 0.10, 0.15 * selected],
                stop: 0.46,
            };
        }
        let tone = self.material.tab_active.r;
        let (top, side, bottom, stop) = if self.material.tab_dark {
            (0.17, 0.095, 0.055, 0.25)
        } else {
            (0.04, 0.065, 0.13, 0.75)
        };
        let edge = |a: f32| [tone, tone, tone, (a + 0.04 * hover) * selected];
        ElevationGradient {
            top: edge(top),
            mid: edge(side),
            bottom: edge(bottom),
            stop,
        }
    }
}

pub(super) fn indicator_span(bounds: RectDip, glass: bool) -> (f32, f32) {
    let maximum = if glass { GLASS_INDICATOR_WIDTH } else { INDICATOR_WIDTH };
    let width = (bounds.width - 12.0)
        .clamp(INDICATOR_HEIGHT, maximum)
        .min(bounds.width);
    let center = bounds.x + bounds.width * 0.5;
    (center - width * 0.5, center + width * 0.5)
}

pub(super) fn indicator_rect(
    left: f32,
    bottom: f32,
    right: f32,
    scale: f32,
) -> Rect {
    let snap = |v: f32| (v * scale).round() / scale;
    let snapped_bottom = snap(bottom);
    let top = snap(bottom - INDICATOR_HEIGHT);
    let height = (snapped_bottom - top).max(1.0 / scale);
    Rect::from_xywh(left, top, right - left, height)
}

pub(super) fn paint_indicator(target: &DrawPass<'_>, rect: Rect, color: ColorF) -> Result<()> {
    let brush = canvas_result(target.cached_solid_brush(color))?;
    let radius = rect.height().min(rect.width()) * 0.5;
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
        for glass in [false, true] {
            for width in [1.0_f32, 2.0, 8.0, 11.5, 12.0, 14.0, 72.0] {
                let bounds = RectDip { x: 20.0, y: 6.0, width, height: 28.0 };
                let (left, right) = indicator_span(bounds, glass);
                assert!(left >= bounds.x && right <= bounds.x + width);
                assert!(right - left >= width.min(INDICATOR_HEIGHT));
                assert_eq!((left + right) * 0.5, bounds.x + width * 0.5);
            }
        }
    }

    #[test]
    fn glass_changes_the_finish_but_keeps_the_shared_tab_geometry() {
        for dark in [false, true] {
            let contrast = PanelContrast { light_text: dark, scrim: 0.0 };
            for buttons in [false, true] {
                let acrylic = TabChrome::new(&contrast, Backdrop::Acrylic, dark, buttons);
                for strength in [0, 50, 100] {
                    let glass = Backdrop::LiquidGlass.with_strength(strength);
                    let chrome = TabChrome::new(&contrast, glass, dark, buttons);
                    assert_eq!(chrome.radius, acrylic.radius);
                    let idle = chrome.fill(0.0, 0.0, 0.0).a;
                    let hover = chrome.fill(0.0, 1.0, 0.0).a;
                    let active = chrome.fill(1.0, 0.0, 0.0).a;
                    let lift = chrome.fill(1.0, 1.0, 1.0).a;
                    assert_eq!(idle, 0.0);
                    assert!(hover > idle && lift > hover && lift < 0.35);
                    if buttons {
                        assert!(active > hover && lift > active);
                    } else {
                        assert_eq!(active, 0.0);
                    }
                }
            }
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
    fn tab_states_keep_a_neutral_hierarchy_on_both_surfaces() {
        for dark in [false, true] {
            for buttons in [false, true] {
                let contrast = PanelContrast { light_text: dark, scrim: 0.0 };
                let chrome = TabChrome::new(&contrast, luciddesk_core::Backdrop::Mica, dark, buttons);
                let rest = chrome.text_alpha(0.0, 0.0);
                let hover = chrome.text_alpha(0.0, 1.0);
                let active = chrome.text_alpha(1.0, 0.0);
                assert!(rest < hover && hover < active);
                assert_eq!(chrome.fill(0.0, 0.0, 0.0).a, 0.0);
                assert_eq!(chrome.fill(1.0, 0.0, 0.0).a > 0.0, buttons);
                for t in [0.0, 0.3, 1.0] {
                    let line = chrome.indicator(t);
                    assert_eq!(line.r, contrast.ink());
                    for c in [line, chrome.fill(t, 1.0, 0.0), chrome.fill(t, 1.0, 1.0)] {
                        assert_eq!([c.r, c.b], [c.g; 2]);
                        assert!((0.0..1.0).contains(&c.a));
                    }
                }
            }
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
