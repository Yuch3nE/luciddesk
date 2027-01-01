use super::{Bounds, Canvas};
use crate::control_style::Palette;

/// Compact metadata capsule background (version, license, architecture).
pub struct MetaPill;

impl MetaPill {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, accented: bool) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let radius = bounds.height * 0.5;
        let (fill, border) = if accented {
            (
                Palette::rgba(palette.accent, if dark { 0.13 } else { 0.085 }),
                Palette::rgba(palette.accent, if dark { 0.26 } else { 0.18 }),
            )
        } else {
            (palette.specimen_fill(), palette.divider())
        };
        canvas.fill_rgba(bounds, radius, fill);
        canvas.stroke_rgba(bounds, radius, 1.0, border);
    }
}
