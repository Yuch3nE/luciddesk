use super::{Alignment, Bounds, Canvas, Tone};

/// Borderless soft neutral capsule for quiet inline status hints such as "Use global".
pub struct NeutralPill;

impl NeutralPill {
    pub const TEXT_SIZE: f32 = 11.0;
    pub const TEXT_WEIGHT: i32 = 500;
    pub const HEIGHT: f32 = 20.0;
    pub const PADDING_X: f32 = 6.0;
    pub const HORIZONTAL_SPACE: f32 = 2.0 * Self::PADDING_X;

    #[must_use]
    pub fn width(text_width: f32) -> f32 {
        text_width + Self::HORIZONTAL_SPACE
    }

    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, label: &str, enabled: bool) {
        let palette = canvas.palette();
        let radius = bounds.height * 0.5;
        let alpha = match (palette.dark, enabled) {
            (true, true) => 0.072,
            (true, false) => 0.042,
            (false, true) => 0.055,
            (false, false) => 0.032,
        };
        canvas.fill_rgba(bounds, radius, palette.neutral(alpha));
        let inset = (Self::PADDING_X - 2.0).max(0.0);
        let text_bounds = if bounds.width > 2.0 * inset {
            bounds.inset(inset, 0.0)
        } else {
            bounds
        };
        canvas.text(
            text_bounds,
            label,
            Alignment::Pill,
            if enabled { Tone::Muted } else { Tone::Disabled },
        );
    }
}
