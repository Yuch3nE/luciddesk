use super::{Bounds, Canvas, Tone};

/// A determinate bar using the same surface and accent colors as the other controls.
pub struct ProgressBar;

impl ProgressBar {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, percent: u8) {
        Self::paint_with_tone(canvas, bounds, percent, Tone::Accent);
    }

    pub fn paint_with_tone(canvas: &mut impl Canvas, bounds: Bounds, percent: u8, tone: Tone) {
        Self::paint_fraction_with_tone(canvas, bounds, f32::from(percent.min(100)) / 100.0, tone);
    }

    pub fn paint_fraction_with_tone(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        fraction: f32,
        tone: Tone,
    ) {
        let fraction = fraction.clamp(0.0, 1.0);
        let radius = bounds.height / 2.0;
        let dark = canvas.palette().dark;
        let track = canvas.palette().neutral(if dark { 0.14 } else { 0.10 });
        canvas.fill_rgba(bounds, radius, track);
        let width = bounds.width * fraction;
        if width > 0.0 {
            let min_pill = bounds.height.min(bounds.width);
            let fill_w = width.max(min_pill).min(bounds.width);
            canvas.fill(
                Bounds {
                    width: fill_w,
                    ..bounds
                },
                radius.min(fill_w / 2.0),
                tone,
            );
        }
    }
}
