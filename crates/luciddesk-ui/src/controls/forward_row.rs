use super::{Alignment, Bounds, Canvas, LinkIcon, State, Tone};
use crate::control_style as style;

/// Actionable navigation/drill-down row (`Open >`) with subtle hover fill and chevron nudge.
pub struct ForwardRow;

impl ForwardRow {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State, hover: f32) {
        let hover = state.feedback(hover);
        if hover > 0.001 {
            let wash = canvas.palette().subtle_hover(hover);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
        let icon_x = bounds.x + bounds.width - 22.0;
        let icon_tone = state.tone(Tone::Muted);
        LinkIcon::Forward.paint(canvas, bounds.icon_slot(icon_x), icon_tone, hover);
        let text_left = bounds.x + style::ROW_INSET;
        let text_right = (icon_x - 6.0).max(text_left + 1.0);
        canvas.text(
            Bounds::new(text_left, bounds.y, text_right - text_left, bounds.height),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}
