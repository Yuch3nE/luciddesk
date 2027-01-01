use super::{GAP, INSET, grid::Grid};
use crate::controls::Toggle;
use windows::canvas::Rect;

/// A heading followed by one or two columns of labeled switches.
pub struct ToggleGroup {
    pub heading: Rect,
    grid: Grid,
}

pub struct ToggleRow {
    pub bounds: Rect,
    pub label: Rect,
    pub toggle: Rect,
}

impl ToggleGroup {
    const RESERVED: f32 = 3.0 * INSET + Toggle::WIDTH;

    pub fn new(x: f32, y: f32, width: f32, labels: impl ExactSizeIterator<Item = f32>) -> Self {
        let count = labels.len();
        let min = labels.map(|w| w + Self::RESERVED).fold(180.0_f32, f32::max);
        Self {
            heading: Rect::from_xywh(x, y + 8.0, width, 28.0),
            grid: Grid::new(
                Rect::from_xywh(x, y + 44.0, width, 48.0),
                count,
                min,
                2,
                GAP,
            ),
        }
    }

    pub fn items(&self) -> impl Iterator<Item = ToggleRow> {
        self.grid.cells().map(|bounds| {
            let toggle = Toggle::hit_bounds(Rect {
                right: bounds.right - INSET,
                ..bounds
            });
            ToggleRow {
                label: Rect::from_xywh(
                    bounds.left + INSET,
                    toggle.top,
                    bounds.width() - Self::RESERVED,
                    toggle.height(),
                ),
                bounds,
                toggle,
            }
        })
    }

    #[must_use]
    pub fn next_y(&self) -> f32 {
        self.grid.row_top(self.grid.rows())
    }
}
