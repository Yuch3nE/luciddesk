use super::{Alignment, Bounds, Canvas, State, Tone};
use crate::control_style as style;

/// Elevated subpage back button with left-nudging arrow micro-motion.
pub struct BackButton;

impl BackButton {
    /// Center the icon and label together, retaining the leading gap on narrow buttons.
    #[must_use]
    pub fn centered_icon_left(bounds: windows::canvas::Rect, label_width: f32) -> f32 {
        let width = style::ICON_SLOT + style::ICON_GAP + label_width;
        ((bounds.left + bounds.right - width) / 2.0).max(bounds.left + style::ICON_GAP)
    }

    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        icon_left: f32,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if state.enabled {
            canvas.fill_between(bounds, style::RADIUS, Tone::Surface, Tone::Hover, hover);
        } else {
            canvas.fill(bounds, style::RADIUS, Tone::DisabledSurface);
        }
        state.elevated_border(canvas, bounds, style::ElevationKind::Control, hover, press);
        let nudge = if state.enabled {
            -2.0 * hover - press
        } else {
            0.0
        };
        canvas.icon_transformed(
            bounds.icon_slot(icon_left),
            style::BACK_ARROW,
            state.text(),
            nudge,
            0.0,
            0.0,
        );
        let text_left = icon_left + style::ICON_SLOT + style::ICON_GAP;
        canvas.text(
            Bounds::new(
                text_left,
                bounds.y,
                (bounds.x + bounds.width - text_left).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}
