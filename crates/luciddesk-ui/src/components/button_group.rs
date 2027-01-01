use super::units;
use crate::control_style as style;
use windows::canvas::Rect;

/// One horizontal group of equal-width buttons. Supply the measured content
/// width, including any icon, without the button's own padding.
pub struct ButtonGroup {
    count: usize,
    cell: f32,
}

impl ButtonGroup {
    const MIN_WIDTH: f32 = 112.0;

    pub fn fit(content: impl ExactSizeIterator<Item = f32>, available: f32) -> Option<Self> {
        let count = content.len();
        if count == 0 {
            return None;
        }
        let cell = content
            .map(|w| w + 2.0 * style::BUTTON_PADDING)
            .fold(Self::MIN_WIDTH, f32::max);
        let group = Self { count, cell };
        (group.width() <= available).then_some(group)
    }

    #[must_use]
    pub const fn pager() -> Self {
        Self {
            count: 2,
            cell: Self::MIN_WIDTH,
        }
    }

    #[must_use]
    pub fn width(&self) -> f32 {
        (self.cell + style::BUTTON_GAP) * units(self.count) - style::BUTTON_GAP
    }

    pub fn buttons(self, slot: Rect) -> impl Iterator<Item = Rect> {
        (0..self.count).map(move |index| {
            Rect::from_xywh(
                slot.left + units(index) * (self.cell + style::BUTTON_GAP),
                slot.top,
                self.cell,
                style::HEIGHT,
            )
        })
    }
}
