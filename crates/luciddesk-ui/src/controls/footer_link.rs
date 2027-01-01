use super::{Alignment, Bounds, Canvas, LinkIcon, State, Tone};
use crate::control_style as style;

/// Secondary card-footer link with hover micro-motion tailored to its action icon.
pub struct FooterLink;

impl FooterLink {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        icon: LinkIcon,
        state: State,
        hover: f32,
    ) {
        let hover = state.feedback(hover);
        if hover > 0.0 {
            let dark = canvas.palette().dark;
            let wash = canvas
                .palette()
                .neutral((if dark { 0.06 } else { 0.04 }) * hover);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
        let tone = state.tone(Tone::AccentInk);
        let (text, slot) = bounds.link_parts();
        canvas.text(text, label, Alignment::Supporting, tone);
        icon.paint(canvas, slot, tone, hover);
    }
}
