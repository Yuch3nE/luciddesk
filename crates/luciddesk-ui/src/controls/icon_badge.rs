use super::{Alignment, Bounds, Canvas, Tone};
use crate::control_style::Palette;

/// Semantic tint for icon badges and metadata containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Danger,
}

/// Rounded semantic icon tile for settings headers and status rows.
pub struct IconBadge;

impl IconBadge {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, glyph: &str, tone: BadgeTone) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let (fill, border, icon_tone) = match tone {
            BadgeTone::Neutral => (palette.specimen_fill(), palette.divider(), Tone::Muted),
            BadgeTone::Accent => (
                Palette::rgba(palette.accent, if dark { 0.13 } else { 0.085 }),
                Palette::rgba(palette.accent, if dark { 0.24 } else { 0.18 }),
                Tone::AccentInk,
            ),
            BadgeTone::Success => (
                Palette::rgba(palette.success, if dark { 0.14 } else { 0.09 }),
                Palette::rgba(palette.success, if dark { 0.24 } else { 0.18 }),
                Tone::Success,
            ),
            BadgeTone::Danger => (
                Palette::rgba(palette.danger, if dark { 0.15 } else { 0.09 }),
                Palette::rgba(palette.danger, if dark { 0.26 } else { 0.18 }),
                Tone::Danger,
            ),
        };
        canvas.fill_rgba(bounds, 8.0, fill);
        canvas.stroke_rgba(bounds, 8.0, 1.0, border);
        if !glyph.is_empty() {
            canvas.text(bounds, glyph, Alignment::ActionIcon, icon_tone);
        }
    }
}
