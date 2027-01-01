use super::{Alignment, Bounds, Canvas, Tone};
use crate::control_style as style;

/// Compact confirmation/status banner pill with leading checkmark.
pub struct InfoBanner;

impl InfoBanner {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, label: &str) {
        canvas.fill(bounds, style::RADIUS, Tone::Selection);
        let icon = bounds.icon_slot(bounds.x + 12.0);
        canvas.text(icon, style::CHECK_MARK, Alignment::Icon, Tone::AccentInk);
        let text_left = icon.x + icon.width + style::ICON_GAP;
        canvas.text(
            Bounds::new(
                text_left,
                bounds.y,
                (bounds.x + bounds.width - text_left - 12.0).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            Tone::Ink,
        );
    }
}
