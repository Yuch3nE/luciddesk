use super::{Bounds, Canvas, Tone};
use crate::control_style as style;

#[derive(Clone, Copy)]
pub struct State {
    pub enabled: bool,
    pub active: bool,
    pub focused: bool,
}

impl State {
    pub(super) fn text(self) -> Tone {
        self.tone(Tone::Ink)
    }

    pub(super) fn tone(self, enabled_tone: Tone) -> Tone {
        if self.enabled {
            enabled_tone
        } else {
            Tone::Disabled
        }
    }

    pub(super) fn hover(self) -> f32 {
        f32::from(u8::from(self.active))
    }

    pub(super) fn feedback(self, amount: f32) -> f32 {
        if self.enabled {
            amount.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub(super) fn surface(self) -> Tone {
        if !self.enabled {
            Tone::DisabledSurface
        } else if self.active {
            Tone::Hover
        } else {
            Tone::Surface
        }
    }

    pub(super) fn focus(self, canvas: &mut impl Canvas, bounds: Bounds) {
        if self.enabled && self.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
    }

    pub(super) fn elevated_border(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        kind: style::ElevationKind,
        hover: f32,
        press: f32,
    ) {
        if !self.enabled {
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::DisabledBorder);
        } else if self.focused {
            self.focus(canvas, bounds);
        } else {
            canvas.elevation_border(bounds, style::RADIUS, kind, hover, press);
        }
    }
}
