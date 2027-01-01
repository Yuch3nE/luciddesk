use super::{BadgeTone, Bounds, Canvas};
use crate::control_style::Palette;

/// Compact capsule with a leading dot in the semantic status color.
pub struct StatusPill;

impl StatusPill {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, tone: BadgeTone) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let (fill_rgb, dot_rgb, alpha) = match tone {
            BadgeTone::Success => (
                palette.success,
                palette.success,
                if dark { 0.14 } else { 0.09 },
            ),
            BadgeTone::Accent => (
                palette.accent,
                palette.accent_ink,
                if dark { 0.14 } else { 0.09 },
            ),
            BadgeTone::Danger => (
                palette.danger,
                palette.danger,
                if dark { 0.15 } else { 0.09 },
            ),
            BadgeTone::Neutral => (palette.muted, palette.muted, if dark { 0.12 } else { 0.08 }),
        };
        let radius = bounds.height * 0.5;
        canvas.fill_rgba(bounds, radius, Palette::rgba(fill_rgb, alpha));
        canvas.fill_circle(
            bounds.x + 10.0,
            bounds.y + bounds.height * 0.5,
            3.0,
            Palette::rgba(dot_rgb, 1.0),
        );
    }
}
