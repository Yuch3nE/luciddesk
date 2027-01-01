use super::{INSET, grid::Grid};
use windows::canvas::Rect;

/// Up to three columns of icon links with separators between rows.
pub struct ResourceGrid {
    pub bounds: Rect,
    grid: Grid,
}

impl ResourceGrid {
    const PADDING: f32 = 6.0;
    const ROW_GAP: f32 = 6.0;

    pub fn new(
        x: f32,
        y: f32,
        width: f32,
        compact: bool,
        labels: impl ExactSizeIterator<Item = f32>,
    ) -> Self {
        let count = labels.len();
        let min = labels.map(|w| 82.0 + w.ceil()).fold(156.0_f32, f32::max);
        let row = Rect::from_xywh(
            x + Self::PADDING,
            y + Self::PADDING,
            width - 2.0 * Self::PADDING,
            if compact { 34.0 } else { 40.0 },
        );
        let grid = Grid::new(row, count, min, count.min(3), Self::ROW_GAP);
        let bottom = grid.row_top(grid.rows()) + Self::PADDING - Self::ROW_GAP;
        Self {
            bounds: Rect::from_xywh(x, y, width, bottom - y),
            grid,
        }
    }

    pub fn tiles(&self) -> impl Iterator<Item = Rect> {
        self.grid.cells()
    }

    pub fn separators(&self) -> impl Iterator<Item = Rect> {
        (1..self.grid.rows()).map(|row| {
            Rect::from_xywh(
                self.bounds.left + INSET,
                self.grid.row_top(row) - Self::ROW_GAP * 0.5,
                self.bounds.right - self.bounds.left - 2.0 * INSET,
                1.0,
            )
        })
    }
}
