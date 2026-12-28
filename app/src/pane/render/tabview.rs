//! Fluent 2 tab indicators and page transitions.

use super::super::animation::CubicBezier;
use super::super::canvas::DrawPass;
use super::super::theme::{self, PanelContrast};
use super::{ColorF, Rect, Result, RoundedRect};
use crate::pane::{
    GroupModel,
    tabs::{TabStrip, drag::Lift},
};
use luciddesk_core::{Backdrop, PanelId, RectDip};
use luciddesk_window::control_style::ElevationGradient;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const MAX_TAB_RADIUS: f32 = 12.0;
const INDICATOR_HEIGHT: f32 = 2.5;
const INDICATOR_WIDTH: f32 = 28.0;
const ACRYLIC_INDICATOR_WIDTH: f32 = 26.0;
const GLASS_INDICATOR_WIDTH: f32 = 22.0;
const SLIDE: Duration = Duration::from_millis(280);
static INDICATOR_LEAD: CubicBezier = CubicBezier::new(0.1, 0.9, 0.2, 1.0);
static INDICATOR_TRAIL: CubicBezier = CubicBezier::new(0.75, 0.0, 0.45, 1.0);

const SCROLL_DURATION: Duration = Duration::from_millis(240);
const LIFT_DURATION: Duration = Duration::from_millis(140);
const REORDER_DURATION: Duration = Duration::from_millis(180);
const SETTLE_DURATION: Duration = Duration::from_millis(180);

/// Zero-allocation scalar transition using Fluent 2's decelerating Bezier curve.
#[derive(Default)]
struct BezierMotion {
    from: f32,
    target: f32,
    started: Option<Instant>,
    duration: Duration,
}

impl BezierMotion {
    fn settled(value: f32) -> Self {
        Self {
            from: value,
            target: value,
            started: None,
            duration: Duration::ZERO,
        }
    }

    fn retarget(
        &mut self,
        target: f32,
        now: Instant,
        animate: bool,
        duration: Duration,
    ) -> (f32, bool) {
        if !animate {
            self.started = None;
            self.target = target;
            return (target, false);
        }
        let (value, playing) = self.sample(now);
        if self.target != target {
            self.from = value;
            self.target = target;
            self.duration = duration;
            self.started = (value != target).then_some(now);
            (value, self.started.is_some())
        } else {
            if !playing {
                self.started = None;
            }
            (value, playing)
        }
    }

    fn sample(&self, now: Instant) -> (f32, bool) {
        let Some(started) = self.started else {
            return (self.target, false);
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= self.duration || self.duration.is_zero() {
            return (self.target, false);
        }
        let t = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        let eased = INDICATOR_LEAD.sample(t);
        (self.from + (self.target - self.from) * eased, true)
    }
}

/// Retain positions by identity through the index change on mouse-up.
/// Reversing direction retargets each neighbor from its current position.
#[derive(Default)]
pub(super) struct Reorder {
    raised: Option<PanelId>,
    elevation: BezierMotion,
    positions: HashMap<PanelId, BezierMotion>,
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
                    .map(|((id, _), r)| (*id, BezierMotion::settled(r.x))),
            );
        }
        // Synchronize the vertical touch-down with the horizontal glide on release
        // so the released tab lands in one continuous diagonal arc.
        let elevation_duration = if lift.is_some() { LIFT_DURATION } else { SETTLE_DURATION };
        let (elevation, mut playing) = self.elevation.retarget(
            if lift.is_some() { 1.0 } else { 0.0 },
            now,
            animate,
            elevation_duration,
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
            let duration = if floating { SETTLE_DURATION } else { REORDER_DURATION };
            let (x, moving) = motion.retarget(rect.x, now, animate && !follow, duration);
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

/// Both tab styles share a neutral text hierarchy. The surface and 1px rim
/// follow the effective material, theme polarity and strength, while labels
/// and the selection mark follow text contrast.
pub(super) struct TabChrome {
    pub buttons: bool,
    pub glass: bool,
    pub radius: f32,
    dark_surface: bool,
    indicator_width: f32,
    material: theme::MaterialChrome,
    ink: f32,
    text: [f32; 3],
    indicator_alpha: f32,
}

fn scale_gradient(gradient: ElevationGradient, scale: f32) -> ElevationGradient {
    let apply = |mut stop: [f32; 4]| {
        stop[3] = (stop[3] * scale).clamp(0.0, 1.0);
        stop
    };
    ElevationGradient {
        top: apply(gradient.top),
        mid: apply(gradient.mid),
        bottom: apply(gradient.bottom),
        stop: gradient.stop,
    }
}

/// Unified tab corner radius linked smoothly to the panel's outer corner radius:
/// - `0 DIP` (square) -> `0 DIP`
/// - `4 DIP` (Win11 Small) -> `3 DIP`
/// - `6 DIP` (custom default) -> `5 DIP`
/// - `8 DIP` (Win11 Round) -> `6 DIP`
/// - `16 DIP` -> `10 DIP` (concentric with 6 DIP header inset)
/// - `20..=24 DIP` -> `12 DIP` (full capsule for 24 DIP tab height)
pub(super) fn tab_radius(panel_radius: f32) -> f32 {
    let r = panel_radius.max(0.0);
    if r <= 4.0 {
        r * 0.75
    } else if r <= 6.0 {
        3.0 + (r - 4.0)
    } else {
        (5.0 + (r - 6.0) * 0.5).min(MAX_TAB_RADIUS)
    }
}

impl TabChrome {
    pub fn new(
        contrast: &PanelContrast,
        backdrop: Backdrop,
        dark: bool,
        buttons: bool,
        panel_radius: f32,
    ) -> Self {
        let base = backdrop.base();
        let glass = base == Backdrop::LiquidGlass;
        let radius = tab_radius(panel_radius);
        let indicator_width = match base {
            Backdrop::LiquidGlass => GLASS_INDICATOR_WIDTH,
            Backdrop::Acrylic => ACRYLIC_INDICATOR_WIDTH,
            _ => INDICATOR_WIDTH,
        };
        let density = match backdrop {
            Backdrop::Solid { opacity, .. } | Backdrop::Translucent { opacity } => {
                opacity.clamp(0.0, 1.0)
            }
            Backdrop::MicaAlt => 1.0,
            _ => f32::from(backdrop.strength().unwrap_or(50)) / 100.0,
        };
        let transparency = 1.0 - density;
        // Transparent or low-strength backdrops let wallpaper detail through;
        // lift inactive captions and the thin underline so active state stays
        // unmistakable, then relax on denser frosted or opaque surfaces.
        let text = if glass {
            [0.82 - 0.06 * density, 0.92 - 0.02 * density, 1.0]
        } else if contrast.light_text {
            let rest = (0.72 + 0.06 * transparency)
                - if !buttons && density >= 0.5 { 0.02 } else { 0.0 };
            [
                rest,
                0.89 + 0.02 * transparency,
                if density < 0.4 { 1.0 } else { 0.98 },
            ]
        } else {
            let rest = theme::DARK_INK_HINT_ALPHA + 0.06 * transparency;
            [
                rest,
                0.84 + 0.03 * transparency,
                if buttons { 0.94 } else { 0.96 },
            ]
        };
        let indicator_alpha = match base {
            Backdrop::LiquidGlass => 0.94 - 0.08 * density,
            Backdrop::Acrylic => {
                if contrast.light_text {
                    0.92 - 0.08 * density
                } else {
                    0.84 - 0.10 * density
                }
            }
            Backdrop::Mica => {
                if contrast.light_text {
                    0.90 - 0.06 * density
                } else {
                    0.82 - 0.10 * density
                }
            }
            Backdrop::MicaAlt => if contrast.light_text { 0.90 } else { 0.80 },
            _ => {
                if contrast.light_text {
                    0.90 - 0.04 * density
                } else {
                    0.84 - 0.08 * density
                }
            }
        };
        let effective_dark = theme::effective_tab_dark(backdrop, dark, contrast.light_text);
        Self {
            buttons,
            glass,
            radius,
            dark_surface: effective_dark,
            indicator_width,
            material: theme::tab_material_chrome(backdrop, dark, contrast.light_text),
            ink: contrast.ink(),
            text,
            indicator_alpha,
        }
    }

    pub fn text_alpha(&self, selected: f32, hover: f32) -> f32 {
        let [rest, over, active] = self.text;
        let base = rest + (over - rest) * hover;
        base + (active - base) * selected
    }

    /// Bring a picked-up inactive tab title cleanly into focus while dragging.
    pub fn text_alpha_lifted(&self, selected: f32, hover: f32, lift: f32) -> f32 {
        let base = self.text_alpha(selected, hover);
        (base + (1.0 - base) * 0.65 * lift.clamp(0.0, 1.0)).min(1.0)
    }

    pub fn indicator(&self, hover: f32) -> ColorF {
        ColorF::new(
            self.ink,
            self.ink,
            self.ink,
            (self.indicator_alpha + 0.08 * hover).min(0.99),
        )
    }

    pub fn indicator_span(&self, bounds: RectDip) -> (f32, f32) {
        indicator_span_with_max(bounds, self.indicator_width)
    }

    pub fn fill(&self, selected: f32, hover: f32, lift: f32) -> ColorF {
        let mut tint = self.material.tab_active;
        let lift = lift.clamp(0.0, 1.0);
        let rest = self.material.tab_hover.a * hover;
        if self.buttons {
            let active = tint.a * (1.0 + 0.08 * hover);
            let base = rest + (active - rest) * selected;
            let lifted = if tint.a > 0.3 {
                (tint.a + 0.08).min(0.92)
            } else {
                (tint.a * 1.32).min(0.26)
            };
            tint.a = (base + (lifted - base).max(0.0) * lift).min(0.92);
        } else {
            // In Tab style a long-pressed tab detaches into a crisp translucent
            // chip, then dissolves seamlessly back into the flat underline strip.
            let chip = if tint.a > 0.3 {
                tint.a * 0.72
            } else if self.glass {
                tint.a * 0.92
            } else {
                tint.a * 0.88
            };
            tint.a = (rest + (chip - rest).max(0.0) * lift).min(0.92);
        }
        tint
    }

    /// Hover-independent 1px neutral rim for active button tabs and lifted tabs
    /// in both styles, so hover animations never allocate or churn gradients.
    pub fn border(&self, selected: f32, lift: f32, fade: f32) -> Option<ElevationGradient> {
        if fade <= 0.001 {
            return None;
        }
        let lift = lift.clamp(0.0, 1.0);
        let presence = if self.buttons {
            selected.max(lift * 0.85)
        } else {
            lift * 0.90
        };
        if presence <= 0.01 {
            return None;
        }
        let scale = (presence * (1.0 + 0.18 * lift) * fade).clamp(0.0, 1.0);
        Some(scale_gradient(self.material.tab_border, scale))
    }

    /// Two-layer neutral contact shadow alphas `(tight, ambient)` drawn strictly
    /// beneath the lifted pill's lower lip so translucent glass/mica stays clear.
    pub fn lift_shadow(&self, lift: f32) -> Option<(f32, f32)> {
        let lift = lift.clamp(0.0, 1.0);
        if lift <= 0.01 {
            return None;
        }
        let (tight, ambient) = match (self.glass, self.dark_surface) {
            (true, true) => (0.14, 0.065),
            (true, false) => (0.095, 0.045),
            (false, true) => (0.15, 0.070),
            (false, false) => (0.085, 0.040),
        };
        Some((tight * lift, ambient * lift))
    }

    pub fn preview_fill(&self, active: bool, incoming: bool) -> ColorF {
        if active || !self.buttons {
            self.fill(f32::from(active), f32::from(incoming), 0.0)
        } else if incoming {
            self.material.tab_incoming
        } else {
            self.material.tab_inactive
        }
    }

    pub fn preview_border(&self, active: bool, incoming: bool) -> Option<ElevationGradient> {
        if !self.buttons {
            return None;
        }
        if active {
            Some(self.material.tab_border)
        } else if incoming {
            Some(scale_gradient(self.material.tab_border, 0.72))
        } else {
            None
        }
    }

    // Only inset the paint. Keep the full header target for text, clicks and dragging.
    pub fn surface_bounds(&self, bounds: RectDip) -> RectDip {
        let top = if self.buttons { 2.0 } else { 1.0 };
        RectDip { y: bounds.y + top, height: bounds.height - top - 2.0, ..bounds }
    }
}

fn indicator_span_with_max(bounds: RectDip, maximum: f32) -> (f32, f32) {
    let width = (bounds.width - 12.0)
        .clamp(INDICATOR_HEIGHT, maximum)
        .min(bounds.width);
    let center = bounds.x + bounds.width * 0.5;
    (center - width * 0.5, center + width * 0.5)
}

#[cfg(test)]
pub(super) fn indicator_span(bounds: RectDip, glass: bool) -> (f32, f32) {
    indicator_span_with_max(
        bounds,
        if glass { GLASS_INDICATOR_WIDTH } else { INDICATOR_WIDTH },
    )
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
    let brush = target.cached_solid_brush(color)?;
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
            self.from + (self.target - self.from) * INDICATOR_LEAD.sample(t)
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
        let bounds = RectDip { x: 6.0, y: 6.0, width: 72.0, height: 28.0 };
        for dark in [false, true] {
            let contrast = PanelContrast { light_text: dark, scrim: 0.0 };
            for buttons in [false, true] {
                let acrylic = TabChrome::new(&contrast, Backdrop::Acrylic, dark, buttons, 8.0);
                let mut prev_indicator = None;
                for strength in [0, 50, 100] {
                    let glass = Backdrop::LiquidGlass.with_strength(strength);
                    let chrome = TabChrome::new(&contrast, glass, dark, buttons, 8.0);
                    assert_eq!(chrome.surface_bounds(bounds), acrylic.surface_bounds(bounds));
                    assert_eq!(chrome.radius, acrylic.radius);
                    let idle = chrome.fill(0.0, 0.0, 0.0).a;
                    let hover = chrome.fill(0.0, 1.0, 0.0).a;
                    let active = chrome.fill(1.0, 0.0, 0.0).a;
                    let lift = chrome.fill(1.0, 1.0, 1.0).a;
                    assert_eq!(idle, 0.0);
                    assert!(hover > idle && lift > hover && lift < 0.35);
                    let indicator = chrome.indicator(0.0).a;
                    if let Some(prev) = prev_indicator {
                        assert!(indicator <= prev, "clearer glass should keep a crisper underline");
                    }
                    prev_indicator = Some(indicator);
                    if buttons {
                        assert!(active > hover && lift > active);
                        assert_eq!(chrome.preview_fill(true, false).a, active);
                        let incoming = chrome.preview_fill(false, true).a;
                        assert!(hover < incoming && incoming < active);
                        assert!(chrome.preview_fill(false, false).a < hover);
                        assert!(chrome.border(1.0, 0.0, 1.0).is_some());
                        assert!(chrome.border(0.0, 0.0, 1.0).is_none());
                        assert!(chrome.preview_border(true, false).is_some());
                        assert!(chrome.preview_border(false, true).is_some());
                        assert!(chrome.preview_border(false, false).is_none());
                    } else {
                        assert_eq!(active, 0.0);
                        assert!(chrome.border(1.0, 0.0, 1.0).is_none());
                        assert!(chrome.border(0.0, 1.0, 1.0).is_some());
                        assert!(chrome.fill(0.0, 1.0, 1.0).a > hover);
                    }
                    assert!(chrome.lift_shadow(0.0).is_none());
                    let (tight, ambient) = chrome.lift_shadow(1.0).unwrap();
                    assert!(tight > ambient && ambient > 0.0 && tight < 0.2);
                    assert!(chrome.text_alpha_lifted(0.0, 0.0, 1.0) > chrome.text_alpha(0.0, 0.0));
                }
            }
        }
    }

    #[test]
    fn release_synchronizes_horizontal_glide_and_vertical_touchdown() {
        use crate::pane::{tabs::visible_strip, tests::test_model};
        let _sta = crate::pane::test_support::apartment();
        let mut model = test_model("A");
        let [a, b, c] = [1, 2, 3].map(PanelId::new);
        model.tabs = vec![(a, "A".into()), (b, "B".into()), (c, "C".into())];
        let width = 420.0;
        let mut motion = Reorder::default();
        let start = Instant::now();
        let mut tick = |lift, ms| {
            let mut strip = visible_strip(&model, width, false);
            motion.frame(&model, &mut strip, width, lift, start + Duration::from_millis(ms), true)
        };
        tick(Some(Lift::new(a, 1, 0.0)), 0);
        let lifted = tick(Some(Lift::new(a, 2, 70.0)), 160);
        assert!((lifted.elevation - 1.0).abs() < 1e-4);
        // Release starts both horizontal glide and vertical touchdown at t=160ms.
        let released = tick(None, 160);
        assert!(released.playing && (released.elevation - 1.0).abs() < 1e-4);
        // Mid-flight: both elevation and x are smoothly descending together.
        let mid = tick(None, 240);
        assert!(mid.playing && mid.elevation > 0.01 && mid.elevation < 0.99);
        // Near completion (150ms / 180ms): elevation has not dropped prematurely to 0.
        let late = tick(None, 310);
        assert!(late.playing && late.elevation > 0.0);
        // Once settle duration (180ms) elapses, both settle together.
        let done = tick(None, 350);
        assert!(!done.playing && done.raised.is_none());
    }

    #[test]
    fn tab_radius_links_smoothly_to_outer_panel_radius_across_all_materials() {
        assert_eq!(tab_radius(0.0), 0.0);
        assert_eq!(tab_radius(4.0), 3.0);
        assert_eq!(tab_radius(6.0), 5.0);
        assert_eq!(tab_radius(8.0), 6.0);
        assert_eq!(tab_radius(16.0), 10.0);
        assert_eq!(tab_radius(20.0), MAX_TAB_RADIUS);
        assert_eq!(tab_radius(24.0), MAX_TAB_RADIUS);
        let mut prev = -1.0_f32;
        for outer in 0..=24 {
            let r = tab_radius(outer as f32);
            assert!(r >= prev && r <= outer as f32 && r <= MAX_TAB_RADIUS);
            prev = r;
        }
        let contrast = PanelContrast { light_text: true, scrim: 0.0 };
        for outer in [0.0, 4.0, 6.0, 8.0, 16.0, 24.0] {
            let expected = tab_radius(outer);
            for material in [
                Backdrop::Mica,
                Backdrop::MicaAlt,
                Backdrop::Acrylic,
                Backdrop::LiquidGlass,
                Backdrop::solid_default(true),
            ] {
                for buttons in [false, true] {
                    let chrome = TabChrome::new(&contrast, material, true, buttons, outer);
                    assert_eq!(chrome.radius, expected);
                }
            }
        }
    }

    #[test]
    fn tab_styles_adapt_indicator_and_text_clarity_to_material_and_strength() {
        let bounds = RectDip { x: 0.0, y: 6.0, width: 80.0, height: 28.0 };
        for dark in [false, true] {
            let contrast = PanelContrast { light_text: dark, scrim: 0.0 };
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::LiquidGlass] {
                let clear = TabChrome::new(&contrast, material.with_strength(0), dark, false, 8.0);
                let dense = TabChrome::new(&contrast, material.with_strength(100), dark, false, 8.0);
                assert!(clear.indicator(0.0).a > dense.indicator(0.0).a);
                assert!(clear.text_alpha(0.0, 0.0) > dense.text_alpha(0.0, 0.0));
                assert!(clear.fill(0.0, 1.0, 0.0).a < dense.fill(0.0, 1.0, 0.0).a);
            }
            let mica = TabChrome::new(&contrast, Backdrop::Mica, dark, false, 8.0);
            let acrylic = TabChrome::new(&contrast, Backdrop::Acrylic, dark, false, 8.0);
            let glass = TabChrome::new(&contrast, Backdrop::LiquidGlass, dark, false, 8.0);
            let span_w = |c: &TabChrome| {
                let (l, r) = c.indicator_span(bounds);
                r - l
            };
            assert!(span_w(&glass) < span_w(&acrylic) && span_w(&acrylic) < span_w(&mica));
        }
    }

    #[test]
    fn indicator_curve_is_decelerating_and_reaches_both_ends() {
        assert!(INDICATOR_LEAD.sample(0.0).abs() < 0.001);
        assert!((INDICATOR_LEAD.sample(1.0) - 1.0).abs() < 0.001);
        assert!(INDICATOR_LEAD.sample(0.25) > 0.55);
        assert!(INDICATOR_LEAD.sample(0.25) <= INDICATOR_LEAD.sample(0.5));
        assert!(INDICATOR_LEAD.sample(0.5) <= INDICATOR_LEAD.sample(0.75));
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
                let chrome = TabChrome::new(&contrast, luciddesk_core::Backdrop::Mica, dark, buttons, 8.0);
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

    #[test]
    fn adaptive_text_flip_aligns_transmissive_tab_chrome_without_affecting_opaque_surfaces() {
        use luciddesk_core::Backdrop;
        // Light low-strength Acrylic over a dark wallpaper flips contrast.light_text = true;
        // tab pill fill must flip to luminous light instead of staying invisible dark ink.
        let flipped_light = PanelContrast { light_text: true, scrim: 0.0 };
        let light_acrylic_over_dark = TabChrome::new(
            &flipped_light,
            Backdrop::Acrylic.with_strength(10),
            false,
            true,
            8.0,
        );
        assert!(light_acrylic_over_dark.dark_surface);
        assert!(light_acrylic_over_dark.fill(1.0, 0.0, 0.0).r > 0.8);

        // Dark low-strength Acrylic over a white wallpaper flips contrast.light_text = false;
        // tab pill fill must flip to dark ink instead of staying invisible white.
        let flipped_dark = PanelContrast { light_text: false, scrim: 0.0 };
        let dark_acrylic_over_white = TabChrome::new(
            &flipped_dark,
            Backdrop::Acrylic.with_strength(10),
            true,
            true,
            8.0,
        );
        assert!(!dark_acrylic_over_white.dark_surface);
        assert!(dark_acrylic_over_white.fill(1.0, 0.0, 0.0).r < 0.2);

        // Opaque Light MicaAlt and opaque Light Solid keep their own surface polarity.
        let light_mica_alt = TabChrome::new(&flipped_light, Backdrop::MicaAlt, false, true, 8.0);
        assert!(!light_mica_alt.dark_surface);
        let opaque_white_solid = TabChrome::new(
            &flipped_light,
            Backdrop::Solid { color: 0x00f5_f6f8, opacity: 1.0 },
            false,
            true,
            8.0,
        );
        assert!(!opaque_white_solid.dark_surface);
        // Low-opacity white Solid over dark wallpaper follows adaptive light_text.
        let clear_white_solid = TabChrome::new(
            &flipped_light,
            Backdrop::Solid { color: 0x00f5_f6f8, opacity: 0.15 },
            false,
            true,
            8.0,
        );
        assert!(clear_white_solid.dark_surface);
        assert!(clear_white_solid.fill(1.0, 0.0, 0.0).r > 0.8);
    }
}
