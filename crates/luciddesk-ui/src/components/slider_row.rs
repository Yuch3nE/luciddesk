use super::GAP;
use crate::control_style as style;
use windows::canvas::Rect;

/// The host reserves the widest localized readout before positioning the rail.
#[derive(Clone, Copy)]
pub struct SliderRow {
    pub readout_width: f32,
}

impl SliderRow {
    const TRACK_WIDTH: f32 = 196.0;

    #[must_use]
    pub fn width(self) -> f32 {
        Self::TRACK_WIDTH + GAP + self.readout_width
    }

    #[must_use]
    pub fn track(self, slot: Rect) -> Rect {
        Rect::from_xywh(slot.left, slot.top, Self::TRACK_WIDTH, style::HEIGHT)
    }

    #[must_use]
    pub fn readout(self, track: Rect) -> Rect {
        const HEIGHT: f32 = 24.0;
        Rect::from_xywh(
            track.right + GAP,
            (track.top + track.bottom - HEIGHT) * 0.5,
            self.readout_width,
            HEIGHT,
        )
    }
}
