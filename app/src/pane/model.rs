//! Pane geometry shared by rendering, hit testing, dragging and resizing.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GeometryKey {
    items_address: usize,
    item_count: usize,
    icon_size_bits: u32,
    grid_scale_bits: u32,
    free_layout: bool,
    font_revision: u64,
    asset_font_revision: u64,
    default_font: &'static str,
    icon_only: bool,
    icon_display_bits: u32,
}
#[derive(Clone, Default)]
pub(super) struct GeometryCache {
    key: Option<GeometryKey>,
    width: f32,
    height: f32,
    columns: usize,
    heights: Vec<f32>,
    // Empty when the normal grid/list order already paints back to front.
    paint_order: Vec<usize>,
}

impl GeometryCache {
    fn item_at(&self, slot: usize) -> usize {
        self.paint_order.get(slot).copied().unwrap_or(slot)
    }
}

/// UI gestures retain horizontal position; loaded settings reset both axes.
#[derive(Clone, Copy)]
pub(super) enum GridScroll {
    PreserveHorizontal,
    ResetBoth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleEditing {
    pub target: Option<PanelId>,
    pub invalid: bool,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone)]
pub struct GroupModel {
    pub(super) monitor: Option<super::monitor::Preferences>,
    pub sort_orders: Rc<RefCell<HashMap<PanelId, (u8, bool)>>>,
    pub merge_preview: Vec<(PanelId, String)>,
    pub merge_occluded: bool,
    pub tabs: Vec<(PanelId, String)>,
    pub active_tab: PanelId,
    pub list_view: bool,
    pub icon_display: luciddesk_core::IconDisplay,
    pub fixed_grid: bool,
    pub free_layout: bool,
    pub folder_sort: (u8, bool),
    pub folder_columns: Option<[f32; 4]>,
    pub folder_visible_columns: u8,
    pub folder_columns_inherited: bool,
    pub folder_navigation: [bool; 2],
    pub folder: Option<std::path::PathBuf>,
    pub folder_status: Option<String>,
    /// Last folder snapshot copied or patched into this view.
    pub(super) folder_revision: u64,
    pub options: luciddesk_core::PaneOptions,
    pub app_theme: luciddesk_core::PanelTheme,
    pub theme: luciddesk_core::PanelTheme,
    pub dark: bool,

    pub hovered_item: Option<usize>,
    pub hovered_column: Option<usize>,
    pub scrollbar: super::scrollbar::State,
    pub focused: bool,
    pub auto_hide: bool,
    pub auto_hide_hover: bool,
    pub locked: bool,
    pub reveal: f32,
    pub hovered_tab: Option<PanelId>,
    pub hovered_button: Option<usize>,
    pub pressed_button: Option<usize>,
    pub backdrop: luciddesk_core::Backdrop,
    pub native_material: bool,
    /// Foreground of the last presented frame, shared with native inline editors.
    pub presented_light: Option<bool>,
    pub tab_style: PanelTabStyle,
    pub tab_underline_accent: bool,
    pub tab_left_aligned: bool,
    pub display: luciddesk_core::PanelDisplayOverrides,
    pub show_background: bool,
    pub(super) material_preview: Option<luciddesk_core::Backdrop>,
    pub title: String,
    pub items: Vec<Item>,
    pub(super) items_revision: u64,
    pub(super) image_revision: u64,
    pub icon_size: f32,
    // Keyboard focus may point to an unselected item after Ctrl+navigation.
    pub selected: Option<usize>,
    pub selection: std::collections::BTreeSet<usize>,
    pub selection_anchor: Option<usize>,
    pub renaming: Option<ShellIdentity>,
    pub title_editing: Option<TitleEditing>,
    // Free icons use whole DIPs; grid/list views use rows. Never persisted.
    pub scroll: usize,
    pub scroll_x: f32,
    pub(super) geometry_cache: RefCell<GeometryCache>,
    pub collapsed: bool,
    pub loading: bool,
}

impl GroupModel {
    pub(super) fn shortcut_arrows(&self) -> bool {
        interface_flags::SHORTCUT_ARROWS.resolve(self.display.shortcut_arrows)
    }

    pub(super) fn header_divider(&self) -> bool {
        interface_flags::HEADER_DIVIDER.resolve(self.display.header_divider)
    }

    /// A committed appearance supersedes any pending slider preview.
    pub(super) fn apply_appearance(
        &mut self, app_theme: luciddesk_core::PanelTheme, mode: luciddesk_core::PanelTheme,
        backdrop: luciddesk_core::Backdrop,
    ) {
        self.app_theme = app_theme;
        self.theme = mode;
        self.refresh_theme();
        self.backdrop = backdrop;
        self.material_preview = None;
    }

    pub(super) fn refresh_theme(&mut self) {
        self.dark = theme::is_dark(self.theme);
    }

    // The logical state changes before the first expansion frame is posted.
    // Until the last frame the HWND still reports a temporary height.
    pub(super) fn has_transient_height(&self) -> bool {
        self.collapsed || self.reveal < 1.0
    }

    pub(super) fn apply_options(
        &mut self,
        options: luciddesk_core::PaneOptions,
        previous: luciddesk_core::PaneOptions,
        scroll: GridScroll,
    ) {
        self.options = options;
        if !self.is_list() && options.grid_scale != previous.grid_scale {
            if matches!(scroll, GridScroll::ResetBoth) {
                self.scroll_x = 0.0;
            }
            self.scroll = 0;
            self.hovered_item = None;
        }
    }

    pub(super) fn show_header_actions(&self) -> bool {
        self.tabs.len() < 2 || self.tab_left_aligned
    }
    pub(super) fn header_button_x(&self, width: f32, button: usize) -> f32 {
        if self.tabs.len() > 1 && button >= 2 {
            let groups = 1 + usize::from(self.show_header_actions());
            width - layout::header_right_buttons_width(groups)
                + (button - 2) as f32 * layout::HEADER_BUTTON_STEP
        } else {
            layout::header_button_x(width, button)
        }
    }
    pub(super) fn header_button_enabled(&self, button: usize) -> bool {
        match button {
            0 | 1 => self.show_header_actions(),
            2 | 3 => self.folder.is_some() && self.folder_navigation[button - 2],
            _ => true,
        }
    }

    pub(super) fn header_button(&self, width: f32, x: f32, y: f32) -> Option<usize> {
        layout::header_button(width, x, y).filter(|_| self.show_header_actions()).or_else(|| {
            if self.folder.is_none() || !(layout::HEADER_INSET..layout::HEADER - layout::HEADER_INSET).contains(&y) { return None; }
            (2..4).find(|&button| {
                let left = self.header_button_x(width, button);
                (left..left + layout::HEADER_BUTTON_SIZE).contains(&x)
            })
        })
    }

    pub(super) fn title_edit_bounds(&self, width: f32, target: Option<PanelId>) -> luciddesk_core::RectDip {
        if self.tabs.len() > 1 {
            let target = target
                .or_else(|| self.title_editing.and_then(|editing| editing.target))
                .unwrap_or(self.active_tab);
            if let Some((_, rect)) = super::tabs::strip(self, width)
                .into_iter()
                .find(|(id, _)| *id == target)
            {
                return rect;
            }
        }
        let (mut left, mut space) = layout::title_area(width);
        if self.folder.is_some() {
            let nav_reserve = layout::HEADER_BUTTONS_WIDTH + 4.0;
            space = (space - (nav_reserve - left).max(0.0)).max(1.0);
            left = left.max(nav_reserve);
        }
        let inset = layout::HEADER_INSET;
        luciddesk_core::RectDip {
            x: left,
            y: inset,
            width: space,
            height: layout::HEADER - inset * 2.0,
        }
    }

    pub(super) fn is_list(&self) -> bool {
        self.list_view
    }
    pub(super) fn list_columns(&self, width: f32) -> [f32; 5] {
        if self.folder.is_some() {
            super::columns::visible_bounds(width, self.folder_columns, self.folder_visible_columns)
        } else {
            [32.0, width, width, width, width]
        }
    }
    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
        self.selection.clear();
        self.selection_anchor = None;
    }

    pub(super) fn select_item(&mut self, index: usize, ctrl: bool, shift: bool) {
        if index >= self.items.len() {
            return;
        }
        if shift {
            let anchor = self
                .selection_anchor
                .or(self.selected)
                .unwrap_or(index)
                .min(self.items.len() - 1);
            if !ctrl {
                self.selection.clear();
            }
            self.selection.extend(anchor.min(index)..=anchor.max(index));
            self.selection_anchor = Some(anchor);
        } else {
            if ctrl {
                if !self.selection.remove(&index) {
                    self.selection.insert(index);
                }
            } else {
                self.selection.clear();
                self.selection.insert(index);
            }
            self.selection_anchor = Some(index);
        }
        self.selected = Some(index);
    }

    pub(super) fn select_all(&mut self) {
        self.selection = (0..self.items.len()).collect();
        if !self.items.is_empty() {
            self.selected = Some(self.selected.unwrap_or(0).min(self.items.len() - 1));
            self.selection_anchor = self.selected;
        } else {
            self.clear_selection();
        }
    }

    pub(super) fn selected_identity_refs(&self) -> impl Iterator<Item = &ShellIdentity> {
        self.selection
            .iter()
            .filter_map(|&index| self.items.get(index))
            .map(|item| &item.identity)
    }

    pub(super) fn selected_identities(&self) -> Vec<ShellIdentity> {
        self.selected_identity_refs().cloned().collect()
    }

    pub(super) fn replace_items(&mut self, items: Vec<Item>) {
        let focus = self
            .selected
            .and_then(|i| self.items.get(i))
            .map(|i| i.identity.clone());
        let anchor = self
            .selection_anchor
            .and_then(|i| self.items.get(i))
            .map(|i| i.identity.clone());
        // Borrow identities while remapping; avoid cloning paths and an O(items × selection) scan.
        let identities: std::collections::HashSet<_> = self.selection.iter()
            .filter_map(|&index| self.items.get(index).map(|item| &item.identity)).collect();
        let selection = items.iter().enumerate()
            .filter_map(|(index, item)| identities.contains(&item.identity).then_some(index)).collect();
        let same_geometry = self.items.len() == items.len() && self.items.iter().zip(&items).all(|(old, new)|
            old.label == new.label && old.details.grid_position == new.details.grid_position && old.details.free_position == new.details.free_position
                && old.details.free_layer == new.details.free_layer);
        let cache = self.geometry_cache.get_mut();
        if same_geometry {
            if let Some(key) = &mut cache.key { key.items_address = items.as_ptr() as usize; }
        } else { cache.key = None; }
        self.items = items;
        self.folder_revision = 0;
        self.items_revision = self.items_revision.wrapping_add(1);
        self.selected =
            focus.and_then(|identity| self.items.iter().position(|i| i.identity == identity));
        self.selection_anchor =
            anchor.and_then(|identity| self.items.iter().position(|i| i.identity == identity));
        self.selection = selection;
    }

    fn icon_grid(&self, width: f32, height: f32) -> layout::Grid {
        layout::desktop_grid(width, height, self.icon_size, self.options.grid_scale, self.icon_display)
    }
    pub(super) fn resize_cell(&self) -> (f32, f32) {
        if self.is_list() {
            return (layout::LIST_CELL_WIDTH, layout::LIST_ROW);
        }
        let grid = self.icon_grid(0.0, 0.0);
        (grid.cell_width, grid.cell_height)
    }

    fn geometry(&self) -> std::cell::Ref<'_, GeometryCache> {
        let key = GeometryKey {
            items_address: self.items.as_ptr() as usize,
            item_count: self.items.len(),
            icon_size_bits: self.icon_size.to_bits(),
            grid_scale_bits: self.options.grid_scale.to_bits(),
            free_layout: self.free_layout,
            font_revision: fonts::revision(),
            asset_font_revision: assets::font_revision(),
            default_font: crate::i18n::default_font(),
            icon_only: self.icon_display.icon_only,
            icon_display_bits: self.icon_display.size.pixels().to_bits(),
        };
        if self.geometry_cache.borrow().key != Some(key) {
            let grid = self.icon_grid(0.0, 0.0);
            let mut cached = GeometryCache { key: Some(key), columns: 1, ..Default::default() };
            for item in &self.items {
                if let Some(p) = item.details.grid_position { cached.columns = cached.columns.max(p.column as usize + 1); }
                if self.free_layout {
                    let height = layout::icon_row_height(grid, [item.label.as_str()].into_iter());
                    cached.heights.push(height);
                    if let Some(p) = item.details.free_position {
                        cached.width = cached.width.max(p.x + grid.cell_width);
                        cached.height = cached.height.max(p.y + height);
                    }
                } else if let Some(p) = item.details.grid_position {
                    cached.width = cached.width.max((p.column as f32 + 1.0) * grid.cell_width);
                }
            }
            if self.free_layout && !self.items.is_sorted_by_key(|item| item.details.free_layer) {
                cached.paint_order = (0..self.items.len()).collect();
                cached.paint_order.sort_by_key(|&index| self.items[index].details.free_layer);
            }
            *self.geometry_cache.borrow_mut() = cached;
        }
        self.geometry_cache.borrow()
    }
    fn free_height(&self) -> f32 { self.geometry().height }
    fn row_content(&self, grid: layout::Grid, row: usize) -> f32 {
        if self.fixed_grid && !self.is_list() {
            let first = self.items.partition_point(|i| i.details.grid_position.map_or(0, |p| p.row as usize) < row);
            let last = self.items.partition_point(|i| i.details.grid_position.map_or(0, |p| p.row as usize) <= row);
            return layout::icon_row_height(grid, self.items[first..last].iter().map(|i| i.label.as_str()));
        }
        let start = row * grid.columns;
        layout::icon_row_height(grid,
            self.items[start..(start + grid.columns).min(self.items.len())].iter().map(|item| item.label.as_str()))
    }

    pub(super) fn minimum_row_content(&self, grid: layout::Grid) -> Option<f32> {
        if self.collapsed { return None; }
        if self.free_layout && !self.is_list() {
            return Some(layout::icon_row_height(grid, self.items.iter().map(|i| i.label.as_str())));
        }
        if self.is_list() { return (self.scroll < self.items.len()).then_some(layout::LIST_ROW); }
        (self.scroll < self.content_rows(grid)).then(|| self.row_content(grid, self.scroll))
    }

    #[cfg(test)]
    pub(super) fn row_contents(&self, grid: layout::Grid) -> Vec<f32> {
        if self.free_layout && !self.is_list() { return vec![layout::icon_row_height(grid, self.items.iter().map(|i| i.label.as_str()))]; }
        if self.is_list() { return vec![layout::LIST_ROW; self.items.len()]; }
        (0..self.content_rows(grid)).map(|row| self.row_content(grid, row)).collect()
    }
    pub(super) fn resize_rows(&self, grid: layout::Grid, height: f32) -> Vec<f32> {
        let count = self.content_rows(grid);
        let start = self.scroll.min(count.saturating_sub(1));
        let needed = ((height - layout::HEADER - layout::PADDING * 2.0) / grid.cell_height) as usize;
        (start..count.min(start.saturating_add(needed.saturating_add(2))))
            .map(|row| self.row_content(grid, row)).collect()
    }

    pub(super) fn grid(&self, width: f32, height: f32) -> layout::Grid {
        if self.is_list() {
            let top = layout::HEADER
                + if self.folder.is_some() { layout::LIST_HEADER } else { layout::PADDING };
            return layout::Grid::list(width, height, top);
        }
        let height = height - self.horizontal_inset(width);
        let mut grid = self.icon_grid(width, height);
        grid.horizontal_limit = self.horizontal_max(width);
        if self.fixed_grid {
            grid.columns = grid.columns.max(self.geometry().columns);
        }
        if self.free_layout {
            let available = (height - grid.content_top - layout::PADDING).max(1.0);
            grid.scroll_limit = Some((self.free_height() - available).ceil().max(0.0) as usize);
            grid.visible_rows = available.floor().max(1.0) as usize;
            return grid;
        }
        if !self.items.is_empty() {
            let count = self.content_rows(grid);
            let available = height - layout::HEADER - layout::PADDING;
            let (visible, limit) = layout::icon_page(grid, count, self.scroll, available, |row| {
                self.row_content(grid, row)
            });
            grid.visible_rows = visible;
            grid.scroll_limit = Some(limit);
        }
        grid
    }
    pub(super) fn visual_scroll(&self) -> f32 {
        self.scrollbar.presented.unwrap_or(self.scroll as f32)
    }

    /// Translate target-space cells to the frame currently being drawn or hit-tested.
    pub(super) fn content_shift(&self, grid: layout::Grid, visual: f32) -> f32 {
        let delta = self.scroll as f32 - visual;
        if self.free_layout && !self.is_list() { return delta; }
        let mut dy = delta * grid.cell_height;
        if self.is_list() {
            let count = self.items.len();
            dy += grid.origin_at(visual, count) - grid.origin_at(self.scroll as f32, count);
        }
        dy
    }

    pub(super) fn visual_cell(&self, grid: layout::Grid, index: usize) -> (f32, f32) {
        let (x, y) = self.cell(grid, index);
        (x, y + self.content_shift(grid, self.visual_scroll()))
    }

    pub(super) fn cell(&self, grid: layout::Grid, index: usize) -> (f32, f32) {
        if self.free_layout && !self.is_list() {
            if let Some(p) = self.items[index].details.free_position {
                return (layout::PADDING + p.x - self.scroll_x.clamp(0.0, grid.horizontal_limit), grid.content_top + p.y - self.scroll as f32);
            }
        }
        if self.fixed_grid && !self.is_list() {
            if let Some(p) = self.items[index].details.grid_position {
                return (layout::PADDING + p.column as f32 * grid.cell_width - self.scroll_x.clamp(0.0, grid.horizontal_limit),
                    grid.content_top + (f64::from(p.row) - self.scroll as f64) as f32 * grid.cell_height);
            }
        }
        grid.cell(index, self.scroll, self.items.len())
    }
    pub(super) fn content_rows(&self, grid: layout::Grid) -> usize {
        if self.free_layout && !self.is_list() { return (self.free_height() / grid.cell_height).ceil() as usize; }
        if self.fixed_grid && !self.is_list() {
            self.items.last().and_then(|i| i.details.grid_position).map_or(0, |p| p.row as usize + 1)
        } else { self.items.len().div_ceil(grid.columns) }
    }
    pub(super) fn horizontal_max(&self, width: f32) -> f32 {
        if !self.fixed_grid || self.is_list() { return 0.0; }
        (self.content_width() - width).max(0.0)
    }
    pub(super) fn horizontal_offset(&self, width: f32) -> f32 {
        self.scroll_x.clamp(0.0, self.horizontal_max(width))
    }
    pub(super) fn horizontal_inset(&self, width: f32) -> f32 {
        if self.horizontal_max(width) > 0.0 { 16.0 } else { 0.0 }
    }
    pub(super) fn content_width(&self) -> f32 { self.geometry().width + layout::PADDING * 2.0 }
    pub(super) fn visible_indices(&self, grid: layout::Grid, top: f32, bottom: f32) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let free = self.free_layout && !self.is_list();
        let range = if free { 0..self.items.len() }
        else if !self.fixed_grid || self.is_list() { grid.visible_indices(self.scroll, top, bottom, self.items.len()) }
        else {
            // Keep the scroll offset integral. The exclusive end of the last
            // row is one past u32::MAX, and f32 loses single rows above 2^24.
            let first = self.scroll.saturating_add_signed(((top - grid.content_top) / grid.cell_height).floor() as isize);
            let end = self.scroll.saturating_add_signed(((bottom - grid.content_top) / grid.cell_height).ceil() as isize);
            self.items.partition_point(|i| i.details.grid_position.is_some_and(|p| (p.row as usize) < first))..
                self.items.partition_point(|i| i.details.grid_position.is_some_and(|p| (p.row as usize) < end))
        };
        let geometry = free.then(|| self.geometry());
        range.filter_map(move |slot| {
            let Some(geometry) = geometry.as_ref() else { return Some(slot); };
            let index = geometry.item_at(slot);
            let (_, y) = self.cell(grid, index);
            (y < bottom && y + geometry.heights[index] > top).then_some(index)
        })
    }
    fn fixed_row_at(&self, grid: layout::Grid, y: f32) -> u32 {
        let scroll = self.scrollbar.presented.map_or(self.scroll as f64, f64::from);
        (scroll + f64::from((y - grid.content_top).max(0.0) / grid.cell_height)) as u32
    }

    /// Client DIPs to a drop destination. Free scroll is in DIPs; grid scroll is in rows.
    pub(super) fn drop_destination(&self, grid: layout::Grid, x: f32, y: f32,
        offset: luciddesk_core::PointDip) -> (usize, Option<luciddesk_core::PointDip>) {
        if self.free_layout && !self.is_list() {
            return (0, Some(luciddesk_core::PointDip::new(
                x - layout::PADDING + self.scroll_x.clamp(0.0, grid.horizontal_limit) - offset.x,
                y - grid.content_top + self.visual_scroll() - offset.y,
            )));
        }
        let at = if self.fixed_grid && !self.is_list() {
            let column = ((x - layout::PADDING + self.scroll_x.clamp(0.0, grid.horizontal_limit)) / grid.cell_width).floor().max(0.0) as usize;
            let row = self.fixed_row_at(grid, y) as usize;
            row * grid.columns + column.min(grid.columns - 1)
        } else {
            grid.hit(x, y, self.visual_scroll(), self.items.len()).unwrap_or(self.items.len())
        };
        (at, None)
    }

    pub(super) fn next_selection(&self, key: u16, grid: layout::Grid) -> Option<usize> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        if !self.fixed_grid || self.is_list() || self.selected.is_none() || matches!(key, VK_HOME | VK_END) {
            return keyboard::next_selection(key, self.selected, self.items.len(), grid.columns, grid.visible_rows);
        }
        let at = self.selected.filter(|&i| i < self.items.len())?;
        if self.free_layout {
            let (x, y) = self.cell(grid, at);
            let page = grid.visible_rows as f32;
            return (0..self.items.len()).filter_map(|i| {
                let (px, py) = self.cell(grid, i); let dx = px-x; let dy = py-y;
                let score = match key {
                    VK_LEFT if dx < 0.0 => (dy.abs(), -dx), VK_RIGHT if dx > 0.0 => (dy.abs(), dx),
                    VK_UP if dy < 0.0 => (dx.abs(), -dy), VK_DOWN if dy > 0.0 => (dx.abs(), dy),
                    VK_PRIOR if dy < 0.0 => ((dy+page).abs(), dx.abs()), VK_NEXT if dy > 0.0 => ((dy-page).abs(), dx.abs()),
                    _ => return None,
                }; Some((score, i))
            }).min_by(|a,b| a.0.0.total_cmp(&b.0.0).then_with(|| a.0.1.total_cmp(&b.0.1)).then(a.1.cmp(&b.1))).map(|(_, i)| i).or(Some(at));
        }
        let here = self.items.get(at)?.details.grid_position?;
        let page = grid.visible_rows.max(1) as i64;
        self.items.iter().enumerate().filter_map(|(index, item)| {
            let p = item.details.grid_position?;
            let dx = i64::from(p.column) - i64::from(here.column);
            let dy = i64::from(p.row) - i64::from(here.row);
            let score = match key {
                VK_LEFT if dx < 0 => (dy.abs(), -dx),
                VK_RIGHT if dx > 0 => (dy.abs(), dx),
                VK_UP if dy < 0 => (dx.abs(), -dy),
                VK_DOWN if dy > 0 => (dx.abs(), dy),
                VK_PRIOR if dy < 0 => ((dy + page).abs(), dx.abs()),
                VK_NEXT if dy > 0 => ((dy - page).abs(), dx.abs()),
                _ => return None,
            };
            Some((score, index))
        }).min().map(|(_, index)| index).or(Some(at))
    }
    pub(super) fn ensure_visible(&mut self, grid: layout::Grid, index: usize, scale: f32) {
        if index >= self.items.len() { return; }
        if self.fixed_grid && !self.is_list() {
            let (x, _) = self.cell(grid, index);
            let offset = self.scroll_x.clamp(0.0, grid.horizontal_limit);
            let right = grid.viewport_width - layout::PADDING;
            self.scroll_x = if x < layout::PADDING { offset + x - layout::PADDING }
                else if x + grid.cell_width > right { offset + x + grid.cell_width - right } else { offset };
            self.scroll_x = self.scroll_x.clamp(0.0, self.horizontal_max(grid.viewport_width));
        }
        if self.free_layout && !self.is_list() {
            let bounds = self.selection_bounds(grid,index,scale);
            let top = bounds.y - grid.content_top + self.scroll as f32;
            let bottom = top + bounds.height;
            let page = grid.visible_rows as f32;
            if top < self.scroll as f32 { self.scroll = top.floor().max(0.0) as usize; }
            else if bottom > self.scroll as f32 + page { self.scroll = (bottom-page).ceil().max(0.0) as usize; }
        } else {
            let row = self.item_row(grid,index); let rows = grid.visible_rows.max(1);
            if row < self.scroll { self.scroll = row; }
            else if row >= self.scroll.saturating_add(rows) { self.scroll = row-rows+1; }
        }
        self.scroll = self.scroll.min(grid.max_scroll(self.items.len()));
    }
    pub(super) fn item_row(&self, grid: layout::Grid, index: usize) -> usize {
        if self.free_layout && !self.is_list() { return self.items[index].details.free_position.map_or(0, |p| (p.y / grid.cell_height) as usize); }
        if self.fixed_grid && !self.is_list() { self.items[index].details.grid_position.map_or(0, |p| p.row as usize) }
        else { index / grid.columns }
    }
    pub(super) fn selection_bounds(&self, grid: layout::Grid, index: usize, scale: f32) -> RectDip {
        let (x, y) = self.cell(grid, index);
        if self.is_list() {
            return RectDip {
                x,
                y,
                width: grid.cell_width,
                height: grid.cell_height,
            };
        }
        if self.icon_display.icon_only {
            let inset = 2.0 * grid.text_scale;
            return RectDip {
                x: x + inset, y: y + inset,
                width: grid.cell_width - inset * 2.0,
                height: grid.cell_height - inset * 2.0,
            };
        }
        let height = label::scaled_content_height(
            &self.items[index].label,
            (grid.cell_width * scale).round() as u32,
            (96.0 * scale).round() as u32,
            grid.text_scale,
        ) / scale;
        grid.label_bounds(x, y, height)
    }

    pub(super) fn hit(&self, grid: layout::Grid, x: f32, y: f32, scale: f32) -> Option<usize> {
        if self.collapsed {
            return None;
        }
        let visual = self.visual_scroll();
        let target_y = y - self.content_shift(grid, visual);
        let contains = |index| {
            let r = self.selection_bounds(grid, index, scale);
            x >= r.x && x < r.x + r.width && target_y >= r.y && target_y < r.y + r.height
        };
        if self.free_layout && !self.is_list() {
            if y < grid.content_top { return None; }
            let geometry = self.geometry();
            return (0..self.items.len()).rev().map(|slot| geometry.item_at(slot)).find(|&i| {
                // Reject off-cell candidates before measuring a label at the current DPI.
                let (left, top) = self.cell(grid, i);
                x >= left && x < left + grid.cell_width
                    && target_y >= top && target_y < top + grid.cell_height
                    && contains(i)
            });
        }
        if self.fixed_grid && !self.is_list() {
            if x < layout::PADDING || y < grid.content_top { return None; }
            let column = ((x - layout::PADDING + self.scroll_x.clamp(0.0, grid.horizontal_limit)) / grid.cell_width).floor() as u32;
            let row = self.fixed_row_at(grid, y);
            return self.items.binary_search_by_key(&(row, column), |i| {
                let p = i.details.grid_position.unwrap_or_default(); (p.row, p.column)
            }).ok().filter(|&index| contains(index));
        }
        grid.hit(x, y, visual, self.items.len())
            .filter(|&index| contains(index))
    }
}

#[cfg(test)]
mod options_tests {
    use super::*;

    #[test]
    fn option_updates_preserve_entry_point_scroll_policy_and_list_state() {
        let state = crate::pane::tests::test_state();
        for list_view in [false, true] {
            for grid_changed in [false, true] {
                for policy in [GridScroll::PreserveHorizontal, GridScroll::ResetBoth] {
                    let mut model = create_model(&state, PanelId::new(1)).unwrap();
                    model.list_view = list_view;
                    model.scroll = 7;
                    model.scroll_x = 42.0;
                    model.hovered_item = Some(0);
                    let old = model.options;
                    let mut next = old;
                    next.border = !old.border;
                    if grid_changed { next.grid_scale = old.grid_scale + 1.0; }
                    model.apply_options(next, old, policy);
                    assert_eq!(model.options, next);
                    let reset = grid_changed && !list_view;
                    assert_eq!(model.scroll, if reset { 0 } else { 7 });
                    assert_eq!(model.hovered_item, if reset { None } else { Some(0) });
                    assert_eq!(model.scroll_x, if reset && matches!(policy, GridScroll::ResetBoth) { 0.0 } else { 42.0 });
                }
            }
        }
    }
}

#[cfg(test)]
mod performance_tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    #[test]
    fn geometry_cache_survives_scrolling_and_image_refresh_but_tracks_layout_changes() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = create_model(&state, PanelId::new(1)).unwrap();
        model.fixed_grid = true;
        model.free_layout = true;
        model.items[0].details.free_position = Some(luciddesk_core::PointDip::new(500.0, 300.0));
        model.grid(220.0, 300.0);
        let heights = model.geometry_cache.borrow().heights.as_ptr();
        for _ in 0..20 { model.scroll_x += 1.0; model.grid(240.0, 350.0); }
        assert_eq!(model.geometry_cache.borrow().heights.as_ptr(), heights);
        let mut refreshed = model.items.clone();
        refreshed[0].image = Some(Arc::new(assets::Pixels { width: 1, height: 1, data: vec![0, 0, 255, 255] }));
        model.replace_items(refreshed);
        model.grid(240.0, 350.0);
        assert_eq!(model.geometry_cache.borrow().heights.as_ptr(), heights);
        let width = model.content_width();
        let mut items = model.items.clone();
        items[0].details.free_position.as_mut().unwrap().x += 100.0;
        model.replace_items(items);
        assert_eq!(model.content_width(), width + 100.0);
        let old = model.content_width();
        model.options.grid_scale *= 1.5;
        assert!(model.content_width() > old);
    }
    #[test]
    fn bounded_resize_measurement_matches_full_sparse_grid_at_every_dpi() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = create_model(&state, PanelId::new(1)).unwrap();
        model.fixed_grid = true;
        for (at, item) in model.items.iter_mut().enumerate() {
            item.details.grid_position = Some(GridPosition::new(0, at as u32 * 5000));
        }
        for scroll in [0, 4999, 5000, 9999, 10000] {
            model.scroll = scroll;
            let grid = model.grid(300.0, 400.0);
            let all = model.row_contents(grid);
            let start = scroll.min(all.len().saturating_sub(1));
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for height in [120.0, 211.0, 317.0, 499.0, 800.0] {
                    let rows = model.resize_rows(grid, height);
                    assert!(rows.len() < 12);
                    for edge in [WMSZ_TOP, WMSZ_BOTTOM, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT] {
                        let mut expected = RECT { left: -300, top: 71, right: -300 + (300.0 * scale) as i32, bottom: 71 + (height * scale) as i32 };
                        let mut actual = expected;
                        layout::resize_pane(&mut expected, edge, model.resize_cell(), scale, false, &all[start..]);
                        layout::resize_pane(&mut actual, edge, model.resize_cell(), scale, false, &rows);
                        assert_eq!((actual.left, actual.top, actual.right, actual.bottom), (expected.left, expected.top, expected.right, expected.bottom), "edge={edge} dpi={scale} scroll={scroll} height={height}");
                    }
                }
            }
        }
    }

    #[test]
    fn warm_geometry_matches_cold_measurement_after_content_and_mode_changes() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = create_model(&state, PanelId::new(1)).unwrap();
        model.fixed_grid = true;
        model.free_layout = true;
        for (index, item) in model.items.iter_mut().enumerate() {
            item.details.grid_position = Some(GridPosition::new(index as u32 * 3, index as u32));
            item.details.free_position = Some(luciddesk_core::PointDip::new(index as f32 * 230.0, index as f32 * 170.0));
        }
        model.grid(220.0, 300.0);
        for change in 0..9 {
            let mut items = model.items.clone();
            match change {
                0 => items[0].label = "A long renamed document 多语言文件名 that wraps across lines.txt".into(),
                1 => { items.remove(2); }
                2 => items.reverse(),
                3 => items[0].details.free_position = Some(luciddesk_core::PointDip::new(800.0, 900.0)),
                4 => model.icon_size *= 1.5,
                5 => model.options.grid_scale *= 1.25,
                6 => { model.free_layout = false; items[0].details.grid_position = Some(GridPosition::new(15, 0)); }
                7 => { model.free_layout = true; items.push(items[0].clone()); }
                _ => items.clear(),
            }
            model.replace_items(items);
            let mut cold = model.clone();
            cold.geometry_cache = RefCell::new(GeometryCache::default());
            let actual = model.geometry();
            let expected = cold.geometry();
            assert_eq!((actual.width, actual.height, actual.columns, &actual.heights),
                (expected.width, expected.height, expected.columns, &expected.heights), "change={change}");
        }
    }

    #[test]
    fn font_invalidation_refreshes_geometry_and_empty_resize_is_safe() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = create_model(&state, PanelId::new(1)).unwrap();
        model.free_layout = true;
        let before = model.geometry().key;
        assets::invalidate_font();
        assert_ne!(model.geometry().key, before);
        model.replace_items(Vec::new());
        model.free_layout = false;
        for fixed in [false, true] {
            model.fixed_grid = fixed;
            model.scroll = 10000;
            let grid = model.grid(220.0, 300.0);
            assert!(model.resize_rows(grid, 0.0).is_empty());
            assert!(model.resize_rows(grid, 800.0).is_empty());
            assert_eq!(model.horizontal_max(220.0), 0.0);
        }
    }
}
