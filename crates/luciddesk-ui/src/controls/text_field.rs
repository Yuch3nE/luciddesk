use super::{Bounds, Canvas, State, Tone};
use crate::control_style as style;

pub struct TextField;

impl TextField {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, state: State) {
        canvas.fill(
            bounds,
            style::RADIUS,
            if state.enabled {
                Tone::Surface
            } else {
                Tone::DisabledSurface
            },
        );
        state.elevated_border(
            canvas,
            bounds,
            style::ElevationKind::TextField,
            state.hover(),
            0.0,
        );
    }
}
