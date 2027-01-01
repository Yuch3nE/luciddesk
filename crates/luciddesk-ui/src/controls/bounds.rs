use crate::control_style as style;
use windows::canvas::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Bounds {
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub(super) fn inset(self, x: f32, y: f32) -> Self {
        Self::new(
            self.x + x,
            self.y + y,
            (self.width - 2.0 * x).max(0.0),
            (self.height - 2.0 * y).max(0.0),
        )
    }

    /// Keep a measurable label even when the host gives the row too little space.
    pub(super) fn label(self, leading: f32, trailing: f32) -> Self {
        Self::new(
            self.x + leading,
            self.y,
            (self.width - leading - trailing).max(1.0),
            self.height,
        )
    }

    pub(super) fn icon_slot(self, x: f32) -> Self {
        Self::new(x, self.y, style::ICON_SLOT, self.height)
    }

    pub(super) fn link_parts(self) -> (Self, Self) {
        let icon_start = style::ICON_GAP + style::ICON_SLOT;
        let label = self.label(style::ICON_GAP, icon_start + style::ICON_GAP);
        (label, self.icon_slot(self.x + self.width - icon_start))
    }

    pub(super) fn indicator(self, inset: f32, height: f32) -> Self {
        Self::new(
            self.x + inset,
            self.y + (self.height - height) * 0.5,
            style::PILL_WIDTH,
            height,
        )
    }
}

impl From<Bounds> for Rect {
    fn from(bounds: Bounds) -> Self {
        Self::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height)
    }
}

impl From<Rect> for Bounds {
    fn from(rect: Rect) -> Self {
        Self::new(
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )
    }
}

/// Round both edges independently so adjacent controls share a physical pixel boundary.
#[must_use]
pub fn snap_rect(rect: Rect, scale: f32) -> Rect {
    let snap = |v: f32| (v * scale).round() / scale;
    let left = snap(rect.left);
    let top = snap(rect.top);
    Rect {
        left,
        top,
        right: snap(rect.right).max(left),
        bottom: snap(rect.bottom).max(top),
    }
}
