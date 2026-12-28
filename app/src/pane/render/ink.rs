//! Keep only the probes for visible text and header icons. A new wallpaper frame alone is
//! not a reason to repaint the content swap chain.
use super::{Brush, ColorF, RECT, Rect, Redraw, Result, canvas};
use crate::pane::acrylic::refraction::{LabelInk, Sample};
use luciddesk_core::AdaptiveText;
use luciddesk_window::controls::motion::ScalarMotion;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const FADE: Duration = Duration::from_millis(240);
const EDGE_SLIDE: Duration = Duration::from_millis(80);
const SHADOW_FADE: Duration = Duration::from_millis(220);
const SHADOW_RELEASE: Duration = Duration::from_millis(550);
const SHADOW_HOLD: Duration = Duration::from_millis(750);

type GlyphStyle = (f32, Option<f32>, Option<(f32, bool)>);

enum ShadowUpdate {
    None,
    Changed,
    Hold(Instant),
}

// Contrast hysteresis uses the destination, never the intermediate gray.
struct Probe {
    // A luminance probe can be narrower than the layout it colors.
    painted: RECT,
    light: bool,
    // Zero until a secondary label uses the probe. Opaque labels avoid
    // the extra compositing work on every live wallpaper frame.
    min_alpha: f32,
    backing: f32,
    base_alpha: f32,
    tone: f32,
    fade: Option<(Instant, f32)>,
    shadow: f32,
    desired_shadow: f32,
    shadow_hold_until: Option<Instant>,
    shadow_duration: Duration,
    opacity: ScalarMotion,
    split: Option<(f32, bool)>,
    edge: ScalarMotion,
}

impl Probe {
    fn new(
        painted: RECT,
        LabelInk { light, shadow, split, min_alpha, backing }: LabelInk,
        base_alpha: f32,
        from_theme: Option<f32>,
        live_frame: Option<Instant>,
    ) -> Self {
        let tone = if light { 1. } else { 0. };
        Self {
            painted,
            light,
            min_alpha,
            backing,
            base_alpha,
            tone: if split.is_some() { tone } else { from_theme.unwrap_or(tone) },
            fade: None,
            shadow,
            desired_shadow: shadow,
            shadow_hold_until: live_frame.filter(|_| shadow > 0.).map(|now| now + SHADOW_HOLD),
            shadow_duration: SHADOW_FADE,
            opacity: ScalarMotion::settled(shadow),
            split,
            edge: ScalarMotion::settled(split.map_or(0., |s| s.0)),
        }
    }

    fn update_shadow(&mut self, next: f32, live: bool, now: Instant) -> ShadowUpdate {
        self.desired_shadow = next;
        if !live {
            self.shadow_hold_until = None;
            self.shadow_duration = SHADOW_FADE;
            if (next - self.shadow).abs() > 1e-4 {
                self.shadow = next;
                return ShadowUpdate::Changed;
            }
            return ShadowUpdate::None;
        }
        // Live wallpaper asymmetric attack/hold/release with deadband:
        // rise responsively for legibility, hold through brief dark gaps so
        // fast-moving textures never flicker shadows on/off, then release slowly.
        if next > self.shadow {
            let significant = if self.shadow == 0.0 {
                next >= 0.15
            } else {
                next - self.shadow >= 0.10
            };
            if significant {
                self.shadow = next;
                self.shadow_hold_until = Some(now + SHADOW_HOLD);
                self.shadow_duration = SHADOW_FADE;
                return ShadowUpdate::Changed;
            }
            if self.shadow > 0.0 {
                self.shadow_hold_until = Some(now + SHADOW_HOLD);
            }
            return ShadowUpdate::None;
        }
        if self.shadow > 0.0 && next >= self.shadow - 0.05 {
            self.shadow_hold_until = Some(now + SHADOW_HOLD);
            return ShadowUpdate::None;
        }
        if let Some(until) = self.shadow_hold_until
            && now < until
        {
            return ShadowUpdate::Hold(until);
        }
        if next == 0.0 || self.shadow - next >= 0.10 {
            self.shadow = next;
            self.shadow_hold_until = None;
            self.shadow_duration = SHADOW_RELEASE;
            return ShadowUpdate::Changed;
        }
        ShadowUpdate::None
    }

    fn frame(&mut self, now: Option<Instant>) -> f32 {
        let goal = if self.light { 1.0 } else { 0.0 };
        if let Some(now) = now
            && self.tone != goal
        {
            let (start, from) = *self.fade.get_or_insert((now, self.tone));
            let t = now.saturating_duration_since(start).as_secs_f32() / FADE.as_secs_f32();
            if t < 1.0 {
                // C2-continuous smootherstep avoids start/stop jerk during 60 FPS fades.
                let eased = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
                self.tone = from + (goal - from) * eased;
                return self.tone;
            }
        }
        self.fade = None;
        self.tone = goal;
        goal
    }
}

type Area = [i32; 4];

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum ProbeKind {
    Text,
    Icon,
}

// The most time-sensitive change wins when several labels share a paint.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Motion {
    #[default]
    Hold,
    Shadow,
    Tone,
    Edge,
}

impl Motion {
    fn interval(self, busy: bool) -> Duration {
        let ms = match (self, busy) {
            (Self::Edge | Self::Tone, false) => 16,
            (Self::Shadow | Self::Hold, false) => 24,
            (Self::Edge | Self::Tone, true) => 33,
            (Self::Shadow | Self::Hold, true) => 50,
        };
        Duration::from_millis(ms)
    }
}

pub(super) struct Ink {
    sample: Option<Sample>,
    areas: HashMap<(Area, ProbeKind), Probe>,
    previous: HashMap<(Area, ProbeKind), Probe>,
    pub(super) pending: Redraw,
    motion: Motion,
    hold_until: Option<Instant>,
    last_paint: Option<Instant>,
    busy_until: Option<Instant>,
    scale: f32,
    default_tone: f32,
    pub(super) host_contrast: bool,
    pub(super) material: Option<luciddesk_core::Backdrop>,
    pub(super) default_min_alpha: f32,
    adaptive_shadow: bool,
    shadow_scale: f32,
    mode: AdaptiveText,
    panel_bounds: [f32; 4],
    panel_light: Option<bool>,
    frame: Option<Instant>,
    from_theme: Option<f32>,
}

impl Default for Ink {
    fn default() -> Self {
        Self {
            sample: None,
            areas: HashMap::new(),
            previous: HashMap::new(),
            pending: Redraw::Idle,
            motion: Motion::Hold,
            hold_until: None,
            last_paint: None,
            busy_until: None,
            scale: 1.0,
            default_tone: 1.0,
            host_contrast: false,
            material: None,
            default_min_alpha: 0.,
            adaptive_shadow: false,
            shadow_scale: 1.0,
            mode: AdaptiveText::Local,
            panel_bounds: [0.0, 0.0, 1.0, 1.0],
            panel_light: None,
            frame: None,
            from_theme: None,
        }
    }
}

impl Ink {
    pub(super) fn has_sample(&self) -> bool {
        self.sample.is_some()
    }

    pub(super) fn has_live_sample(&self) -> bool {
        self.sample.as_ref().is_some_and(Sample::is_live)
    }

    pub(super) fn panel_light(&self) -> Option<bool> {
        self.panel_light
    }

    pub(super) fn menu_ink(&self, anchor: [f32; 2]) -> Option<(bool, f32)> {
        let sample = self.sample.as_ref()?;
        let [x, y] = anchor;
        let area = [x - 12., y - 8., 24., 16.];
        match self.mode {
            AdaptiveText::Off => None,
            AdaptiveText::Panel => {
                let light = self.panel_light.unwrap_or_else(|| sample.evaluate_panel(self.panel_bounds, None));
                Some((light, sample.evaluate_shadow_for_ink(area, light)))
            }
            AdaptiveText::Local => {
                // Freeze the tone under the invoking item for the whole menu tree.
                let (light, shadow, _) = sample.evaluate(area, None, false);
                Some((light, shadow))
            }
        }
    }

    pub(super) fn queue_busy(&mut self, now: Instant) {
        // The surface owns the actual retry. Ease the following ink-only frames.
        self.busy_until = Some(now + Duration::from_millis(300));
    }

    pub(super) fn delay(&self, now: Instant) -> Duration {
        if !matches!(self.pending, Redraw::Items(_)) {
            return Duration::ZERO;
        }
        if self.motion == Motion::Hold
            && let Some(until) = self.hold_until
        {
            return until.saturating_duration_since(now);
        }
        let Some(last) = self.last_paint else {
            return Duration::ZERO;
        };
        let busy = self.busy_until.is_some_and(|until| now < until);
        self.motion
            .interval(busy)
            .saturating_sub(now.saturating_duration_since(last))
    }

    pub(super) fn set_shadow_scale(&mut self, scale: f32) {
        let scale = scale.clamp(0.0, 1.0);
        if (self.shadow_scale - scale).abs() <= 1e-4 {
            return;
        }
        self.shadow_scale = scale;
        if let Some(sample) = self.sample.clone() {
            self.apply_sample_to_areas(&sample);
        }
    }

    fn evaluate_target(
        sample: &Sample,
        panel_light: Option<bool>,
        bounds: [f32; 4],
        previous: Option<bool>,
        kind: ProbeKind,
        adaptive_shadow: bool,
        shadow_scale: f32,
        dim: bool,
    ) -> LabelInk {
        if let Some(light) = panel_light
            && !dim && (!adaptive_shadow || (!light && kind != ProbeKind::Text))
        {
            return LabelInk { light, ..Default::default() };
        }
        let mut ink = sample.label(bounds, previous, kind == ProbeKind::Text, panel_light, dim);
        if shadow_scale < 0.999 {
            ink.shadow = (ink.shadow * shadow_scale * 20.0).round() / 20.0;
        }
        if !adaptive_shadow {
            ink.backing = 0.;
        }
        ink
    }

    fn apply_sample_to_areas(&mut self, sample: &Sample) -> bool {
        let mut changed = false;
        let prev_panel = self.panel_light;
        self.panel_light = (self.mode == AdaptiveText::Panel)
            .then(|| sample.evaluate_panel(self.panel_bounds, prev_panel));
        if self.panel_light != prev_panel {
            // The monitor, selection, scrollbars and border share the panel ink.
            self.pending = Redraw::Full;
            changed = true;
        }
        // With fixed shadows, opaque labels can skip the individual comparisons.
        if self.mode == AdaptiveText::Panel
            && !self.adaptive_shadow
            && prev_panel.is_some()
            && self.panel_light == prev_panel
            && self.areas.values().all(|p| p.base_alpha >= 1. && p.split.is_none() && Some(p.light) == self.panel_light)
        {
            return false;
        }
        let panel_light = self.panel_light;
        let adaptive_shadow = self.adaptive_shadow;
        let shadow_scale = self.shadow_scale;
        let live = sample.is_live();
        let now = self
            .frame
            .map_or_else(Instant::now, |frame| frame.max(Instant::now()));
        for (&(area, kind), probe) in &mut self.areas {
            let bounds = area.map(|n| n as f32);
            let LabelInk { light, shadow, split, min_alpha, backing } = Self::evaluate_target(
                sample,
                panel_light,
                bounds,
                Some(probe.light),
                kind,
                adaptive_shadow,
                shadow_scale,
                probe.base_alpha < 1.,
            );
            let visible = |floor: f32| floor.max(probe.base_alpha).to_bits();
            let mut probe_changed = backing.to_bits() != probe.backing.to_bits()
                || visible(min_alpha) != visible(probe.min_alpha)
                || split != probe.split || (split.is_none() && light != probe.light);
            probe.min_alpha = min_alpha;
            probe.backing = backing;
            if adaptive_shadow {
                match probe.update_shadow(shadow, live, now) {
                    ShadowUpdate::Changed => {
                        self.motion = self.motion.max(Motion::Shadow);
                        probe_changed = true;
                    }
                    ShadowUpdate::Hold(until) => {
                        if self.hold_until.is_none_or(|prev| until < prev) {
                            self.hold_until = Some(until);
                            self.pending.include_rect(probe.painted);
                            changed = true;
                        }
                    }
                    ShadowUpdate::None => {}
                }
            } else {
                probe.desired_shadow = shadow;
                probe.shadow = shadow;
                probe.shadow_hold_until = None;
            }
            if probe_changed {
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
            if light != probe.light {
                self.motion = self.motion.max(Motion::Tone);
                // Retarget from the last displayed tone, including mid-fade reversals.
                probe.light = light;
                probe.fade = None;
            }
        }
        changed
    }

    pub(super) fn sync(&mut self, sample: Option<Sample>) -> bool {
        let changed = match (&self.sample, &sample) {
            (None, None) => false,
            (Some(old), Some(new)) if old.same(new) => false,
            (Some(_), Some(new)) => {
                // Sample once per wallpaper update. Animation frames only interpolate.
                self.apply_sample_to_areas(new)
            }
            _ => {
                // Gaining or losing the source can change every visible probe.
                self.panel_light = None;
                self.pending = Redraw::Full;
                true
            }
        };
        if self.sample.is_none() && sample.is_some() && self.frame.is_some() {
            // The wallpaper decoder finished after the initial theme-colored frame.
            self.from_theme = Some(self.default_tone);
        }
        if changed
            && self.motion != Motion::Hold
            && let Some(sample) = &sample
        {
            sample.ink_changed();
        }
        self.sample = sample;
        changed
    }

    pub(super) fn prepare(&mut self, adaptive_shadow: bool, mode: AdaptiveText, panel_size: (f32, f32)) {
        let bounds = [0.0, 0.0, panel_size.0.max(1.0), panel_size.1.max(1.0)];
        // Fixed shadows skip local contrast sampling in panel mode. Refresh cached
        // probes when Auto returns, even if the wallpaper and layout are unchanged.
        let retarget = self.mode != mode
            || adaptive_shadow != self.adaptive_shadow
            || (mode == AdaptiveText::Panel
                && (self.panel_bounds != bounds || self.panel_light.is_none()));
        self.mode = mode;
        self.panel_bounds = bounds;
        self.adaptive_shadow = adaptive_shadow;
        if retarget {
            if mode != AdaptiveText::Panel {
                self.panel_light = None;
            }
            if let Some(sample) = self.sample.clone() {
                self.apply_sample_to_areas(&sample);
            }
        }
    }

    pub(super) fn begin(
        &mut self,
        full: bool,
        scale: f32,
        default_tone: f32,
        adaptive_shadow: bool,
        mode: AdaptiveText,
        panel_size: (f32, f32),
        frame: Option<Instant>,
    ) {
        self.prepare(adaptive_shadow, mode, panel_size);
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
        self.motion = Motion::Hold;
        self.hold_until = None;
        self.last_paint = Some(frame.unwrap_or_else(Instant::now));
        self.scale = scale;
        self.default_tone = default_tone;
        self.frame = frame;
    }

    /// A moving tab samples a new position each frame. Keep the previous
    /// header's history for unchanged probes, without accumulating old positions
    /// or dropping the still-visible file names below the strip.
    pub(super) fn refresh_header(&mut self) {
        if self.areas.is_empty() {
            return;
        }
        self.previous.clear();
        self.previous.extend(self.areas.extract_if(|&([_, y, _, h], _), _| {
            y + h <= super::HEADER as i32
        }));
    }

    pub(super) fn finish(&mut self) -> bool {
        self.from_theme = None;
        !matches!(self.pending, Redraw::Idle)
    }

    pub(super) fn restore(&mut self, target: &canvas::DrawPass<'_>) {
        target.select_text_shadow(self.default_tone, None);
    }

    pub(super) fn backing_rect([x, y, w, h]: [f32; 4], clip: Rect) -> Rect {
        Rect {
            left: (x - 2.).max(clip.left),
            right: (x + w + 2.).min(clip.right),
            top: y.max(clip.top),
            bottom: (y + h).min(clip.bottom),
        }
    }

    pub(super) fn backing(&self, bounds: [f32; 4]) -> f32 {
        if !self.adaptive_shadow || self.sample.is_none() {
            return 0.;
        }
        let key = (bounds.map(|v| v.round() as i32), ProbeKind::Text);
        self.areas.get(&key).map_or(0., |p| p.backing)
    }

    // Paint one shaped layout twice through complementary aliased clips.
    // Even a glyph crossing the edge retains its original advances and coverage.
    pub(super) fn draw(
        &mut self,
        target: &canvas::DrawPass<'_>,
        bounds: [f32; 4],
        painted: Rect,
        alpha: f32,
        fallback: Option<&Brush>,
        paint: impl Fn(&Brush),
    ) -> Result<()> {
        let ((tone, opacity, split), adjusted) = self.label_style(bounds, Some(painted), alpha);
        let backing = self.backing(bounds);
        if backing > 0. && tone < 0.5 {
            let rect = Self::backing_rect(bounds, painted);
            let brush = target.cached_solid_brush(ColorF::new(1., 1., 1., backing * (1. - 2. * tone)))?;
            target.fill_rounded_rect(
                &super::RoundedRect::uniform(rect, 3.),
                &*brush,
            );
        }
        let fallback = fallback.filter(|_| adjusted.to_bits() == alpha.to_bits());
        let alpha = adjusted;
        let draw = |tone: f32, local: Option<f32>| -> Result<()> {
            target.select_text_shadow_scaled(tone, local, alpha);
            if tone.to_bits() == self.default_tone.to_bits()
                && let Some(brush) = fallback
            {
                paint(brush);
            } else {
                let color = ColorF::new(tone, tone, tone, alpha);
                let brush = target.cached_solid_brush(color)?;
                paint(&brush);
            }
            Ok(())
        };
        let Some((edge, left_light)) = split else {
            return draw(tone, opacity);
        };
        let left_tone = if left_light { 1. } else { 0. };
        // The probe may cover only part of a clipped cell. Extend to the outer clip.
        let (width, height) = target.size_dip();
        for (left, right, ink) in [(0., edge, left_tone), (edge, width, 1. - left_tone)] {
            let _clip = target.clip(&Rect {
                left,
                top: 0.,
                right,
                bottom: height,
            });
            draw(ink, opacity)?;
        }
        Ok(())
    }

    pub(super) fn tone_for_alpha(
        &mut self,
        target: &canvas::DrawPass<'_>,
        bounds: [f32; 4],
        alpha: f32,
    ) -> f32 {
        let (tone, opacity) = self.sample_style(bounds);
        target.select_text_shadow_scaled(tone, opacity, alpha);
        tone
    }

    fn sample_style(&mut self, bounds: [f32; 4]) -> (f32, Option<f32>) {
        let (tone, opacity, _) = self.style(bounds, None);
        (tone, opacity)
    }

    pub(super) fn indicator_tone(&mut self, bounds: [f32; 4], rect: Rect) -> f32 {
        // Share the caption's history and transition. If its glyphs straddle a
        // hard edge, use the center's ink for the whole mark, without a shadow.
        let (tone, _, split) = self.style(bounds, Some(rect));
        split.map_or(tone, |(edge, left_light)| {
            let on_left = bounds[0] + bounds[2] * 0.5 < edge;
            if on_left == left_light { 1.0 } else { 0.0 }
        })
    }

    pub(super) fn style(
        &mut self,
        bounds: [f32; 4],
        layout: Option<Rect>,
    ) -> GlyphStyle {
        self.label_style(bounds, layout, 1.).0
    }

    fn painted_bounds(&self, [x, y, w, h]: [f32; 4], layout: Option<Rect>) -> RECT {
        // Cover shadow taps, subpixel alignment and the pressed button offset.
        let rect = layout.unwrap_or_else(|| Rect::from_xywh(x, y, w, h));
        let scale = self.scale;
        let pad = 3.2 * scale + 1.0;
        RECT {
            left: (rect.left * scale - pad).floor() as i32,
            top: (rect.top * scale - pad).floor() as i32,
            right: (rect.right * scale + pad).ceil() as i32,
            bottom: (rect.bottom * scale + pad).ceil() as i32,
        }
    }

    pub(super) fn label_style(
        &mut self,
        bounds: [f32; 4],
        layout: Option<Rect>,
        alpha: f32,
    ) -> (GlyphStyle, f32) {
        let dim = layout.is_some() && alpha > 0. && alpha < 1.;
        let Some(sample) = &self.sample else {
            let alpha = if dim { alpha.max(self.default_min_alpha) } else { alpha };
            return ((self.default_tone, None, None), alpha);
        };
        let kind = if layout.is_some() { ProbeKind::Text } else { ProbeKind::Icon };
        let base_alpha = if dim { alpha } else { 1. };
        let key = bounds.map(|n| n.round() as i32);
        let area = key.map(|n| n as f32);
        let key = (key, kind);
        let panel_light = self.panel_light;
        let adaptive_shadow = self.adaptive_shadow;
        let shadow_scale = self.shadow_scale;
        let painted = self.painted_bounds(bounds, layout);
        // Multiple runs can share a probe. Keep all their damage until the
        // next full layout, including when only one run was repainted.
        let probe = self.areas.entry(key)
            .and_modify(|p| {
                p.painted = super::redraw::union(p.painted, painted);
                p.base_alpha = p.base_alpha.min(base_alpha);
            })
            .or_insert_with(|| {
                if let Some(previous) = self.previous.remove(&key) {
                    let min_alpha = if dim { previous.min_alpha } else { 0. };
                    return Probe { painted, min_alpha, base_alpha, ..previous };
                }
                let target = Self::evaluate_target(
                    sample,
                    panel_light,
                    area,
                    None,
                    kind,
                    adaptive_shadow,
                    shadow_scale,
                    dim,
                );
                Probe::new(painted, target, base_alpha, self.from_theme, self.frame.filter(|_| sample.is_live()))
            });
        if dim && probe.min_alpha == 0. {
            // A previously opaque tab can become inactive without moving.
            probe.min_alpha = sample.label(area, Some(probe.light), true, panel_light, true).min_alpha;
        }
        let tone = probe.frame(self.frame.filter(|_| probe.split.is_none()));
        let mut animating = probe.fade.is_some();
        if animating {
            self.motion = self.motion.max(Motion::Tone);
        }
        let opacity = self.adaptive_shadow.then(|| {
            // Once this entire run has faded to dark ink, a held light-ink
            // shadow can no longer be visible. Stop scheduling its fade.
            if probe.split.is_none() && !probe.light && tone <= 0.5 {
                probe.shadow = 0.0;
                probe.shadow_hold_until = None;
                probe.opacity = ScalarMotion::settled(0.0);
                0.0
            } else if let Some(now) = self.frame {
                if let Some(until) = probe.shadow_hold_until
                    && probe.desired_shadow < probe.shadow
                {
                    if now >= until {
                        probe.shadow_hold_until = None;
                        if probe.desired_shadow == 0.0
                            || probe.shadow - probe.desired_shadow >= 0.10
                        {
                            probe.shadow = probe.desired_shadow;
                            probe.shadow_duration = SHADOW_RELEASE;
                        }
                    } else {
                        self.hold_until =
                            Some(self.hold_until.map_or(until, |prev| prev.min(until)));
                        self.pending.include_rect(probe.painted);
                    }
                }
                let (opacity, playing) =
                    probe.opacity.retarget(probe.shadow, now, true, probe.shadow_duration);
                if playing {
                    self.motion = self.motion.max(Motion::Shadow);
                }
                animating |= playing;
                opacity
            } else {
                probe.shadow = probe.desired_shadow;
                probe.shadow_hold_until = None;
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
        ((tone, opacity, split), if dim { alpha.max(probe.min_alpha) } else { alpha })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_panel_rescues_dark_labels_without_a_white_shadow() {
        let mut ink = Ink::default();
        let glass = luciddesk_core::Backdrop::LiquidGlass.with_strength(0);
        ink.sync(Some(Sample::split_at(205.).through(glass, false)));
        let area = [10., 40., 86., 24.];
        let rect = Some(Rect::from_xywh(10., 40., 86., 24.));
        ink.begin(true, 1., 0., true, AdaptiveText::Panel, (512., 256.), None);
        assert_eq!(ink.panel_light(), Some(false));
        let ((tone, shadow, _), _) = ink.label_style(area, rect, 1.);
        assert_eq!((tone, shadow), (0., Some(0.)));
        assert!(ink.backing(area) > 0.25);
        ink.begin(true, 1., 0., false, AdaptiveText::Panel, (512., 256.), None);
        ink.label_style(area, rect, 1.);
        assert_eq!(ink.backing(area), 0.);
        assert!(ink.sync(Some(Sample::uniform([0; 3]))));
        assert!(matches!(ink.pending, Redraw::Full));
    }

    fn begin_local(ink: &mut Ink, full: bool, shadow: bool, now: Option<Instant>) {
        ink.begin(full, 1., 1.0, shadow, AdaptiveText::Local, (240., 120.), now);
    }

    fn frame(ink: &mut Ink, now: Option<Instant>) -> (f32, bool) {
        begin_local(ink, true, true, now);
        let tone = ink.sample_style([80., 0., 40., 20.]).0;
        // This label stays on the dark half for the entire test.
        let expected = ink.sample.as_ref().map(|_| 0.0);
        assert_eq!(ink.sample_style([0., 0., 20., 20.]), (1.0, expected));
        (tone, ink.finish())
    }

    #[test]
    fn moving_tabs_retire_old_probes_without_losing_file_names() {
        let mut ink = Ink::default();
        ink.sync(Some(Sample::live_split_at(120.)));
        begin_local(&mut ink, true, true, None);
        let file = [12., 64., 80., 24.];
        ink.sample_style(file);
        for x in 0..180 {
            begin_local(&mut ink, false, true, None);
            ink.refresh_header();
            ink.sample_style([x as f32, 6., 60., 28.]);
            assert_eq!(ink.areas.len(), 2);
            assert!(ink.previous.len() <= 1);
        }
        // The body was never repainted, but the next wallpaper frame must
        // still be able to invalidate this file name.
        assert!(ink.sync(Some(Sample::live_split_at(0.))));
        assert!(ink.pending.region().unwrap().bottom >= 88);
    }

    #[test]
    fn dim_text_invalidates_only_for_visible_alpha_changes() {
        let mut ink = Ink::default();
        let area = [30., 20., 130., 25.];
        let layout = Some(Rect::from_xywh(30., 20., 130., 25.));
        let render = |ink: &mut Ink, alpha| {
            ink.begin(true, 1., 0., false, AdaptiveText::Panel, (200., 100.), None);
            let (_, adjusted) = ink.label_style(area, layout, alpha);
            assert!(!ink.finish());
            adjusted
        };
        ink.sync(Some(Sample::uniform([255; 3])));
        assert_eq!(render(&mut ink, 0.74), 0.74);
        assert!(!ink.sync(Some(Sample::uniform([180; 3]))));
        assert!(ink.sync(Some(Sample::uniform([118; 3]))));
        assert_eq!(render(&mut ink, 0.74), 1.);
        assert_eq!(render(&mut ink, 1.), 1.);
        assert!(!ink.sync(Some(Sample::uniform([255; 3]))));
        assert_eq!(render(&mut ink, 0.74), 0.74);
    }

    #[test]
    fn underline_shares_caption_fades_and_invalidation_even_while_sliding() {
        let mut ink = Ink::default();
        let now = Instant::now();
        let tab = [120., 6., 120., 28.];
        let title = Rect::from_xywh(128., 5., 104., 28.);
        let mark = Rect::from_xywh(46., 34.5, 28., 2.5);
        ink.sync(Some(Sample::split_at(300.)));
        begin_local(&mut ink, true, false, Some(now));
        assert_eq!(ink.style(tab, Some(title)).0, 1.);
        assert_eq!(ink.indicator_tone(tab, mark), 1.);
        assert_eq!(ink.areas.len(), 1);
        // A caption-only partial redraw must retain the sliding mark's bounds.
        begin_local(&mut ink, false, false, Some(now));
        ink.style(tab, Some(title));
        assert!(ink.sync(Some(Sample::split_at(0.))));
        let damage = ink.pending.region().unwrap();
        assert!(damage.left <= 46 && damage.right >= 232 && damage.top <= 5 && damage.bottom >= 37);
        for elapsed in [Duration::ZERO, FADE / 2, FADE] {
            begin_local(&mut ink, false, false, Some(now + elapsed));
            let tone = ink.style(tab, Some(title)).0;
            assert_eq!(ink.indicator_tone(tab, mark), tone);
            if elapsed == FADE / 2 {
                assert!(tone > 0. && tone < 1.);
            }
        }
        begin_local(&mut ink, true, false, None);
        assert_eq!(ink.style(tab, Some(title)).0, 0.);
        assert!(ink.sync(Some(Sample::split_at(300.))));
        assert!(ink.pending.region().unwrap().left > 100);
    }

    #[test]
    fn underline_uses_one_tone_at_the_center_of_a_split_caption() {
        let mut ink = Ink::default();
        let tab = [0., 6., 200., 28.];
        let mark = Rect::from_xywh(20., 34.5, 28., 2.5);
        for (edge, expected) in [(72., 0.), (132., 1.)] {
            ink.sync(Some(Sample::split_at(edge)));
            begin_local(&mut ink, true, false, None);
            assert!(ink.style(tab, Some(Rect::from_xywh(8., 5., 184., 28.))).2.is_some());
            assert_eq!(ink.indicator_tone(tab, mark), expected);
        }
    }

    #[test]
    fn cadence_tracks_motion_and_recovers_from_queue_pressure() {
        let mut ink = Ink::default();
        let now = Instant::now();
        let ms = Duration::from_millis;
        let area = [0., 0., 100., 24.];
        let text = Some(Rect::from_xywh(0., 0., 100., 24.));
        ink.sync(Some(Sample::split_at(120.)));
        begin_local(&mut ink, true, true, Some(now));
        ink.style(area, None);
        ink.style([120., 0., 100., 24.], text);
        assert!(!ink.finish());
        assert_eq!(ink.delay(now), Duration::ZERO);

        // A change to the supporting shadow alone is the least urgent.
        assert!(ink.sync(Some(Sample::split_at(75.))));
        assert_eq!(ink.delay(now), ms(24));
        assert!(ink.sync(Some(Sample::split_at(-10.))));
        assert_eq!(ink.delay(now + ms(10)), ms(6));
        // New samples cannot postpone a scheduled paint. A moving split takes priority.
        assert!(ink.sync(Some(Sample::split_at(175.))));
        assert_eq!(ink.delay(now + ms(10)), ms(6));
        ink.queue_busy(now);
        assert_eq!(ink.delay(now + ms(10)), ms(23));
        assert_eq!(ink.delay(now + ms(33)), Duration::ZERO);
        let later = now + ms(310);
        begin_local(&mut ink, false, true, Some(later));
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
        for _ in 0..20 {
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
            assert_eq!(delay, Duration::from_millis(16));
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
        begin_local(&mut ink, true, false, Some(now));
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))).2,
            Some((65., true))
        );
        assert_eq!(ink.style(area, None).2, None);
        assert!(!ink.finish());
        assert!(ink.sync(Some(Sample::split_at(75.))));
        begin_local(&mut ink, true, false, Some(now));
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))).2,
            Some((65., true))
        );
        assert!(ink.finish());
        begin_local(&mut ink, true, false, Some(now + EDGE_SLIDE / 2));
        let (edge, light) = ink
            .style(area, Some(Rect::from_xywh(0., 0., 100., 24.)))
            .2
            .unwrap();
        assert!(light && edge > 65. && edge < 75.);
        assert!(ink.finish());
        begin_local(&mut ink, true, false, None);
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))).2,
            Some((75., true))
        );
        assert!(!ink.finish());
        assert!(!ink.sync(Some(Sample::split_at(75.))));
        assert!(ink.sync(Some(Sample::split_at(105.))));
        begin_local(&mut ink, true, false, Some(now + FADE));
        assert_eq!(
            ink.style(area, Some(Rect::from_xywh(0., 0., 100., 24.))),
            (1., None, None)
        );
        assert!(!ink.finish());
    }

    #[test]
    fn switching_to_dark_ink_cancels_a_held_automatic_shadow() {
        let mut ink = Ink::default();
        let now = Instant::now();
        let area = [190., 0., 40., 24.];
        let frame = |ink: &mut Ink, time| {
            ink.begin(true, 1., 1.0, true, AdaptiveText::Panel, (240., 120.), Some(time));
            let style = ink.sample_style(area);
            (style, ink.finish())
        };
        ink.sync(Some(Sample::live_split_at(180.)));
        let ((tone, opacity), _) = frame(&mut ink, now);
        assert_eq!(tone, 1.0);
        assert!(opacity.unwrap() > 0.5);
        assert!(ink.sync(Some(Sample::live_split_at(0.))));
        assert!(frame(&mut ink, now).1);
        assert_eq!(frame(&mut ink, now + FADE), ((0., Some(0.)), false));
    }

    #[test]
    fn a_moving_edge_can_change_just_the_shadow() {
        let mut ink = Ink::default();
        let area = [0., 0., 100., 24.];
        let now = Instant::now();
        ink.sync(Some(Sample::split_at(120.)));
        begin_local(&mut ink, true, true, Some(now));
        assert_eq!(ink.sample_style(area), (1., Some(0.)));
        assert!(!ink.finish());
        assert!(ink.sync(Some(Sample::split_at(75.))));
        begin_local(&mut ink, true, true, Some(now));
        assert_eq!(ink.sample_style(area), (1., Some(0.)));
        assert!(ink.finish());
        begin_local(&mut ink, true, true, Some(now + SHADOW_FADE));
        let (tone, shadow) = ink.sample_style(area);
        assert_eq!(tone, 1.);
        assert!(shadow.unwrap() > 0.);
        assert!(!ink.finish());
        // Fixed shadow on or off uses the canvas setting and needs no shadow-only frames.
        begin_local(&mut ink, true, false, Some(now + SHADOW_FADE));
        assert_eq!(ink.sample_style(area), (1., None));
        assert!(!ink.finish());
        assert!(!ink.sync(Some(Sample::split_at(120.))));
    }

    #[test]
    fn immersive_menu_uses_the_current_panel_or_anchor_tone() {
        let mut ink = Ink::default();
        assert!(ink.menu_ink([210., 30.]).is_none());
        ink.sync(Some(Sample::split_at(180.)));
        for mode in [AdaptiveText::Panel, AdaptiveText::Local, AdaptiveText::Off] {
            ink.begin(true, 1., 1., true, mode, (240., 120.), None);
            let left = ink.menu_ink([30., 30.]).map(|pair| pair.0);
            let right = ink.menu_ink([210., 30.]).map(|pair| pair.0);
            match mode {
                AdaptiveText::Panel => assert_eq!((left, right), (Some(true), Some(true))),
                AdaptiveText::Local => assert_eq!((left, right), (Some(true), Some(false))),
                AdaptiveText::Off => assert_eq!((left, right), (None, None)),
            }
        }
    }

    #[test]
    fn panel_mode_keeps_all_labels_unified_and_fades_in_unison() {
        let mut ink = Ink::default();
        let now = Instant::now();
        // Split at x=180 on a 240-wide panel: 75% dark, 25% bright -> panel stays white ink.
        ink.sync(Some(Sample::split_at(180.)));
        ink.begin(true, 1., 1.0, true, AdaptiveText::Panel, (240., 120.), Some(now));
        let left = ink.style([10., 0., 80., 24.], Some(Rect::from_xywh(10., 0., 80., 24.)));
        let right = ink.style([185., 0., 50., 24.], Some(Rect::from_xywh(185., 0., 50., 24.)));
        assert_eq!(left.0, 1.0);
        assert_eq!(right.0, 1.0, "right label stays unified white ink in Panel mode");
        assert_eq!(left.2, None);
        assert_eq!(right.2, None, "Panel mode never splits labels mid-word");
        assert_eq!(left.1, Some(0.0));
        assert!(right.1.unwrap() > 0.5, "bright-side label still gets local protective shadow");
        assert!(!ink.finish());

        // Wallpaper becomes mostly bright (split at x=40): entire panel fades to dark ink together.
        assert!(ink.sync(Some(Sample::split_at(40.))));
        ink.begin(true, 1., 1.0, true, AdaptiveText::Panel, (240., 120.), Some(now));
        assert_eq!(
            ink.style([10., 0., 80., 24.], Some(Rect::from_xywh(10., 0., 80., 24.))).0,
            1.0
        );
        assert_eq!(
            ink.style([185., 0., 50., 24.], Some(Rect::from_xywh(185., 0., 50., 24.))).0,
            1.0
        );
        assert!(ink.finish());

        ink.begin(true, 1., 1.0, true, AdaptiveText::Panel, (240., 120.), Some(now + FADE));
        assert_eq!(
            ink.style([10., 0., 80., 24.], Some(Rect::from_xywh(10., 0., 80., 24.))).0,
            0.0
        );
        assert_eq!(
            ink.style([185., 0., 50., 24.], Some(Rect::from_xywh(185., 0., 50., 24.))).0,
            0.0
        );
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
    fn live_shadow_holds_through_brief_gaps_and_releases_smoothly() {
        let start = Instant::now();
        let mut probe = Probe {
            painted: RECT::default(),
            light: true,
            min_alpha: 0.,
            backing: 0.,
            base_alpha: 1.,
            tone: 1.0,
            fade: None,
            shadow: 0.0,
            desired_shadow: 0.0,
            shadow_hold_until: None,
            shadow_duration: SHADOW_FADE,
            opacity: ScalarMotion::settled(0.0),
            split: None,
            edge: ScalarMotion::settled(0.0),
        };
        // Small noise below deadband on live wallpaper is ignored.
        assert!(matches!(
            probe.update_shadow(0.10, true, start),
            ShadowUpdate::None
        ));
        assert_eq!(probe.shadow, 0.0);
        // Sustained bright area triggers attack and arms hold.
        assert!(matches!(
            probe.update_shadow(0.55, true, start),
            ShadowUpdate::Changed
        ));
        assert_eq!(probe.shadow, 0.55);
        assert_eq!(probe.shadow_duration, SHADOW_FADE);
        // Brief dark gap inside SHADOW_HOLD must hold steady instead of flickering off.
        assert!(matches!(
            probe.update_shadow(0.0, true, start + Duration::from_millis(200)),
            ShadowUpdate::Hold(_)
        ));
        assert_eq!(probe.shadow, 0.55);
        // Once SHADOW_HOLD expires, shadow releases slowly over SHADOW_RELEASE.
        assert!(matches!(
            probe.update_shadow(0.0, true, start + SHADOW_HOLD),
            ShadowUpdate::Changed
        ));
        assert_eq!(probe.shadow, 0.0);
        assert_eq!(probe.shadow_duration, SHADOW_RELEASE);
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
