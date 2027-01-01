use super::{INSET, grid::Grid};
use windows::canvas::Rect;

/// A checkbox grid attached below a card's heading and description.
pub struct CheckboxGroup(Grid);

impl CheckboxGroup {
    pub const LABEL_INSET: f32 = 40.0;

    pub fn new(card: Rect, labels: impl ExactSizeIterator<Item = f32>) -> Self {
        let count = labels.len();
        let min = labels
            .map(|w| w + Self::LABEL_INSET)
            .fold(144.0_f32, f32::max);
        let row = Rect::from_xywh(
            card.left + INSET - 4.0,
            card.bottom - 6.0,
            card.right - card.left - 2.0 * INSET + 4.0,
            32.0,
        );
        Self(Grid::new(row, count, min, count, 4.0))
    }

    pub fn checkboxes(&self) -> impl Iterator<Item = Rect> {
        self.0.cells()
    }

    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.0.row_top(self.0.rows()) + 8.0
    }
}
