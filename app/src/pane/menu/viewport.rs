//! Scroll full command rows. Keep the action strip fixed and use the same
//! visible range for drawing, hit testing and anchoring the next level.
use super::{ACTION_BAR_DIVIDER, ACTION_BAR_HEIGHT, ActionBar, Entry, RowMetrics};

pub(super) const SCROLL_HEIGHT: f32 = 18.0;

#[derive(Clone, Copy)]
pub(super) struct Viewport {
    first: usize,
    end: usize,
    capacity: f32,
    top: f32,
    pub(super) height: f32,
}

impl RowMetrics {
    pub(in crate::pane) fn menu_height(self, rows: &[Entry], bar: Option<&ActionBar>) -> f32 {
        self.viewport.map_or_else(
            || super::flyout_height_styled(rows, bar, self),
            |v| v.height,
        )
    }

    pub(super) fn constrain(&mut self, rows: &[Entry], bar: Option<&ActionBar>, height: f32) {
        let strip = if bar.is_some() {
            ACTION_BAR_HEIGHT + ACTION_BAR_DIVIDER
        } else {
            0.0
        };
        let top = self.padding
            + if bar.is_some_and(|b| !b.bottom) {
                strip
            } else {
                0.0
            };
        self.viewport = Some(Viewport {
            first: 0,
            end: 0,
            capacity: (height - strip - 2.0 * (self.padding + SCROLL_HEIGHT)).max(self.height),
            top,
            height,
        });
        self.scroll_to(rows, 0);
    }

    pub(in crate::pane) fn visible(self, rows: &[Entry]) -> std::ops::Range<usize> {
        self.viewport.map_or(0..rows.len(), |v| v.first..v.end)
    }

    pub(in crate::pane) fn scroll_buttons(self, count: usize) -> Option<[(f32, bool); 2]> {
        self.viewport.map(|v| {
            [
                (v.top, v.first > 0),
                (v.top + SCROLL_HEIGHT + v.capacity, v.end < count),
            ]
        })
    }

    pub(super) fn button_at(self, count: usize, y: f32) -> Option<isize> {
        self.scroll_buttons(count)?
            .into_iter()
            .zip([-1, 1])
            .find_map(|((top, enabled), step)| {
                (enabled && (top..top + SCROLL_HEIGHT).contains(&y)).then_some(step)
            })
    }

    fn row_height(self, row: &Entry) -> f32 {
        if row.id == 0 {
            self.separator
        } else {
            self.height
        }
    }

    fn scroll_to(&mut self, rows: &[Entry], first: usize) {
        let Some(mut v) = self.viewport else { return };
        v.first = first.min(rows.len().saturating_sub(1));
        v.end = v.first;
        let mut space = v.capacity;
        while v.end < rows.len() {
            let height = self.row_height(&rows[v.end]);
            if height > space + 0.001 {
                break;
            }
            space -= height;
            v.end += 1;
        }
        // At the bottom fill backwards so that the last command cannot
        // scroll past the bottom of the viewport.
        if v.end == rows.len() {
            while v.first > 0 {
                let height = self.row_height(&rows[v.first - 1]);
                if height > space + 0.001 {
                    break;
                }
                space -= height;
                v.first -= 1;
            }
        }
        self.viewport = Some(v);
    }

    pub(super) fn scroll(&mut self, rows: &[Entry], delta: isize) {
        if let Some(v) = self.viewport {
            self.scroll_to(rows, v.first.saturating_add_signed(delta));
        }
    }

    pub(super) fn page(self, rows: &[Entry], selected: Option<usize>, down: bool) -> Option<usize> {
        let visible = self.visible(rows);
        let step = visible.len().saturating_sub(1).max(1);
        let enabled = |&i: &usize| rows[i].id != 0 && rows[i].enabled;
        if down {
            let target = selected.map_or(visible.end.saturating_sub(1), |i| i.saturating_add(step));
            (target..rows.len())
                .find(enabled)
                .or_else(|| (0..rows.len()).rev().find(enabled))
        } else {
            let target = selected.map_or(visible.start, |i| i.saturating_sub(step));
            (0..=target)
                .rev()
                .find(enabled)
                .or_else(|| (0..rows.len()).find(enabled))
        }
    }

    pub(super) fn reveal(&mut self, rows: &[Entry], index: usize) {
        let Some(v) = self.viewport else { return };
        if index < v.first {
            self.scroll_to(rows, index);
        } else if index >= v.end {
            let mut first = index;
            let mut space = v.capacity - self.row_height(&rows[index]);
            while first > 0 && self.row_height(&rows[first - 1]) <= space + 0.001 {
                space -= self.row_height(&rows[first - 1]);
                first -= 1;
            }
            self.scroll_to(rows, first);
        }
    }
}
