use super::{Alignment, Bounds, Canvas, State, Tone, motion::ControlMotion, snap_rect};
use crate::control_style::{self as style, Palette};
use windows::canvas::Rect;

const INSET: f32 = 3.0;
const GAP: f32 = 2.0;

/// Segment widths for labels measured by the host in device-independent pixels.
pub struct SegmentLayout {
    widths: Vec<f32>,
    width: f32,
}

impl SegmentLayout {
    /// Prefer equal cells. Compact individual labels before asking the host for a dropdown.
    pub fn fit(
        labels: impl IntoIterator<Item = f32>,
        inline_budget: f32,
        available: f32,
    ) -> Option<Self> {
        let mut widths: Vec<_> = labels.into_iter().collect();
        if widths.is_empty() {
            return None;
        }
        let (count, uniform) = widths
            .iter()
            .fold((0.0_f32, 72.0_f32), |(count, widest), width| {
                (count + 1.0, widest.max(width + 26.0))
            });
        let chrome = GAP * (count - 1.0) + 2.0 * INSET;
        if uniform * count + chrome <= inline_budget.min(available) {
            widths.fill(uniform);
        } else {
            for width in &mut widths {
                *width = (width.ceil() + 16.0).max(56.0);
            }
        }
        let width = widths.iter().sum::<f32>() + chrome;
        (width <= available).then_some(Self { widths, width })
    }

    #[must_use]
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn items(self, track: Rect) -> impl Iterator<Item = Rect> {
        let mut x = track.left + INSET;
        let height = (track.bottom - track.top - 2.0 * INSET).max(0.0);
        self.widths.into_iter().map(move |width| {
            let item = Rect::from_xywh(x, track.top + INSET, width, height);
            x += width + GAP;
            item
        })
    }
}

/// One segment's geometry and visual state for this frame.
#[derive(Clone, Copy)]
pub struct Segment {
    pub bounds: Rect,
    pub state: State,
    pub selected: bool,
    pub motion: ControlMotion,
}

impl Segment {
    fn highlighted(self) -> bool {
        self.state.enabled
            && (self.selected || self.state.active || self.motion.hover.is_some_and(|v| v > 0.25))
    }

    fn hover(self) -> f32 {
        self.motion.hover.unwrap_or_else(|| self.state.hover())
    }

    /// Tracked items share a single moving pill. A standalone item paints its own.
    pub fn paint(self, canvas: &mut impl Canvas, label: &str, track: Option<Rect>, scale: f32) {
        let bounds = Bounds::from(track.map_or(self.bounds, |r| {
            SegmentedTrack::snapped_item(r, self.bounds, scale)
        }));
        let state = self.state;
        let selected = self.selected && state.enabled;
        let hover = state.feedback(self.hover());
        let press = state.feedback(self.motion.press);
        let selection = self
            .motion
            .selection
            .unwrap_or(f32::from(u8::from(selected)))
            .clamp(0.0, 1.0);
        let dark = canvas.palette().dark;
        let wash_alpha = (if dark { 0.055 } else { 0.036 }) * hover * (1.0 - selection)
            + (if dark { 0.04 } else { 0.03 }) * if selected { 0.0 } else { press };
        if state.enabled && wash_alpha > 0.002 {
            let wash = canvas.palette().neutral(wash_alpha);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if track.is_none() && state.enabled && selection > 0.0 {
            SegmentedTrack::paint_pill(canvas, bounds, hover, press);
        }
        if state.enabled && state.focused {
            canvas.stroke(
                bounds.inset(-1.0, -1.0),
                style::RADIUS + 1.0,
                1.0,
                Tone::Accent,
            );
        }
        let alignment = if selected {
            Alignment::SelectedCenter
        } else {
            Alignment::Center
        };
        canvas.text(bounds.label(6.0, 6.0), label, alignment, state.text());
    }
}

/// Segmented choices share the card's material beneath the sliding selection.
pub struct SegmentedTrack;

impl SegmentedTrack {
    /// Paint the base, uncovered dividers, and one stationary or in-flight selection.
    /// Labels and focus rings are drawn later by [`Segment::paint`].
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Rect,
        scale: f32,
        items: impl Iterator<Item = Segment> + Clone,
        moving: Option<Rect>,
    ) {
        Self::paint_track(canvas, bounds.into());
        let snap = |rect| Self::snapped_item(bounds, rect, scale);
        let selected = items
            .clone()
            .find(|item| item.selected && item.state.enabled);
        let pill = moving
            .or_else(|| selected.map(|item| item.bounds))
            .map(snap);
        let mut previous = None;
        for item in items {
            if item.highlighted() {
                previous = None;
            } else {
                let right = snap(item.bounds);
                if let Some(left) = previous {
                    Self::paint_gap(canvas, left, right, pill);
                }
                previous = Some(right);
            }
        }
        if let Some(pill) = pill {
            Self::paint_pill(
                canvas,
                pill.into(),
                selected.map_or(0.0, Segment::hover),
                selected.map_or(0.0, |item| item.motion.press),
            );
        }
    }

    /// Use the same rounded inset for stationary labels and the moving selection.
    #[must_use]
    pub fn snapped_item(bounds: Rect, item: Rect, scale: f32) -> Rect {
        if !scale.is_finite() || scale <= 0.0 {
            return item;
        }
        // At 150% the 3 DIP inset is 4.5 pixels. Round it once for all four edges.
        let track = snap_rect(bounds, scale);
        let pad = (INSET * scale).round() / scale;
        // Map both stationary items and the sliding pill into the same inner span.
        let start = bounds.left + INSET;
        let width = bounds.right - bounds.left - 2.0 * INSET;
        if width <= 0.0
            || track.right - track.left <= 2.0 * pad
            || track.bottom - track.top <= 2.0 * pad
        {
            return track;
        }
        let ratio = (track.right - track.left - 2.0 * pad) / width;
        let x = |v: f32| track.left + pad + (v - start) * ratio;
        let rect = Rect {
            left: x(item.left),
            right: x(item.right),
            top: track.top + pad,
            bottom: track.bottom - pad,
        };
        snap_rect(rect, scale)
    }

    /// A translucent selection can cross multiple dividers mid-slide.
    pub fn paint_gap(canvas: &mut impl Canvas, left: Rect, right: Rect, pill: Option<Rect>) {
        let x = f32::midpoint(left.right, right.left) - 0.5;
        if pill.is_some_and(|p| x + 1.0 >= p.left && x <= p.right) {
            return;
        }
        Self::paint_divider(canvas, x, f32::midpoint(left.top, left.bottom));
    }

    pub fn paint_track(canvas: &mut impl Canvas, bounds: Bounds) {
        // Recess the track without replacing the material beneath it.
        let dark = canvas.palette().dark;
        let radius = style::RADIUS + 3.0;
        let shade = Palette::rgba(0x0000_0000, if dark { 0.28 } else { 0.052 });
        let border = canvas.palette().divider();
        canvas.fill_rgba(bounds, radius, shade);
        canvas.stroke_rgba(bounds, radius, 1.0, border);
    }

    pub fn paint_divider(canvas: &mut impl Canvas, x: f32, center_y: f32) {
        let color = canvas.palette().neutral(0.12);
        canvas.fill_rgba(Bounds::new(x, center_y - 6.0, 1.0, 12.0), 0.5, color);
    }

    pub fn paint_pill(canvas: &mut impl Canvas, bounds: Bounds, hover: f32, press: f32) {
        let hover = hover.clamp(0.0, 1.0);
        if canvas.translucent_fills() {
            let fill = if canvas.palette().dark {
                [1.0, 1.0, 1.0, 0.115 + 0.025 * hover]
            } else {
                [1.0, 1.0, 1.0, 0.88 + 0.08 * hover]
            };
            canvas.fill_rgba(bounds, style::RADIUS, fill);
        } else {
            let fill = Palette::unpack_rgb(canvas.palette().segment_active);
            let _ = canvas.fill_rgb(bounds, style::RADIUS, fill);
        }
        canvas.elevation_border(
            bounds,
            style::RADIUS,
            style::ElevationKind::Control,
            hover,
            press,
        );
    }
}
