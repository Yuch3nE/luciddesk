//! Pointer state, hit testing, grid geometry and drag previews.
use super::*;
use crate::pane::{layout, scrollbar::Bar};

pub(super) fn sync_pointer(hwnd: HWND, model: &RefCell<GroupModel>) {
    let mut p = POINT::default();
    let over = unsafe { GetCursorPos(&raw mut p) != 0 && WindowFromPoint(p) == hwnd };
    if over {
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut p);
        }
        let m = model.borrow();
        let in_client = pane_hit(client(hwnd), p, scale(hwnd), &m) == HTCLIENT;
        drop(m);
        if in_client {
            update_pointer(hwnd, model, Some(p));
            track_client_leave(hwnd);
            return;
        }
    }
    update_pointer(hwnd, model, None);
}

pub(super) fn track_client_leave(hwnd: HWND) {
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        TrackMouseEvent(&raw mut track);
    }
}

/// Returns whether the item under the pointer changed.
pub(super) fn update_pointer(
    hwnd: HWND,
    model: &RefCell<GroupModel>,
    pointer: Option<POINT>,
) -> bool {
    let mut m = model.borrow_mut();
    let viewport = Viewport::read(hwnd);
    let grid = viewport.grid(&m);
    let (button, item, column, hovered, tab) = if let Some(p) = pointer {
        let (x, y) = viewport.point(p);
        let hovered = viewport.scrollbar_hit(&m, grid, x, y).is_some();
        let column = match column_hit(&m, grid, x, y) {
            Some(ColumnHit::Header(column)) => Some(column),
            _ => None,
        };
        (
            m.header_button(viewport.width, x, y),
            if hovered { None } else { m.hit(grid, x, y, viewport.scale) },
            column,
            hovered,
            crate::pane::tabs::hit(&m, viewport.width, x, y),
        )
    } else {
        (None, None, None, false, None)
    };
    let header_changed = (m.hovered_button, m.hovered_tab) != (button, tab);
    let chrome_changed = (m.hovered_column, m.scrollbar.hovered) != (column, hovered);
    let item_changed = m.hovered_item != item;
    if header_changed || chrome_changed || item_changed {
        let mut redraw = if chrome_changed {
            Redraw::Full
        } else if item_changed {
            Redraw::hover(&m, grid, viewport.scale, item)
        } else {
            Redraw::Idle
        };
        if header_changed {
            redraw.include_header(&m, viewport.width, viewport.scale);
        }
        m.hovered_tab = tab;
        m.hovered_button = button;
        m.hovered_item = item;
        m.hovered_column = column;
        m.scrollbar.hovered = hovered;
        drop(m);
        unsafe { InvalidateRect(hwnd, redraw.region().map_or(std::ptr::null(), std::ptr::from_ref), 0); }
    }
    item_changed
}

pub(super) fn tab_drag_threshold(origin: POINT, current: POINT, dpi: u32) -> bool {
    use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
    let dx = unsafe { GetSystemMetricsForDpi(SM_CXDRAG, dpi) }.max(1) as u32;
    let dy = unsafe { GetSystemMetricsForDpi(SM_CYDRAG, dpi) }.max(1) as u32;
    origin.x.abs_diff(current.x) >= dx || origin.y.abs_diff(current.y) >= dy
}

pub(super) fn pane_hit(r: RECT, p: POINT, scale: f32, model: &GroupModel) -> u32 {
    let viewport = Viewport::from_client(r, scale);
    let (x, y) = viewport.point(p);
    if crate::pane::tabs::hit(model, viewport.width, x, y).is_some()
        || model.header_button(viewport.width, x, y).is_some()
        || (!model.collapsed && model.reveal >= 1.0
            && viewport.scrollbar_hit(model, viewport.grid(model), x, y).is_some())
    {
        HTCLIENT
    } else {
        let hit = frame_hit(r, p, scale, model.collapsed, model.locked);
        if hit == HTCLIENT && model.tabs.len() > 1 && !model.locked && (y) < HEADER
        {
            HTCAPTION
        } else {
            hit
        }
    }
}

pub(super) fn frame_hit(r: RECT, p: POINT, scale: f32, collapsed: bool, locked: bool) -> u32 {
    if locked { return HTCLIENT; }
    let border = (5.0 * scale) as i32;
    match (
        p.x < border,
        p.x >= r.right - border,
        !collapsed && p.y < border,
        !collapsed && p.y >= r.bottom - border,
    ) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ if !locked
            && p.y as f32 / scale < HEADER
            && p.x as f32 / scale
                < r.right as f32 / scale - crate::pane::layout::HEADER_BUTTONS_WIDTH =>
        {
            HTCAPTION
        }
        _ => HTCLIENT,
    }
}

pub(super) fn drag_preview(
    hwnd: HWND,
    m: &GroupModel,
    index: usize,
) -> Option<(crate::pane::assets::Pixels, POINT)> {
    preview_at(Viewport::read(hwnd), m, index)
}

fn preview_at(
    viewport: Viewport, m: &GroupModel, index: usize,
) -> Option<(crate::pane::assets::Pixels, POINT)> {
    use crate::pane::drag_drop::image;
    let s = viewport.scale;
    let grid = viewport.grid(m);
    let origin = |i| {
        let (x, y) = m.visual_cell(grid, i);
        POINT { x: (x * s).round() as i32, y: (y * s).round() as i32 }
    };
    let placeholder = crate::pane::assets::Pixels {
        width: 1,
        height: 1,
        data: vec![0; 4],
    };
    let list_name_left = m.is_list().then(|| m.list_columns(grid.cell_width)[0]);
    let render = |index: usize| {
        let item = m.items.get(index)?;
        let source = item.image.as_deref().unwrap_or(&placeholder);
        let style = m.options.text_shadow_style;
        let mut pixels = if let Some(name_left) = list_name_left {
            image::list_item_pixels(source, &item.label, grid, s, name_left, style)
        } else {
            image::item_pixels(source, &item.label, grid, s, style)
        }?;
        if item.details.shortcut && crate::pane::interface_flags::SHORTCUT_ARROWS.get() {
            image::add_shortcut_arrow(&mut pixels, source, grid, s, m.is_list());
        }
        Some((pixels, origin(index)))
    };
    if m.selection.len() < 2 || !m.selection.contains(&index) {
        return render(index);
    }
    // Reject sparse or heavily overlapping selections before rasterizing any labels.
    let width = (grid.cell_width * s).ceil() as u32;
    let height = (grid.cell_height * s).ceil() as u32;
    let cells = m.selection.iter().copied().filter(|&i| i < m.items.len());
    if image::preview_bounds(cells.clone().map(|i| (origin(i), width, height))).is_some() {
        let mut indices: Vec<_> = cells.collect();
        if m.free_layout && !m.is_list() {
            indices.sort_by_key(|&i| (i == index, m.items[i].details.free_layer));
        }
        if let Some(cells) = indices.into_iter().map(render).collect::<Option<Vec<_>>>()
            && let Some(preview) = image::selection_pixels(&cells)
        {
            return Some(preview);
        }
    }
    let (mut grabbed, at) = render(index)?;
    let _ = image::add_selection_count(&mut grabbed, m.selection.len(), s);
    Some((grabbed, at))
}

pub(super) fn update_marquee(
    hwnd: HWND,
    model: &mut GroupModel,
    marquee: &mut crate::pane::marquee::Marquee,
    point: POINT,
) {
    let client = Viewport::read(hwnd);
    let viewport = RectDip {
        x: 0.0,
        y: HEADER,
        width: client.width,
        height: (client.height - HEADER).max(0.0),
    };
    marquee.update(model, client.grid(model), client.scale, point, viewport);
}

/// Both pane drags and Shell drops must use the same live scroll and DPI transform.
pub(in crate::pane) fn drop_destination(
    hwnd: HWND, model: &GroupModel, mut point: POINT, offset: Option<luciddesk_core::PointDip>,
) -> Option<(usize, Option<luciddesk_core::PointDip>)> {
    if model.collapsed || unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut point) } == 0 {
        return None;
    }
    let view = Viewport::read(hwnd);
    let (x, y) = view.point(point);
    if !(0.0..view.width).contains(&x) || !(0.0..view.height).contains(&y) {
        return None;
    }
    let grid = view.grid(model);
    let grab = offset.unwrap_or_else(|| luciddesk_core::PointDip::new(
        grid.cell_width * 0.5, grid.icon_top() + grid.icon_size * 0.5,
    ));
    Some(model.drop_destination(grid, x, y, grab))
}

/// One client-coordinate snapshot per operation; never cached across DPI changes.
#[derive(Clone, Copy)]
pub(in crate::pane) struct Viewport {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    pub fn read(hwnd: HWND) -> Self {
        Self::from_client(client(hwnd), scale(hwnd))
    }

    fn from_client(bounds: RECT, scale: f32) -> Self {
        Self {
            scale,
            width: (bounds.right - bounds.left) as f32 / scale,
            height: (bounds.bottom - bounds.top) as f32 / scale,
        }
    }

    pub fn point(self, point: POINT) -> (f32, f32) {
        (point.x as f32 / self.scale, point.y as f32 / self.scale)
    }

    pub fn grid(self, model: &GroupModel) -> Grid {
        model.grid(self.width, self.height)
    }

    pub(super) fn scrollbar(self, model: &GroupModel, horizontal: bool) -> Option<Bar> {
        if horizontal {
            Bar::horizontal(model, self.width, self.height)
        } else {
            Bar::for_model(model, self.width, self.height)
        }
    }

    pub(super) fn scrollbar_hit(self, model: &GroupModel, grid: Grid, x: f32, y: f32) -> Option<Bar> {
        let hit = |bar: &Bar| bar.contains(x, y);
        Bar::for_grid(model, grid, self.width, self.height)
            .filter(hit)
            .or_else(|| Bar::horizontal(model, self.width, self.height).filter(hit))
    }
}

pub(super) struct ColumnDrag {
    pub(super) divider: usize,
    pub(super) bounds: [f32; 5],
    pub(super) original: Option<[f32; 4]>,
    pub(super) proportions: [f32; 4],
    pub(super) visible: u8,
}

pub(super) fn update_scrollbar_animation(
    hwnd: HWND,
    model: &RefCell<GroupModel>,
    motion: &mut crate::pane::animation::Motion,
    enabled: bool,
    timer: &mut crate::pane::frame_clock::FrameTimer<4>,
) {
    let mut m = model.borrow_mut();
    let viewport = Viewport::read(hwnd);
    let visible = viewport.scrollbar(&m, false).is_some() || viewport.scrollbar(&m, true).is_some();
    let animating = m
        .scrollbar
        .animate(motion, std::time::Instant::now(), enabled, visible);
    if animating {
        timer.start(hwnd);
    } else {
        timer.stop(hwnd);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ColumnHit {
    Divider(usize),
    Header(usize),
    Padding,
}

pub(super) fn column_hit(model: &GroupModel, grid: Grid, x: f32, y: f32) -> Option<ColumnHit> {
    if !model.is_list() || model.folder.is_none() || model.collapsed
        || !(grid.content_top - layout::LIST_HEADER..grid.content_top).contains(&y)
    {
        return None;
    }
    let x = x - layout::PADDING;
    let columns = model.list_columns(grid.cell_width);
    let visible = |index: usize| index == 0 || model.folder_visible_columns & (1 << index) != 0;
    if let Some(divider) = (1..4).find(|&i| visible(i) && (x - columns[i]).abs() <= 4.0) {
        return Some(ColumnHit::Divider(divider));
    }
    let column = (0..4).find(|&i| {
        let start = if i == 0 { 0.0 } else { columns[i] };
        visible(i) && (start..columns[i + 1]).contains(&x)
    });
    Some(column.map_or(ColumnHit::Padding, ColumnHit::Header))
}

#[cfg(test)]
mod dpi_tests {
    use super::*;

    #[test]
    fn pointer_requests_only_changed_cells_and_keeps_pending_fades() {
        use windows_sys::Win32::Graphics::Gdi::{GetUpdateRect, ValidateRect};
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = crate::pane::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        model.list_view = true;
        model.items.resize(4, model.items[0].clone());
        let model = RefCell::new(model);
        let window = Window::new("Pointer redraw test").style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP).size(640, 480).create().unwrap();
        let hwnd = window.hwnd().cast();
        let viewport = Viewport::read(hwnd);
        let grid = viewport.grid(&model.borrow());
        let point = |index| {
            let (x, y) = model.borrow().cell(grid, index);
            POINT { x: ((x + 20.0) * viewport.scale) as i32, y: ((y + 10.0) * viewport.scale) as i32 }
        };
        let dirty = || unsafe {
            let mut r = RECT::default();
            let changed = GetUpdateRect(hwnd, &raw mut r, 0) != 0;
            ValidateRect(hwnd, std::ptr::null());
            changed.then_some(r)
        };
        dirty();
        update_pointer(hwnd, &model, Some(point(0)));
        let first = dirty().unwrap();
        assert!(first.top > 0 && first.bottom < point(1).y);
        update_pointer(hwnd, &model, Some(point(0)));
        assert!(dirty().is_none());
        update_pointer(hwnd, &model, Some(point(1)));
        let second = dirty().unwrap();
        assert_eq!(second.top, first.top);
        assert!(second.bottom > point(1).y && second.bottom < point(2).y);
        update_pointer(hwnd, &model, Some(point(2)));
        let third = dirty().unwrap();
        let bounds = client(hwnd);
        let area = Redraw::Items(second).update(third, bounds.right, bounds.bottom).unwrap();
        assert_eq!((area.top, area.bottom), (first.top, third.bottom));
        assert!(Redraw::Items(second).update(bounds, bounds.right, bounds.bottom).is_none());
        assert!(Redraw::Full.update(third, bounds.right, bounds.bottom).is_none());

        let [one, two] = [1, 2].map(luciddesk_core::PanelId::new);
        model.borrow_mut().tabs = vec![(one, "First".into()), (two, "Second".into())];
        model.borrow_mut().active_tab = one;
        let tab = |index: usize| {
            let rect = crate::pane::tabs::strip(&model.borrow(), viewport.width)[index].1;
            POINT {
                x: ((rect.x + rect.width / 2.) * viewport.scale) as i32,
                y: ((rect.y + rect.height / 2.) * viewport.scale) as i32,
            }
        };
        // Crossing into the strip must also erase the old item highlight.
        update_pointer(hwnd, &model, Some(tab(0)));
        let mixed = dirty().unwrap();
        assert_eq!((mixed.top, mixed.bottom), (0, third.bottom));
        for pointer in [Some(tab(1)), None] {
            update_pointer(hwnd, &model, pointer);
            let r = dirty().unwrap();
            assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, bounds.right, (HEADER * viewport.scale).round() as i32));
        }
    }

    #[test]
    fn hidden_columns_do_not_capture_header_clicks_or_divider_drags() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = crate::pane::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        model.list_view = true;
        model.folder = Some("Folder".into());
        model.folder_visible_columns = 0b1101; // Type is hidden between Name and Modified.
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let viewport = Viewport::from_client(RECT {
                right: (600.0 * scale) as i32,
                bottom: (400.0 * scale) as i32,
                ..Default::default()
            }, scale);
            let grid = viewport.grid(&model);
            let edge = layout::PADDING + model.list_columns(grid.cell_width)[2];
            let middle = grid.content_top - layout::LIST_HEADER / 2.0;
            let hit = |offset: f32| {
                let (x, y) = viewport.point(POINT {
                    x: ((edge + offset) * scale).round() as i32,
                    y: (middle * scale).round() as i32,
                });
                column_hit(&model, grid, x, y)
            };
            assert_eq!(hit(-6.0), Some(ColumnHit::Header(0)));
            for offset in [-3.0, 0.0, 3.0] {
                assert_eq!(hit(offset), Some(ColumnHit::Divider(2)));
            }
            assert_eq!(hit(6.0), Some(ColumnHit::Header(2)));
            assert_eq!(column_hit(&model, grid, 0.0, middle), Some(ColumnHit::Padding));
            assert_eq!(column_hit(&model, grid, edge, grid.content_top), None);
        }
    }

    #[test]
    fn sparse_selection_preview_keeps_the_grabbed_cell_with_a_count_at_each_dpi() {
        use luciddesk_core::{PanelId, PointDip};
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = crate::pane::create_model(&state, PanelId::new(1)).unwrap();
        model.fixed_grid = true;
        model.free_layout = true;
        model.icon_display.icon_only = true;
        for (i, item) in model.items.iter_mut().enumerate() {
            let dx = i as f32 * 5000.0;
            item.details.free_position = Some(PointDip::new(dx, dx));
        }
        for scale in [1.0, 1.5, 2.0] {
            let view = Viewport { scale, width: 360.0, height: 240.0 };
            model.select_item(1, false, false);
            let (single, origin) = preview_at(view, &model, 1).unwrap();
            model.select_all();
            let (group, at) = preview_at(view, &model, 1).unwrap();
            assert_eq!((at.x, at.y), (origin.x, origin.y));
            assert_eq!((group.width, group.height), (single.width, single.height));
            assert_ne!(group.data, single.data, "missing count badge");
            assert_eq!(model.selection.len(), 3);
        }
    }

    #[test]
    fn fractional_dpi_preserves_free_icon_hit_and_scrollbar_geometry() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = crate::pane::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        model.fixed_grid = true;
        model.free_layout = true;
        model.items[0].details.free_position = Some(luciddesk_core::PointDip::new(31.25, 650.5));
        model.scroll = 500;
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let viewport = Viewport::from_client(RECT {
                right: (600.0 * scale) as i32,
                bottom: (400.0 * scale) as i32,
                ..Default::default()
            }, scale);
            let grid = viewport.grid(&model);
            let bounds = model.selection_bounds(grid, 0, scale);
            let px = POINT {
                x: ((bounds.x + bounds.width / 2.0) * scale).round() as i32,
                y: ((bounds.y + 10.0) * scale).round() as i32,
            };
            let (x, y) = viewport.point(px);
            assert_eq!(model.hit(grid, x, y, scale), Some(0));
            assert_eq!(viewport.width, 600.0);
            assert_eq!(viewport.height, 400.0);
            let bar = Bar::for_grid(&model, grid, viewport.width, viewport.height).unwrap();
            let reference = Bar::for_model(&model, 600.0, 400.0).unwrap();
            let hit = viewport.scrollbar_hit(&model, grid, bar.left + 1.0, bar.top + 1.0).unwrap();
            assert!(!hit.horizontal);
            assert!(viewport.scrollbar_hit(&model, grid, x, y).is_none());
            assert_eq!((bar.max, bar.page, bar.thumb_top), (reference.max, reference.page, reference.thumb_top));
            let (x, y) = viewport.point(POINT { x: -25, y: -50 });
            assert!(x < 0.0 && y < 0.0);
        }
    }
}


// Keep the tooltip text and rectangle in sync without restarting its hover timer
// on every mouse move. Names are owned because folder inventories can refresh.
#[derive(Default)]
pub(super) struct ItemTooltip {
    tip: Option<crate::pane::tooltip::Tooltip>,
    current: Option<(String, [i32; 4])>,
}
impl ItemTooltip {
    pub(super) fn hide(&mut self) {
        if self.current.take().is_some() {
            if let Some(tip) = &mut self.tip { tip.hide(); }
        }
    }
    pub(super) fn refresh(&mut self, hwnd: HWND, model: &GroupModel) {
        if self.current.is_some() { self.update(hwnd, model); }
    }
    pub(super) fn update(&mut self, hwnd: HWND, model: &GroupModel) {
        let next = if model.hovered_tab.is_some() && model.renaming.is_none() && model.merge_preview.is_empty() {
            model.hovered_tab.and_then(|id| {
                let viewport = Viewport::read(hwnd);
                let (_, bounds) = crate::pane::tabs::strip(model, viewport.width).into_iter().find(|(tab, _)| *tab == id)?;
                let (_, title) = model.tabs.iter().find(|(tab, _)| *tab == id)?;
                let s = viewport.scale;
                Some((title.clone(), [
                    (bounds.x * s).floor() as i32,
                    (bounds.y * s).floor() as i32,
                    ((bounds.x + bounds.width) * s).ceil() as i32,
                    ((bounds.y + bounds.height) * s).ceil() as i32,
                ]))
            })
        } else if model.icon_display.icon_only
            && !model.is_list() && !model.collapsed && model.renaming.is_none()
        {
            model.hovered_item.and_then(|index| {
                let item = model.items.get(index)?;
                let viewport = Viewport::read(hwnd);
                let bounds = model.selection_bounds(viewport.grid(model), index, viewport.scale);
                let s = viewport.scale;
                Some((item.label.clone(), [
                    (bounds.x * s).floor() as i32,
                    (bounds.y * s).floor() as i32,
                    ((bounds.x + bounds.width) * s).ceil() as i32,
                    ((bounds.y + bounds.height) * s).ceil() as i32,
                ]))
            })
        } else { None };
        if next == self.current { return; }
        self.hide();
        if let Some((text, [left, top, right, bottom])) = &next {
            if self.tip.is_none() { self.tip = crate::pane::tooltip::Tooltip::new(hwnd); }
            if let Some(tip) = &mut self.tip {
                tip.show(text, RECT { left: *left, top: *top, right: *right, bottom: *bottom });
            }
        }
        self.current = next;
    }
}

#[cfg(test)]
mod icon_only_tooltip_tests {
    use super::*;

    #[test]
    fn tab_tooltip_tracks_full_titles_and_hides_when_leaving() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let id = luciddesk_core::PanelId::new(1);
        let mut model = crate::pane::create_model(&state, id).unwrap();
        model.tabs = vec![(id, "完整标签标题 — 网络与远程".into()), (luciddesk_core::PanelId::new(2), "其他".into())];
        let window = Window::new("Tab tooltip test").size(340, 240)
            .on_message(|_, message, _, _| if message == WM_DESTROY { Some(0) } else { None })
            .create().unwrap();
        let hwnd = window.hwnd().cast();
        let mut tooltip = ItemTooltip::default();
        model.hovered_tab = Some(id);
        tooltip.update(hwnd, &model);
        assert_eq!(tooltip.current.as_ref().unwrap().0, model.tabs[0].1);
        model.tabs[0].1 = "已重命名的标签".into();
        tooltip.refresh(hwnd, &model);
        assert_eq!(tooltip.current.as_ref().unwrap().0, model.tabs[0].1);
        model.hovered_tab = None;
        tooltip.update(hwnd, &model);
        assert!(tooltip.current.is_none());
    }

    #[test]
    fn icon_only_tooltip_tracks_names_and_hides_during_rename_or_list_view() {
        let _sta = crate::pane::test_support::apartment();
        let state = crate::pane::tests::test_state();
        let mut model = crate::pane::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        model.icon_display.icon_only = true;
        let window = Window::new("Icon tooltip test").size(420, 300)
            .on_message(|_, message, _, _| if message == WM_DESTROY { Some(0) } else { None })
            .create().unwrap();
        let hwnd = window.hwnd().cast();
        let mut tooltip = ItemTooltip::default();
        model.items[0].label = "完整文件名称 & long filename.txt".into();
        model.hovered_item = Some(0);
        tooltip.update(hwnd, &model);
        assert!(tooltip.tip.is_some());
        assert_eq!(tooltip.current.as_ref().unwrap().0, model.items[0].label);
        let current = tooltip.current.clone();
        tooltip.update(hwnd, &model);
        assert_eq!(tooltip.current, current);
        model.items[0].label = "Renamed.txt".into();
        tooltip.refresh(hwnd, &model);
        assert_eq!(tooltip.current.as_ref().unwrap().0, "Renamed.txt");
        model.renaming = Some(model.items[0].identity.clone());
        tooltip.refresh(hwnd, &model);
        assert!(tooltip.current.is_none());
        model.renaming = None;
        tooltip.update(hwnd, &model);
        model.list_view = true;
        tooltip.refresh(hwnd, &model);
        assert!(tooltip.current.is_none());
        model.list_view = false;
        tooltip.update(hwnd, &model);
        model.icon_display.icon_only = false;
        tooltip.refresh(hwnd, &model);
        assert!(tooltip.current.is_none());
    }
}

#[test]
fn locked_frame_blocks_moving_and_resizing_at_every_edge() {
    let bounds = RECT { left: 0, top: 0, right: 400, bottom: 300 };
    for collapsed in [false, true] {
        for point in [POINT { x: 0, y: 0 }, POINT { x: 399, y: 0 },
            POINT { x: 0, y: 299 }, POINT { x: 399, y: 299 },
            POINT { x: 0, y: 150 }, POINT { x: 399, y: 150 },
            POINT { x: 200, y: 0 }, POINT { x: 200, y: 299 },
            POINT { x: 100, y: 20 }] {
            assert_eq!(frame_hit(bounds, point, 1.0, collapsed, true), HTCLIENT);
        }
    }
    assert_eq!(frame_hit(bounds, POINT { x: 0, y: 0 }, 1.0, false, false), HTTOPLEFT);
    assert_eq!(frame_hit(bounds, POINT { x: 100, y: 20 }, 1.0, false, false), HTCAPTION);
}
