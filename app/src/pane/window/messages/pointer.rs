//! Capture, selection, tabs, scrollbars, and drag gesture transitions.
use super::{HWND, PaneWindow, WindowMessage};
use crate::pane::scrollbar::Bar;
use crate::pane::window::{
    ClientToScreen, ColumnDrag, ColumnHit, Event, GetCursorPos, GetSystemMetrics, HEADER, HTCAPTION, IDC_ARROW,
    IDC_SIZEWE, ItemTooltip, KillTimer, LoadCursorW, POINT, PostMessageW, ReleaseCapture, SM_CXDRAG, SM_CYDRAG,
    SYNC_POINTER, SetCapture, SetCursor, SetFocus, TAB_CHANGED, Viewport, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CONTEXTMENU, WM_DESTROY, WM_ENTERSIZEMOVE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_MOUSEHWHEEL, WM_MOUSELEAVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN, WM_NCMOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN,
    WM_SHOWWINDOW, WM_SIZE, WM_SYSKEYDOWN, client, column_hit, common, context_menu, drag_preview, interaction,
    invalidate, point, scale, sync_pointer, tab_drag_threshold, track_client_leave, update_marquee,
    update_pointer,
};

impl<F: FnMut(Event) -> bool + 'static> PaneWindow<F> {
    pub(super) fn cancel_tab_press(&mut self, msg: WindowMessage) -> Option<isize> {
        let WindowMessage { hwnd, message, wparam, .. } = msg;
        if self.pointer.tab_press.is_some()
            && (matches!(message, WM_KILLFOCUS | WM_DESTROY | WM_RBUTTONDOWN)
                || (message == WM_SHOWWINDOW && wparam == 0)
                || (message == WM_KEYDOWN && wparam == 0x1b))
        {
            self.pointer.tab_press = None;
            luciddesk_ui::input::release_capture(hwnd);
            if message == WM_KEYDOWN {
                return Some(0);
            }
        }
        None
    }

    pub(super) fn sync_tooltip(&mut self, msg: WindowMessage) {
        let WindowMessage { hwnd, message, .. } = msg;
        let model = &self.model;
        let minimizing = msg.minimizing();
        if minimizing
            || matches!(
                message,
                WM_MOUSEWHEEL
                    | WM_MOUSEHWHEEL
                    | TAB_CHANGED
                    | WM_CANCELMODE
                    | WM_KILLFOCUS
                    | WM_RBUTTONDOWN
                    | WM_KEYDOWN
                    | WM_SYSKEYDOWN
                    | WM_SHOWWINDOW
            )
        {
            self.pointer.last_item_click = None;
        }
        if matches!(
            message,
            WM_MOUSELEAVE
                | WM_NCMOUSEMOVE
                | WM_LBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_RBUTTONDOWN
                | WM_MOUSEWHEEL
                | WM_MOUSEHWHEEL
                | WM_KEYDOWN
                | WM_KILLFOCUS
                | WM_SHOWWINDOW
                | WM_SIZE
                | WM_ENTERSIZEMOVE
                | SYNC_POINTER
                | TAB_CHANGED
                | WM_DESTROY
        ) || !model.borrow().icon_display.icon_only
        {
            self.pointer.item_tooltip.hide();
        }
        if message == WM_DESTROY {
            self.pointer.item_tooltip = ItemTooltip::default();
        }
        if message == WM_PAINT && self.pointer.item_drag.press.is_none() {
            self.pointer.item_tooltip.refresh(hwnd, &model.borrow());
        }
    }

    pub(super) fn cancel_gestures(&mut self, msg: WindowMessage) -> Option<isize> {
        let WindowMessage { hwnd, message, .. } = msg;
        let model = &self.model;
        let minimizing = msg.minimizing();
        // Minimize can precede capture loss. Cancel against the old viewport
        // before a late button-up can persist a preview or commit a merge.
        if minimizing || matches!(message, WM_CAPTURECHANGED | WM_CANCELMODE) {
            if let Some(selection) = self.pointer.marquee.take() {
                selection.restore(&mut model.borrow_mut());
            }
            self.graphics.renderer.marquee = None;
            self.pointer.tab_press = None;
            self.pointer.scrollbar_drag = None;
            model.borrow_mut().scrollbar.dragging = false;
            if let Some(drag) = self.pointer.column_drag.take() {
                model.borrow_mut().folder_columns = drag.original;
            }
            model.borrow_mut().pressed_button = None;
            self.pointer.item_drag.finish_preview();
            if minimizing || message == WM_CANCELMODE {
                self.geometry.moving_or_sizing = false;
                self.geometry.move_origin = None;
                unsafe {
                    KillTimer(hwnd, 5);
                }
                self.geometry.drag_clipped.hide(hwnd, false);
                if self.geometry.pane_moved {
                    self.geometry.pane_moved = false;
                    self.emit(Event::FinishPaneMove(false));
                }
                luciddesk_ui::input::release_capture(hwnd);
            }
            invalidate(hwnd);
            if !minimizing {
                unsafe {
                    PostMessageW(hwnd, SYNC_POINTER, 0, 0);
                }
            }
            return Some(0);
        }
        None
    }

    pub(super) fn sync_pointer(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        sync_pointer(hwnd, model);
        // The nested menu loop may have validated WM_PAINT while
        // this window's callback was suspended.
        invalidate(hwnd);
        0
    }

    pub(super) fn non_client_move(&mut self, msg: WindowMessage) {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        // Registering client leave tracking from the non-client
        // border immediately posts WM_MOUSELEAVE. Never re-arm it
        // here or in WM_MOUSELEAVE, which would flood the queue.
        update_pointer(hwnd, model, None);
    }

    pub(super) fn activate(msg: WindowMessage) {
        let WindowMessage { hwnd, .. } = msg;
        unsafe {
            PostMessageW(hwnd, SYNC_POINTER, 0, 0);
        }
    }

    pub(super) fn cancel_scrollbar(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        self.pointer.scrollbar_drag = None;
        model.borrow_mut().scrollbar.dragging = false;
        unsafe {
            ReleaseCapture();
        }
        sync_pointer(hwnd, model);
        invalidate(hwnd);
        0
    }

    pub(super) fn cancel_column(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        model.borrow_mut().folder_columns = self.pointer.column_drag.take().unwrap().original;
        unsafe {
            ReleaseCapture();
        }
        invalidate(hwnd);
        0
    }

    pub(super) fn set_cursor(&mut self, msg: WindowMessage) -> Option<isize> {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        let mut pointer = POINT::default();
        unsafe {
            GetCursorPos(&raw mut pointer);
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut pointer);
        }
        let cursor = if self.pointer.scrollbar_drag.is_some() {
            IDC_ARROW
        } else {
            let viewport = Viewport::read(hwnd);
            let (x, y) = viewport.point(pointer);
            let m = model.borrow();
            let grid = viewport.grid(&m);
            if viewport.scrollbar_hit(&m, grid, x, y).is_some() {
                IDC_ARROW
            } else if self.pointer.column_drag.is_some()
                || matches!(column_hit(&m, grid, x, y), Some(ColumnHit::Divider(_)))
            {
                IDC_SIZEWE
            } else {
                return None;
            }
        };
        unsafe {
            SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
        }
        Some(1)
    }

    pub(super) fn caption_menu(msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, lparam, .. } = msg;
        // Caption messages already carry screen coordinates. Use the
        // same deferred menu as client right-clicks, not a system menu.
        unsafe {
            PostMessageW(hwnd, WM_CONTEXTMENU, hwnd as usize, lparam);
        }
        0
    }

    pub(super) fn right_down(&mut self, msg: WindowMessage) {
        let WindowMessage { hwnd, lparam, .. } = msg;
        let model = &self.model;
        if !crate::pane::rename::active(hwnd) {
            context_menu::prepare(hwnd, point(lparam), &model.borrow());
        }
    }

    pub(super) fn right_up(msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, lparam, .. } = msg;
        let mut p = point(lparam);
        unsafe {
            ClientToScreen(hwnd, &raw mut p);
            let packed = (usize::from(p.x as u16) | (usize::from(p.y as u16) << 16)).cast_signed();
            PostMessageW(hwnd, WM_CONTEXTMENU, hwnd as usize, packed);
        }
        0
    }

    pub(super) fn tab_hold(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        if let Some(press) = &mut self.pointer.tab_press
            && press.preview.is_none()
            && press.held(std::time::Instant::now())
            && unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() } == hwnd
        {
            let mut screen = press.origin;
            if unsafe { ClientToScreen(hwnd, &raw mut screen) } != 0 {
                let update = press.track(screen);
                self.emit(update);
            }
        }
        0
    }

    pub(super) fn left_down(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, message, lparam, .. } = msg;
        let model = &self.model;
        let previous = self.pointer.last_item_click.take();
        let p = point(lparam);
        let viewport = Viewport::read(hwnd);
        let (x, y) = viewport.point(p);
        let grid = viewport.grid(&model.borrow());
        let double = message == WM_LBUTTONDBLCLK;
        if double && y < grid.content_top {
            return 0;
        }
        if model.borrow().monitor.is_some() && y >= HEADER {
            unsafe {
                SetFocus(hwnd);
            }
            return 0;
        }
        let hit = crate::pane::tabs::hit(&model.borrow(), viewport.width, x, y);
        if let Some(hit) = hit {
            self.pointer.tab_press = Some(interaction::TabPress::new(hwnd, hit, p, viewport.scale));
            unsafe {
                SetFocus(hwnd);
                SetCapture(hwnd);
            }
            return 0;
        }
        let bar = viewport.scrollbar_hit(&model.borrow(), grid, x, y);
        if let Some(bar) = bar {
            if !double {
                self.press_scrollbar(hwnd, bar, bar.axis(x, y));
            }
            return 0;
        }
        let column = column_hit(&model.borrow(), grid, x, y);
        if let Some(hit) = column {
            self.press_column(hwnd, hit, grid.cell_width);
            return 0;
        }
        if y < HEADER {
            let button = model.borrow().header_button(viewport.width, x, y);
            model.borrow_mut().pressed_button = button;
            update_pointer(hwnd, model, Some(p));
            if button.is_some() {
                unsafe {
                    SetCapture(hwnd);
                }
            }
            invalidate(hwnd);
        } else {
            let selected = model.borrow().hit(grid, x, y, viewport.scale);
            // Windows pairs clicks by time and position, not by the item
            // under the pointer. A mismatched second down is a new click.
            if double {
                let Some(index) = selected else {
                    return 0;
                };
                if previous.as_ref() == Some(&model.borrow().items[index].identity) {
                    self.emit(Event::Activate(index));
                    return 0;
                }
            }
            let modifiers = crate::pane::keyboard::Modifiers::current();
            let box_select = selected.is_none() && model.borrow().folder.is_none() && !model.borrow().collapsed;
            if box_select {
                self.pointer.marquee =
                    Some(crate::pane::marquee::Marquee::new(p, &model.borrow(), modifiers.ctrl, modifiers.shift));
            }
            {
                let mut m = model.borrow_mut();
                if let Some(index) = selected {
                    if modifiers.ctrl || modifiers.shift || !m.selection.contains(&index) {
                        m.select_item(index, modifiers.ctrl, modifiers.shift);
                    }
                } else if !modifiers.ctrl && !modifiers.shift {
                    m.clear_selection();
                }
            }
            if selected.is_some() || box_select {
                self.emit(Event::PaneItemFocus);
            }
            self.pointer.item_drag.press =
                selected.filter(|_| !modifiers.ctrl && !modifiers.shift).map(|index| (index, p, false));
            if let Some(index) = selected {
                let (cell_x, cell_y) = model.borrow().visual_cell(grid, index);
                self.pointer.item_drag.offset = luciddesk_core::PointDip::new(x - cell_x, y - cell_y);
            }
            self.pointer.item_drag.identity = selected.map(|index| model.borrow().items[index].identity.clone());
            unsafe {
                SetFocus(hwnd);
                if self.pointer.item_drag.press.is_some() || box_select {
                    SetCapture(hwnd);
                }
            }
            invalidate(hwnd);
        }
        0
    }

    fn press_scrollbar(&mut self, hwnd: HWND, bar: Bar, position: f32) {
        let dragging = bar.on_thumb(position);
        {
            let mut m = self.model.borrow_mut();
            m.hovered_item = None;
            m.scrollbar.hovered = true;
            m.scrollbar.dragging = dragging;
            if !bar.horizontal {
                m.scroll = m.visual_scroll().round().min(bar.max as f32) as usize;
            }
            if dragging {
                self.pointer.scrollbar_drag = Some((bar.horizontal, position - bar.track.thumb_start));
            } else if bar.horizontal {
                m.scroll_x = bar.page_to(m.scroll_x as usize, position) as f32;
            } else {
                m.scroll = bar.page_to(m.scroll, position);
            }
        }
        unsafe {
            SetFocus(hwnd);
            if dragging {
                SetCapture(hwnd);
            }
        }
        track_client_leave(hwnd);
        invalidate(hwnd);
    }

    fn press_column(&mut self, hwnd: HWND, hit: ColumnHit, cell_width: f32) {
        match hit {
            ColumnHit::Divider(divider) => {
                let m = self.model.borrow();
                // Hidden or tiny columns can have equal pixel edges.
                // Keep their stored fractions intact during the drag.
                let proportions = m.folder_columns.unwrap_or_else(|| {
                    let full = crate::pane::layout::list_columns(cell_width);
                    std::array::from_fn(|i| (full[i + 1] - full[i]) / (full[4] - full[0]))
                });
                self.pointer.column_drag = Some(ColumnDrag {
                    divider,
                    bounds: m.list_columns(cell_width),
                    original: m.folder_columns,
                    proportions,
                    visible: m.folder_visible_columns,
                });
                drop(m);
                unsafe {
                    SetFocus(hwnd);
                    SetCapture(hwnd);
                }
            }
            ColumnHit::Header(index) => {
                self.emit(Event::SortFolder(index as u8));
            }
            ColumnHit::Padding => {}
        }
    }

    pub(super) fn mouse_move(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, wparam, lparam, .. } = msg;
        let model = &self.model;
        if let Some(selection) = &mut self.pointer.marquee {
            let current = point(lparam);
            let dpi = common::dpi(hwnd);
            if selection.rect.is_some() || tab_drag_threshold(selection.start, current, dpi) {
                update_marquee(hwnd, &mut model.borrow_mut(), selection, current);
                self.graphics.renderer.marquee = selection.rect;
                invalidate(hwnd);
            }
            return 0;
        }
        if let Some(press) = &mut self.pointer.tab_press {
            let current = point(lparam);
            if wparam as u32 & 1 == 0
                || (!press.moved && !tab_drag_threshold(press.origin, current, common::dpi(hwnd)))
            {
                return 0;
            }
            let mut screen = current;
            if unsafe { ClientToScreen(hwnd, &raw mut screen) } == 0 {
                return 0;
            }
            if press.held(std::time::Instant::now()) {
                press.moved = true;
                let update = press.track(screen);
                self.emit(update);
            } else {
                // Once movement wins the hold race, never change gesture mid-drag.
                self.pointer.tab_press = None;
                unsafe {
                    ReleaseCapture();
                }
                if !model.borrow().locked {
                    let position = (screen.x as u16 as usize | ((screen.y as u16 as usize) << 16)) as isize;
                    unsafe {
                        PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, position);
                    }
                }
            }
            return 0;
        }
        if let Some((horizontal, offset)) = self.pointer.scrollbar_drag {
            let mut m = model.borrow_mut();
            let viewport = Viewport::read(hwnd);
            if let Some(bar) = viewport.scrollbar(&m, horizontal) {
                let (x, y) = viewport.point(point(lparam));
                let value = bar.drag_to(bar.axis(x, y), offset);
                if horizontal {
                    m.scroll_x = value as f32;
                } else {
                    m.scroll = value;
                }
            }
            drop(m);
            invalidate(hwnd);
            return 0;
        }
        if let Some(drag) = &self.pointer.column_drag {
            let x = point(lparam).x as f32 / scale(hwnd) - crate::pane::layout::PADDING;
            model.borrow_mut().folder_columns = Some(crate::pane::columns::resize_visible(
                drag.bounds,
                drag.divider,
                x,
                drag.proportions,
                drag.visible,
            ));
            unsafe {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE));
            }
            invalidate(hwnd);
            return 0;
        }
        let item_changed = update_pointer(hwnd, model, Some(point(lparam)));
        track_client_leave(hwnd);
        if self.pointer.item_drag.press.is_none() {
            let m = model.borrow();
            if item_changed && self.menu_requests.get() == 0 {
                crate::pane::shell_menu::press::hover(hwnd, m.hovered_item.is_some(), wparam);
            }
            self.pointer.item_tooltip.update(hwnd, &m);
        } else {
            self.update_item_drag(hwnd, point(lparam));
        }
        0
    }

    fn update_item_drag(&mut self, hwnd: HWND, p: POINT) {
        let model = &self.model;
        let Some((index, start, moved)) = self.pointer.item_drag.press.as_mut() else {
            return;
        };
        let current = self
            .pointer
            .item_drag
            .identity
            .as_ref()
            .and_then(|identity| model.borrow().items.iter().position(|item| &item.identity == identity));
        let Some(current) = current else {
            return;
        };
        *index = current;
        let starting = !*moved;
        *moved |= (p.x - start.x).abs() > unsafe { GetSystemMetrics(SM_CXDRAG) }
            || (p.y - start.y).abs() > unsafe { GetSystemMetrics(SM_CYDRAG) };
        if !*moved {
            return;
        }
        let mut screen = p;
        unsafe {
            ClientToScreen(hwnd, &raw mut screen);
        }
        if model.borrow().folder.is_some() || crate::pane::drag_drop::over_external_window(screen) {
            let preview = drag_preview(hwnd, &model.borrow(), *index).map(|(pixels, origin)| {
                luciddesk_shell::FileDragImage {
                    width: pixels.width,
                    height: pixels.height,
                    pixels: pixels.data,
                    hotspot: windows::Win32::Foundation::POINT { x: start.x - origin.x, y: start.y - origin.y },
                }
            });
            // Hand off once. PaneDropSource keeps a desktop release
            // inside LucidDesk after Explorer shows drag feedback.
            let grabbed = self.pointer.item_drag.identity.take().unwrap();
            let offset = self.pointer.item_drag.offset;
            self.pointer.item_drag.cancel();
            unsafe {
                ReleaseCapture();
            }
            self.emit(Event::FileDrag { grabbed, offset, image: preview });
            return;
        }
        // A failed native preview must not retry on every pointer move.
        if starting && let Some((pixels, origin)) = drag_preview(hwnd, &model.borrow(), *index) {
            let hotspot = POINT { x: start.x - origin.x, y: start.y - origin.y };
            self.pointer.item_drag.image =
                crate::pane::drag_drop::image::DragImage::new(hwnd, &pixels, screen, hotspot);
        }
        if let Some(image) = &self.pointer.item_drag.image {
            image.move_to(screen);
        }
    }

    pub(super) fn mouse_leave(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        update_pointer(hwnd, model, None);
        0
    }

    pub(super) fn left_up(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, lparam, .. } = msg;
        let model = &self.model;
        if let Some(mut selection) = self.pointer.marquee.take() {
            if selection.rect.is_some() {
                update_marquee(hwnd, &mut model.borrow_mut(), &mut selection, point(lparam));
            }
            self.graphics.renderer.marquee = None;
            unsafe {
                ReleaseCapture();
            }
            invalidate(hwnd);
            return 0;
        }
        if let Some(press) = self.pointer.tab_press.take() {
            self.release_tab(hwnd, point(lparam), press);
            return 0;
        }
        if self.pointer.scrollbar_drag.take().is_some() {
            model.borrow_mut().scrollbar.dragging = false;
            unsafe {
                ReleaseCapture();
            }
            update_pointer(hwnd, model, Some(point(lparam)));
            invalidate(hwnd);
            return 0;
        }
        if let Some(drag) = self.pointer.column_drag.take() {
            let widths = model.borrow().folder_columns;
            unsafe {
                ReleaseCapture();
            }
            invalidate(hwnd);
            if widths != drag.original {
                if let Some(widths) = widths {
                    self.emit(Event::SetFolderColumns(widths));
                }
            }
            return 0;
        }
        let pressed = model.borrow_mut().pressed_button.take();
        if let Some(button) = pressed {
            let p = point(lparam);
            let s = scale(hwnd);
            let released =
                model.borrow().header_button(client(hwnd).right as f32 / s, p.x as f32 / s, p.y as f32 / s);
            unsafe {
                ReleaseCapture();
            }
            update_pointer(hwnd, model, Some(p));
            invalidate(hwnd);
            if released == Some(button) && model.borrow().header_button_enabled(button) {
                match button {
                    0 => {
                        let collapsed = !model.borrow().collapsed;
                        self.emit(Event::SetCollapsed(collapsed));
                    }
                    1 => unsafe {
                        PostMessageW(hwnd, WM_CONTEXTMENU, 0, -1);
                    },
                    2 => {
                        self.emit(Event::FolderBack);
                    }
                    3 => {
                        self.emit(Event::FolderHome);
                    }
                    _ => {}
                }
            }
            return 0;
        }
        let old = self.pointer.item_drag.finish_preview();
        unsafe {
            ReleaseCapture();
        }
        if let Some((_, _, false)) = old {
            let index = self.pointer.item_drag.take_target(model);
            if let Some(index) = index {
                let mut m = model.borrow_mut();
                self.pointer.last_item_click = Some(m.items[index].identity.clone());
                m.select_item(index, false, false);
            }
            invalidate(hwnd);
        }
        if let Some((_, _, true)) = old {
            let index = self.pointer.item_drag.take_target(model);
            let Some(index) = index else {
                return 0;
            };
            let mut p = point(lparam);
            unsafe {
                ClientToScreen(hwnd, &raw mut p);
            }
            self.emit(Event::Drop { index, point: p, offset: self.pointer.item_drag.offset });
        }
        0
    }

    fn release_tab(&self, hwnd: HWND, mut p: POINT, press: interaction::TabPress) {
        let (dragging, tab, grab) = (press.moved, press.tab, press.grab);
        drop(press);
        unsafe {
            ReleaseCapture();
        }
        if dragging {
            if unsafe { ClientToScreen(hwnd, &raw mut p) } != 0 {
                self.emit(Event::DropTab(tab, p, grab));
            }
            unsafe {
                PostMessageW(hwnd, SYNC_POINTER, 0, 0);
            }
            return;
        }
        let scale = scale(hwnd);
        let hit = crate::pane::tabs::hit(
            &self.model.borrow(),
            client(hwnd).right as f32 / scale,
            p.x as f32 / scale,
            p.y as f32 / scale,
        );
        if hit == Some(tab) {
            self.emit(Event::SelectTab(tab));
        }
    }

    pub(super) fn caption_double_click(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { wparam, .. } = msg;
        if wparam == HTCAPTION as usize {
            self.emit(Event::RenameTitle);
        }
        0
    }

    pub(super) fn wheel(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, message, wparam, lparam } = msg;
        let model = &self.model;
        let delta = point(wparam.cast_signed()).y;
        let mut m = model.borrow_mut();
        let horizontal = message == WM_MOUSEHWHEEL || wparam & 4 != 0;
        if horizontal {
            let direction = if message == WM_MOUSEHWHEEL { delta } else { -delta };
            let width = Viewport::read(hwnd).width;
            let max = m.horizontal_max(width);
            m.scroll_x = (m.horizontal_offset(width) + direction as f32 / 120.0 * 48.0).clamp(0.0, max);
        } else {
            self.pointer.wheel_accum += -delta as f32;
            let step = if m.free_layout && !m.is_list() { 32.0 } else { 1.0 };
            let ticks = (self.pointer.wheel_accum / 120.0).trunc();
            if ticks != 0.0 {
                self.pointer.wheel_accum -= ticks * 120.0;
                let max = Viewport::read(hwnd).grid(&m).max_scroll(m.items.len());
                m.scroll = (m.scroll as f32 + ticks * step).clamp(0.0, max as f32).round() as usize;
            }
        }
        drop(m);
        if let Some(selection) = &mut self.pointer.marquee {
            if selection.rect.is_some() {
                let mut current = point(lparam);
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut current);
                }
                update_marquee(hwnd, &mut model.borrow_mut(), selection, current);
                self.graphics.renderer.marquee = selection.rect;
            }
        }
        invalidate(hwnd);
        0
    }
}
