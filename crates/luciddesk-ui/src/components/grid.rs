use super::{GAP, units};
use windows::canvas::Rect;

/// Equal-width cells shared by groups with different limits and row spacing.
pub(super) struct Grid {
    area: Rect,
    count: usize,
    columns: usize,
    row_gap: f32,
}

impl Grid {
    pub(super) fn new(area: Rect, count: usize, min_cell: f32, limit: usize, row_gap: f32) -> Self {
        let width = area.right - area.left;
        let columns = (1..=limit)
            .take_while(|&n| units(n) * (min_cell + GAP) <= width + GAP)
            .last()
            .unwrap_or(1);
        Self {
            area,
            count,
            columns,
            row_gap,
        }
    }

    pub(super) fn rows(&self) -> usize {
        self.count.div_ceil(self.columns)
    }

    pub(super) fn row_top(&self, row: usize) -> f32 {
        self.area.top + units(row) * (self.area.bottom - self.area.top + self.row_gap)
    }

    pub(super) fn cells(&self) -> impl Iterator<Item = Rect> {
        let width = self.area.right - self.area.left;
        let cell = (width - GAP * units(self.columns - 1)) / units(self.columns);
        (0..self.count).map(move |i| {
            Rect::from_xywh(
                self.area.left + units(i % self.columns) * (cell + GAP),
                self.row_top(i / self.columns),
                cell,
                self.area.bottom - self.area.top,
            )
        })
    }
}
