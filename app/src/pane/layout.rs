//! A single layout is shared by painting, hit testing, scrolling and keyboard navigation.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub viewport_width: f32,
    pub horizontal_limit: f32,
    pub content_top: f32,
    pub columns: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    pub icon_size: f32,
    pub text_scale: f32,
    pub icon_only: bool,
    pub visible_rows: usize,
    pub scroll_limit: Option<usize>,
    list_end_offset: f32,
}

pub const DESKTOP_ICON_SIZE: f32 = 48.0;

pub const HEADER: f32 = 40.0;
pub const HEADER_INSET: f32 = 6.0;
pub const LIST_HEADER: f32 = 28.0;
pub const LIST_ROW: f32 = 32.0;
pub const LIST_CELL_WIDTH: f32 = 396.0;
const LIST_ICON_SIZE: f32 = 20.0;
// Match the space above and below a 20 DIP icon in the 30 DIP row highlight.
pub(super) const LIST_ICON_INSET: f32 = 5.0;

/// Relative boundaries for name, type, modified date, size, and the right edge.
pub fn list_columns(width: f32) -> [f32; 5] {
    let icon = (LIST_ICON_SIZE + 2.0 * LIST_ICON_INSET).min(width * 0.2);
    let content = (width - icon).max(0.0);
    let modified = (content * 0.33).clamp(90.0, 150.0).min(content * 0.34);
    let kind = (content * 0.20).clamp(60.0, 120.0).min(content * 0.22);
    let size = (content * 0.18).clamp(56.0, 80.0).min(content * 0.22);
    [
        icon,
        width - modified - kind - size,
        width - modified - size,
        width - size,
        width,
    ]
}
// Label top relative to the icon-size baseline, shared by paint and geometry.
pub const LABEL_OFFSET: f32 = 6.0;
pub const PADDING: f32 = 12.0;
pub const HEADER_BUTTON_SIZE: f32 = HEADER - HEADER_INSET * 2.0;
pub const HEADER_BUTTON_STEP: f32 = HEADER_BUTTON_SIZE + 4.0;
pub const HEADER_BUTTONS_WIDTH: f32 = HEADER_INSET + HEADER_BUTTON_STEP + HEADER_BUTTON_SIZE;

pub fn header_right_buttons_width(groups: usize) -> f32 {
    match groups {
        0 => 0.0,
        count => HEADER_BUTTONS_WIDTH + (count - 1) as f32 * HEADER_BUTTON_STEP * 2.0,
    }
}

// GridPosition stores a u32 per axis. Keep even a restored, oversized
// viewport addressable when a drop is flattened to a slot on x64.
fn grid_columns(width: f32, cell_width: f32) -> usize {
    let count = ((width - PADDING * 2.0) / cell_width).floor().max(1.0) as usize;
    count.min((u32::MAX as usize).saturating_add(1))
}

/// Shared grid metrics for rendering and the first desktop pane.
pub fn desktop_grid(width: f32, height: f32, icon_size: f32, grid_scale: f32, display: luciddesk_core::IconDisplay) -> Grid {
    let factor = if display.icon_only { 1.0 } else { grid_scale / 100.0 };
    let mut grid = Grid::system(width, height, icon_size, (88.0, 96.0));
    if display.icon_only {
        // The cell follows the chosen icon size, so small/medium/large also change the footprint.
        grid.icon_size *= display.size.pixels() / DESKTOP_ICON_SIZE;
        grid.cell_width = grid.icon_size + 40.0;
        grid.cell_height = grid.cell_width;
    }
    grid.cell_width *= factor;
    grid.cell_height *= factor;
    grid.icon_size *= factor;
    grid.text_scale = factor;
    grid.icon_only = display.icon_only;
    grid.columns = grid_columns(width, grid.cell_width);
    grid.visible_rows = ((height - grid.content_top - PADDING) / grid.cell_height).floor().max(1.0) as usize;
    grid
}

pub fn title_area(width: f32) -> (f32, f32) {
    // Relax the left margin gradually on narrow panes. Switching between two
    // layouts at a fixed width makes the title grow while the pane shrinks.
    let right = width - HEADER_BUTTONS_WIDTH - 4.0;
    let left = ((width - 80.0) / 2.0).clamp(14.0, HEADER_BUTTONS_WIDTH + 4.0);
    (left, (right - left).max(1.0))
}

pub fn header_button_x(width: f32, button: usize) -> f32 {
    if button >= 2 {
        return HEADER_INSET + (button - 2) as f32 * HEADER_BUTTON_STEP;
    }
    // Visual order: collapse, menu.
    width - HEADER_BUTTONS_WIDTH + button as f32 * HEADER_BUTTON_STEP
}

pub fn header_button(width: f32, x: f32, y: f32) -> Option<usize> {
    if !(HEADER_INSET..HEADER - HEADER_INSET).contains(&y) {
        return None;
    }
    (0..2).find(|&button| {
        let left = header_button_x(width, button);
        (left..left + HEADER_BUTTON_SIZE).contains(&x)
    })
}

impl Grid {
    /// Center the fitted image inside its icon slot, relative to the cell.
    pub(super) fn icon_origin(self, list: bool, width: f32, height: f32) -> (f32, f32) {
        if list {
            (LIST_ICON_INSET + (self.icon_size - width) * 0.5, (self.cell_height - height) * 0.5)
        } else {
            ((self.cell_width - width) * 0.5, self.icon_top() + (self.icon_size - height) * 0.5)
        }
    }

    /// Use the same selection rectangle for a measured label and its hit test.
    pub(super) fn label_bounds(self, x: f32, y: f32, text_height: f32) -> luciddesk_core::RectDip {
        luciddesk_core::RectDip {
            x,
            y,
            width: self.cell_width,
            height: super::theme::selection_height(self.icon_size, text_height, self.cell_height),
        }
    }

    /// Icon offset shared by painting and drag previews.
    pub fn icon_top(self) -> f32 {
        if self.icon_only {
            (self.cell_height - self.icon_size) / 2.0
        } else { 2.0 }
    }

    pub fn list(width: f32, height: f32, top: f32) -> Self {
        let available = (height - top - PADDING).max(0.0);
        let visible_rows = (available / LIST_ROW).floor().max(1.0) as usize;
        Self {
            viewport_width: width,
            horizontal_limit: 0.0,
            content_top: top,
            columns: 1,
            cell_width: (width - PADDING * 2.0).max(1.0),
            cell_height: LIST_ROW,
            icon_size: LIST_ICON_SIZE,
            text_scale: 1.0,
            icon_only: false,
            visible_rows,
            scroll_limit: None,
            list_end_offset: (available - visible_rows as f32 * LIST_ROW).max(0.0),
        }
    }
    pub fn system(width: f32, height: f32, icon_size: f32, spacing: (f32, f32)) -> Self {
        let cell_width = spacing.0.max(icon_size + 16.0);
        let cell_height = spacing.1.max(icon_size + 34.0);
        Self {
            viewport_width: width,
            horizontal_limit: 0.0,
            content_top: HEADER + PADDING,
            scroll_limit: None,
            list_end_offset: 0.0,
            columns: grid_columns(width, cell_width),
            cell_width,
            cell_height,
            icon_size,
            text_scale: 1.0,
            icon_only: false,
            visible_rows: ((height - HEADER - PADDING * 2.0) / cell_height)
                .floor()
                .max(1.0) as usize,
        }
    }
    pub fn origin_at(self, scroll: f32, count: usize) -> f32 {
        let from = self.row_origin(scroll.floor() as usize, count);
        let to = self.row_origin(scroll.ceil() as usize, count);
        from + (to - from) * scroll.fract()
    }
    fn row_origin(self, scroll: usize, count: usize) -> f32 {
        // At the end, expose part of the preceding row instead of leaving
        // the unused fraction of the viewport below the last item.
        if self.list_end_offset > 0.0 && scroll != 0 && scroll == self.max_scroll(count) {
            self.content_top + self.list_end_offset
        } else {
            self.content_top
        }
    }

    #[allow(clippy::cast_precision_loss)]
    pub fn cell(self, index: usize, scroll: usize, count: usize) -> (f32, f32) {
        (
            PADDING + (index % self.columns) as f32 * self.cell_width,
            self.row_origin(scroll, count) + ((index / self.columns) as f32 - scroll as f32) * self.cell_height,
        )
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn hit(self, x: f32, y: f32, scroll: f32, count: usize) -> Option<usize> {
        if !x.is_finite() || !y.is_finite() || !scroll.is_finite() || x < PADDING || y < self.content_top {
            return None;
        }
        let column = ((x - PADDING) / self.cell_width).floor() as usize;
        if column >= self.columns {
            return None;
        }
        let origin = self.origin_at(scroll, count);
        let row = ((y - origin) / self.cell_height + scroll).floor() as usize;
        let index = row.checked_mul(self.columns)?.checked_add(column)?;
        (index < count).then_some(index)
    }

    /// Candidate cells intersecting a vertical viewport; callers retain exact clipping.
    pub fn visible_indices(self, scroll: usize, top: f32, bottom: f32, count: usize) -> std::ops::Range<usize> {
        let origin = self.row_origin(scroll, count);
        let first = ((top - origin) / self.cell_height + scroll as f32).floor().max(0.0) as usize;
        let end = ((bottom - origin) / self.cell_height + scroll as f32).ceil().max(0.0) as usize;
        let start = first.saturating_mul(self.columns).min(count);
        start..end.saturating_mul(self.columns).min(count).max(start)
    }

    pub fn max_scroll(self, count: usize) -> usize {
        if let Some(limit) = self.scroll_limit {
            return limit;
        }
        count
            .div_ceil(self.columns)
            .saturating_sub(self.visible_rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shrinking_title_space_is_continuous_across_dpi_and_icon_thresholds() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for icon_width in [0.0_f32, 24.0] {
                let mut previous = f32::MAX;
                for pixels in (112..=900).rev() {
                    let (_, area) = title_area(pixels as f32 / scale);
                    let available = (area - icon_width).max(1.0);
                    assert!(available <= previous, "shrinking must not reveal more text");
                    if previous != f32::MAX {
                        assert!(previous - available <= 1.0 / scale + 0.001);
                    }
                    previous = available;
                }
            }
        }
    }
    #[test]
    fn hit_rejects_unrepresentable_grid_cells() {
        let grid = Grid::system(500.0, 260.0, 48.0, (88.0, 96.0));
        for (x, y, scroll) in [(20.0, f32::MAX, 0.0), (f32::NAN, 100.0, 0.0), (20.0, 100.0, f32::INFINITY)] {
            assert_eq!(grid.hit(x, y, scroll, 12), None);
        }
    }

    #[test]
    fn resize_reflows_and_hit_testing_tracks_scrolled_rows() {
        let wide = Grid::system(500.0, 260.0, 48.0, (88.0, 96.0));
        let narrow = Grid::system(290.0, 260.0, 48.0, (88.0, 96.0));
        assert_eq!(wide.columns, 5);
        assert_eq!(narrow.columns, 3);
        let (x, y) = narrow.cell(7, 1, 12);
        assert_eq!(narrow.hit(x + 20.0, y + 20.0, 1.0, 12), Some(7));
        assert_eq!(narrow.hit(20.0, 20.0, 0.0, 12), None);
        assert_eq!(narrow.hit(280.0, 60.0, 0.0, 12), None);
        assert_eq!(narrow.max_scroll(12), 2);
    }

    #[test]
    fn list_scroll_end_uses_partial_row_space_above_the_last_row() {
        let top = HEADER + LIST_HEADER;
        let count = 11;
        for height in [208.0, 214.0, 236.0] {
            let grid = Grid::list(420.0, height, top);
            let end = grid.max_scroll(count);
            let last_bottom = grid.cell(count - 1, end, count).1 + LIST_ROW;
            assert_eq!(last_bottom, height - PADDING);
            assert_eq!(grid.hit(20.0, last_bottom - 1.0, end as f32, count), Some(count - 1));
            assert_eq!(grid.hit(20.0, last_bottom, end as f32, count), None);
            assert_eq!(grid.hit(20.0, top - 1.0, end as f32, count), None);
            let first = if height == 208.0 { end } else { end - 1 };
            assert_eq!(grid.hit(20.0, top, end as f32, count), Some(first));
            assert_eq!(grid.visible_indices(end, top, last_bottom, count), first..count);
            assert_eq!(grid.cell(end - 1, end - 1, count).1, top);
            assert_eq!(grid.cell(0, grid.max_scroll(3), 3).1, top);
        }
    }

    #[test]
    fn icon_only_cells_grow_with_the_icon_size() {
        use luciddesk_core::{IconDisplay, IconSize};
        let mut previous = 0.0;
        for size in [IconSize::Small, IconSize::Medium, IconSize::Large] {
            let display = IconDisplay { icon_only: true, size };
            let grid = desktop_grid(420.0, 300.0, DESKTOP_ICON_SIZE, 150.0, display);
            assert_eq!(grid.icon_size, size.pixels());
            assert_eq!(grid.cell_width, size.pixels() + 40.0);
            assert_eq!(grid.cell_height, grid.cell_width);
            assert!(grid.cell_width > previous);
            previous = grid.cell_width;
        }
        let display = IconDisplay { icon_only: false, size: IconSize::Large };
        let grid = desktop_grid(420.0, 300.0, DESKTOP_ICON_SIZE, 100.0, display);
        assert_eq!(grid.icon_size, DESKTOP_ICON_SIZE);
        assert_eq!(grid.cell_width, 88.0);
    }

    #[test]
    fn header_buttons_keep_symmetric_outer_margins_and_uniform_group_spacing() {
        let width = 420.0;
        let back_left = header_button_x(width, 2);
        let home_left = header_button_x(width, 3);
        let collapse_left = header_button_x(width, 0);
        let menu_left = header_button_x(width, 1);

        assert_eq!(back_left, HEADER_INSET);
        assert_eq!(width - (menu_left + HEADER_BUTTON_SIZE), HEADER_INSET);
        assert_eq!(home_left - (back_left + HEADER_BUTTON_SIZE), 4.0);
        assert_eq!(menu_left - (collapse_left + HEADER_BUTTON_SIZE), 4.0);

        let (title_left, title_width) = title_area(width);
        assert_eq!(title_left, HEADER_BUTTONS_WIDTH + 4.0);
        assert_eq!(width - (title_left + title_width), HEADER_BUTTONS_WIDTH + 4.0);

        assert_eq!(header_right_buttons_width(0), 0.0);
        assert_eq!(header_right_buttons_width(1), HEADER_BUTTONS_WIDTH);
        assert_eq!(header_right_buttons_width(2), HEADER_BUTTONS_WIDTH + HEADER_BUTTON_STEP * 2.0);
    }
}

/// Resize freely, snapping within 8 DIP of whole cells while retaining the opposite edge.
/// Account for header,
/// padding and physical-pixel rounding at fractional DPI.
pub fn resize_pane(
    rect: &mut windows_sys::Win32::Foundation::RECT,
    edge: u32,
    cell: (f32, f32),
    scale: f32,
    collapsed: bool,
    row_contents: &[f32],
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let extent = |pixels: i32, step: f32, inset: f32| {
        let cells = ((pixels as f32 / scale - inset) / step).round().max(1.0);
        let minimum = ((inset + step) * scale).ceil() as i32;
        let proposed = pixels.max(minimum);
        let snapped = ((inset + cells * step) * scale).ceil() as i32;
        if (proposed - snapped).abs() as f32 <= 8.0 * scale {
            snapped
        } else {
            proposed
        }
    };
    if matches!(
        edge,
        WMSZ_LEFT | WMSZ_RIGHT | WMSZ_TOPLEFT | WMSZ_TOPRIGHT | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT
    ) {
        let width = extent(rect.right - rect.left, cell.0, PADDING * 2.0);
        if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
            rect.left = rect.right - width;
        } else {
            rect.right = rect.left + width;
        }
    }
    if matches!(
        edge,
        WMSZ_TOP | WMSZ_BOTTOM | WMSZ_TOPLEFT | WMSZ_TOPRIGHT | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT
    ) {
        let height = if collapsed {
            (HEADER * scale).ceil() as i32
        } else if row_contents.is_empty() {
            extent(rect.bottom - rect.top, cell.1, HEADER + PADDING * 2.0)
        } else {
            snap_content_height(rect.bottom - rect.top, cell.1, row_contents, scale)
        };
        if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
            rect.top = rect.bottom - height;
        } else {
            rect.bottom = rect.top + height;
        }
    }
}

#[cfg(test)]
mod resize_tests {
    use super::*;
    use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};

    #[test]
    fn every_resize_edge_preserves_anchor_and_snaps_at_fractional_dpi() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for edge in [
                WMSZ_LEFT,
                WMSZ_RIGHT,
                WMSZ_TOP,
                WMSZ_BOTTOM,
                WMSZ_TOPLEFT,
                WMSZ_TOPRIGHT,
                WMSZ_BOTTOMLEFT,
                WMSZ_BOTTOMRIGHT,
            ] {
                let mut r = RECT {
                    left: -500,
                    top: -200,
                    right: -500 + (293.0 * scale) as i32,
                    bottom: -200 + (259.0 * scale) as i32,
                };
                let old = r;
                resize_pane(&mut r, edge, (88.0, 96.0), scale, false, &[]);
                if !matches!(edge, WMSZ_TOP | WMSZ_BOTTOM) {
                    assert_eq!(
                        r.right - r.left,
                        ((24.0 + 3.0 * 88.0) * scale).ceil() as i32
                    );
                    if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
                        assert_eq!(r.right, old.right);
                    } else {
                        assert_eq!(r.left, old.left);
                    }
                } else {
                    assert_eq!((r.left, r.right), (old.left, old.right));
                }
                if !matches!(edge, WMSZ_LEFT | WMSZ_RIGHT) {
                    assert_eq!(
                        r.bottom - r.top,
                        ((64.0 + 2.0 * 96.0) * scale).ceil() as i32
                    );
                    if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
                        assert_eq!(r.bottom, old.bottom);
                    } else {
                        assert_eq!(r.top, old.top);
                    }
                } else {
                    assert_eq!((r.top, r.bottom), (old.top, old.bottom));
                }
            }
            // Away from the grid, retain the exact requested size. Moving beyond
            // the capture distance releases the snap instead of forcing another cell.
            for width in [268.0, 308.0, 332.0] {
                let mut free = RECT {
                    left: -100,
                    top: -50,
                    right: -100 + (width * scale) as i32,
                    bottom: -50 + (281.0 * scale) as i32,
                };
                let original = free;
                resize_pane(&mut free, WMSZ_BOTTOMRIGHT, (88.0, 96.0), scale, false, &[]);
                assert_eq!(
                    (free.left, free.top, free.right, free.bottom),
                    (original.left, original.top, original.right, original.bottom)
                );
            }
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            };
            resize_pane(&mut r, WMSZ_BOTTOMRIGHT, (88.0, 96.0), scale, false, &[]);
            let grid = Grid::system(
                r.right as f32 / scale,
                r.bottom as f32 / scale,
                48.0,
                (88.0, 96.0),
            );
            assert_eq!((grid.columns, grid.visible_rows), (1, 1));
            assert_eq!(r.right, (112.0 * scale).ceil() as i32);
            assert_eq!(r.bottom, (160.0 * scale).ceil() as i32);
            resize_pane(&mut r, WMSZ_BOTTOM, (88.0, 96.0), scale, true, &[]);
            assert_eq!(r.bottom, (HEADER * scale).ceil() as i32);
        }
    }
}

/// Row bounds shared by manual resizing and control-plan fitting (logical DPI).
pub fn icon_row_height<'a>(grid: Grid, labels: impl Iterator<Item = &'a str>) -> f32 {
    if grid.icon_only { return grid.cell_height; }
    let mut height = grid.icon_size + LABEL_OFFSET + 1.0;
    let maximum = super::theme::selection_height(grid.icon_size, f32::INFINITY, grid.cell_height);
    for text in labels {
        let text_height = super::label::scaled_content_height(
            text, grid.cell_width.round() as u32, 96, grid.text_scale,
        );
        height = height.max(super::theme::selection_height(
            grid.icon_size, text_height, grid.cell_height,
        ));
        if height >= maximum {
            break;
        }
    }
    height
}

pub fn pane_minimum(cell: (f32, f32), collapsed: bool, tabbed: bool, first_row: Option<f32>) -> (f32, f32) {
    ((cell.0 + PADDING * 2.0).max(if tabbed { luciddesk_core::RectDip::MIN_WIDTH } else { 0.0 }),
     if collapsed { HEADER } else { HEADER + PADDING * 2.0 + first_row.unwrap_or(cell.1) })
}

pub fn icon_width(columns: usize, grid: Grid, tabbed: bool) -> f32 {
    let minimum = pane_minimum((grid.cell_width, grid.cell_height), false, tabbed, None).0;
    let columns = columns.max(((minimum - PADDING * 2.0) / grid.cell_width).ceil() as usize);
    PADDING * 2.0 + columns as f32 * grid.cell_width
}

pub fn pane_content_height(rows: usize, step: f32, content: &[f32]) -> f32 {
    let last = content.get(rows.saturating_sub(1)).copied().unwrap_or(step);
    pane_content_height_with_last_row(rows, step, last)
}

pub(super) fn pane_content_height_with_last_row(rows: usize, step: f32, last: f32) -> f32 {
    HEADER + PADDING * 2.0 + rows.saturating_sub(1) as f32 * step + last
}

fn snap_content_height(pixels: i32, step: f32, content: &[f32], scale: f32) -> i32 {
    let minimum = (pane_content_height(1, step, content) * scale).ceil() as i32;
    let proposed = pixels.max(minimum);
    let estimated = ((proposed as f32 / scale - HEADER - PADDING * 2.0) / step)
        .floor()
        .max(0.0) as usize
        + 1;
    let nearest = (estimated.saturating_sub(1).max(1)..=estimated + 1)
        .map(|rows| (pane_content_height(rows, step, content) * scale).ceil() as i32)
        .min_by_key(|height| (height - proposed).abs())
        .unwrap_or(proposed);
    if (nearest - proposed).abs() as f32 <= 8.0 * scale {
        nearest
    } else {
        proposed
    }
}

/// A row cannot exceed its cell. Only the partially visible row at the
/// bottom can change the page size, and only the final row can change the
/// last page. Avoid measuring two full pages of labels on every scroll.
pub(super) fn icon_page(
    grid: Grid,
    count: usize,
    scroll: usize,
    available: f32,
    mut measure: impl FnMut(usize) -> f32,
) -> (usize, usize) {
    let available = available + 0.01;
    let whole = (available / grid.cell_height) as usize;
    let start = scroll.min(count.saturating_sub(1));
    let visible = whole.min(count - start).max(1);
    let limit = count.saturating_sub(whole.max(1));
    let bottom = whole as f32 * grid.cell_height;
    let minimum_height = grid.icon_size + LABEL_OFFSET + 1.0;
    if whole == 0 || limit == 0 || grid.icon_only || bottom + minimum_height > available
    {
        return (visible, limit);
    }

    let last_fits = bottom + measure(count - 1) <= available;
    let next = start + visible;
    let extra = next < count && if next == count - 1 {
        last_fits
    } else {
        bottom + measure(next) <= available
    };
    (visible + usize::from(extra), limit - usize::from(last_fits))
}

#[cfg(test)]
pub fn fitting_rows(content: &[f32], step: f32, available: f32) -> usize {
    content
        .iter()
        .enumerate()
        .take_while(|(index, height)| *index as f32 * step + **height <= available + 0.01)
        .count()
        .max(1)
}

#[cfg(test)]
mod content_tests {
    use super::*;
    #[test]
    fn only_partial_rows_need_measurement_even_on_large_pages() {
        let grid = Grid::system(800.0, 600.0, 48.0, (88.0, 96.0));
        let rows = [75.0, 94.0, 55.0, 87.0, 94.0, 74.0];
        for height in -1..=600 {
            for scroll in 0..=rows.len() {
                let mut measured = Vec::new();
                let available = height as f32;
                let page = icon_page(grid, rows.len(), scroll, available, |row| {
                    assert!(!measured.contains(&row));
                    measured.push(row);
                    rows[row]
                });
                let step = grid.cell_height;
                let visible = fitting_rows(&rows[scroll.min(rows.len() - 1)..], step, available);
                let limit = (0..rows.len()).find(|&start| {
                    fitting_rows(&rows[start..], step, available) >= rows.len() - start
                }).unwrap();
                assert_eq!(page, (visible, limit));
                assert!(measured.len() <= 2);
            }
        }
        let page = icon_page(grid, 100_000, 0, 96.0 * 1000.0, |_| unreachable!());
        assert_eq!(page, (1000, 99_000));
    }

    #[test]
    fn last_row_gap_is_removed_and_padding_can_shrink_before_scrolling() {
        let content = [85.0, 69.0, 85.0];
        let height = pane_content_height(3, 96.0, &content);
        assert_eq!(height, 341.0);
        assert_eq!(fitting_rows(&content, 96.0, height - HEADER - PADDING), 3);
        assert_eq!(
            fitting_rows(&content, 96.0, height - HEADER - PADDING - 11.0),
            3
        );
        assert_eq!(
            fitting_rows(&content, 96.0, height - HEADER - PADDING - 13.0),
            2
        );
        assert_eq!(pane_content_height(2, 96.0, &content), 229.0);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            assert_eq!(
                snap_content_height(((height + 5.0) * scale) as i32, 96.0, &content, scale),
                (height * scale).ceil() as i32
            );
        }
    }
}
