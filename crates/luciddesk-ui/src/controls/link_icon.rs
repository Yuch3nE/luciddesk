use super::{Bounds, Canvas, Tone};
use crate::control_style as style;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkIcon {
    Reset,
    Pin,
    Forward,
    External,
}

impl LinkIcon {
    pub(super) fn paint(self, canvas: &mut impl Canvas, slot: Bounds, tone: Tone, motion: f32) {
        match self {
            Self::Reset => {
                canvas.icon_transformed(slot, style::RESET_ICON, tone, 0.0, 0.0, -0.48 * motion);
            }
            Self::Pin => {
                canvas.icon_transformed(slot, style::PIN_ICON, tone, 0.0, motion, 0.0);
            }
            Self::Forward => {
                canvas.icon_transformed(slot, style::CHEVRON_RIGHT, tone, 2.5 * motion, 0.0, 0.0);
            }
            Self::External => {
                canvas.icon_transformed(
                    slot,
                    style::EXTERNAL_LINK,
                    tone,
                    1.5 * motion,
                    -motion,
                    0.0,
                );
            }
        }
    }
}
