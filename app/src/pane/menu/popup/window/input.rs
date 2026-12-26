//! Pointer and keyboard navigation share a single focus and activation path.
use super::{Input, Window};
use crate::pane::{
    dropdown,
    menu::{
        MenuTarget, SubmenuHover, action_button_rect, cancel_submenu_hover, closes_menu,
        keyboard_focus, pointer_hit_styled, pointer_row_styled,
        popup::{Content, Level, PendingChild},
        row_top_styled, shift_f10_matches,
    },
    tooltip::Tooltip,
    window::common,
};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{
            GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
            VK_DOWN, VK_END, VK_ESCAPE, VK_F4, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
            VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
        },
        WindowsAndMessaging::{
            GetCursorPos, PostMessageW, SetTimer, WM_CAPTURECHANGED, WM_CHAR, WM_KEYDOWN,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SYSKEYDOWN, WM_TIMER,
            WindowFromPoint,
        },
    },
};

const SUBMENU_DELAY_MS: u32 = 200;

impl Input {
    fn update_action_tooltip(&mut self, hwnd: HWND, level: &Level) {
        let active = self.action();
        let action_bar = &level.action_bar;
        let scale = level.screen.scale();
        let width = level.bounds.right - level.bounds.left;
        let menu_height = self.menu_height;
        let tip = &mut self.action_tip;
        if let (Some(bar), Some(idx)) = (action_bar.as_ref(), active)
            && let Some(button) = bar.buttons.get(idx)
        {
            if tip.is_none() {
                *tip = Tooltip::new(hwnd);
            }
            if let Some(t) = tip.as_mut() {
                let r = action_button_rect(bar, idx, width as f32 / scale, menu_height);
                t.show(
                    &button.tooltip_text(),
                    RECT {
                        left: (r.x * scale).round() as i32,
                        top: (r.y * scale).round() as i32,
                        right: ((r.x + r.width) * scale).round() as i32,
                        bottom: ((r.y + r.height) * scale).round() as i32,
                    },
                );
            }
        } else if let Some(t) = tip.as_mut() {
            t.hide();
        }
    }

    fn scroll(
        &mut self,
        hwnd: HWND,
        level: &Level,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> bool {
        if self.metrics.viewport.is_none() {
            return false;
        }
        let rows = level.entries.rows();
        let scale = level.screen.scale();
        let step = match message {
            WM_MOUSEWHEEL => {
                self.wheel_remainder += i32::from(((wparam >> 16) as u16).cast_signed());
                let ticks = self.wheel_remainder / 120;
                self.wheel_remainder %= 120;
                if ticks == 0 {
                    return true;
                }
                Some(-3 * ticks as isize)
            }
            WM_LBUTTONDOWN => {
                let y = f32::from(((lparam >> 16) as u16).cast_signed()) / scale;
                self.metrics.button_at(rows.len(), y)
            }
            _ => None,
        };
        if let Some(delta) = step {
            cancel_submenu_hover(hwnd, &mut self.submenu_hover);
            self.metrics.scroll(rows, delta);
            self.focus = None;
            self.down = None;
            self.update_action_tooltip(hwnd, level);
            common::invalidate(hwnd);
            return true;
        }

        false
    }

    fn submenu_target(&mut self, hwnd: HWND, level: &Level, timer: usize) -> Option<MenuTarget> {
        let hover = self.submenu_hover.filter(|hover| hover.timer == timer)?;
        cancel_submenu_hover(hwnd, &mut self.submenu_hover);
        let mut cursor = POINT::default();
        unsafe {
            if GetCursorPos(&raw mut cursor) == 0
                || WindowFromPoint(cursor) != hwnd
                || ScreenToClient(hwnd, &raw mut cursor) == 0
            {
                return None;
            }
        }
        let rows = level.entries.rows();
        let scale = level.screen.scale();
        let hit = pointer_row_styled(
            rows,
            level.action_bar.as_ref(),
            self.metrics,
            (level.bounds.right - level.bounds.left) as f32 / scale,
            cursor.x as f32 / scale,
            cursor.y as f32 / scale,
        );
        hover.target(rows, self.row(), hit).map(MenuTarget::Row)
    }
}

impl Window {
    pub(super) fn handle_input(
        &mut self,
        hwnd: HWND,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> Option<isize> {
        let level = &self.level;
        if self.input.scroll(hwnd, level, message, wparam, lparam) {
            return Some(0);
        }
        let mut activate = None;
        match message {
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                activate = self.pointer(hwnd, message, lparam);
            }
            WM_MOUSEWHEEL if self.content.picker().is_some() => {
                let popup = self.content.picker_mut()?;
                if popup
                    .model
                    .wheel(i32::from(((wparam >> 16) as u16).cast_signed()))
                {
                    popup.hide_tip();
                    self.input.down = None;
                    self.input.focus = None;
                    popup.model.focus = None;
                    common::invalidate(hwnd);
                }
            }
            WM_CAPTURECHANGED if self.content.picker().is_some() => {
                let popup = self.content.picker_mut()?;
                popup.model.scroll.grab = None;
                self.input.down = None;
                common::invalidate(hwnd);
            }
            WM_MOUSELEAVE => {
                self.input.tracking_pointer = false;
                cancel_submenu_hover(hwnd, &mut self.input.submenu_hover);
                self.input.down = None;
                if let Some(tip) = &mut self.input.action_tip {
                    tip.hide();
                }
                if let Some(popup) = self.content.picker_mut() {
                    popup.hide_tip();
                    popup.model.scroll.hovered = false;
                    self.input.pointer_selected = false;
                    self.input.focus = popup.model.focus.map(MenuTarget::Row);
                    common::invalidate(hwnd);
                } else if self.input.pointer_selected && !level.child_active.get() {
                    self.input.pointer_selected = false;
                    let changed = self.input.focus.take().is_some();
                    if changed {
                        common::invalidate(hwnd);
                    }
                }
            }

            WM_CHAR | WM_KEYDOWN | WM_SYSKEYDOWN if self.content.picker().is_some() => {
                return self.picker_key(hwnd, message, wparam, lparam);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => return self.key(hwnd, message, wparam),
            WM_TIMER
                if self
                    .input
                    .submenu_hover
                    .is_some_and(|hover| hover.timer == wparam) =>
            {
                activate = self.input.submenu_target(hwnd, level, wparam);
            }
            _ => return None,
        }
        self.activate(activate, message, wparam);
        Some(0)
    }

    // An unrevealed row cannot be clicked. A scrollbar drag owns the
    // pointer through button-up, even if the cursor moves over a row.
    fn picker_consumes_pointer(&mut self, hwnd: HWND, message: u32, point: POINT) -> bool {
        let Some(popup) = self.content.picker_mut() else {
            return false;
        };
        let bounds = self.level.bounds;
        let scale = self.level.screen.scale();
        let width_dip = (bounds.right - bounds.left) as f32 / scale;
        let height = bounds.bottom - bounds.top;
        let height_dip = height as f32 / scale;
        let x = point.x as f32 / scale;
        let y = point.y as f32 / scale;
        let over_scrollbar = self.level.entries.rows().len() > popup.model.visible
            && (width_dip - dropdown::SCROLL_HIT_WIDTH..width_dip).contains(&x)
            && self.visual.painted_band.contains(&point.y);
        if popup.model.scroll.hovered != over_scrollbar {
            popup.model.scroll.hovered = over_scrollbar;
            common::invalidate(hwnd);
        }
        if (0..height).contains(&point.y) && !self.visual.painted_band.contains(&point.y) {
            self.input.down = None;
            popup.hide_tip();
            if self.input.pointer_selected {
                self.input.pointer_selected = false;
                self.input.focus = popup.model.focus.map(MenuTarget::Row);
                common::invalidate(hwnd);
            }
            if message == WM_LBUTTONUP && popup.model.scroll.grab.take().is_some() {
                unsafe {
                    ReleaseCapture();
                }
                common::invalidate(hwnd);
            }
            return true;
        }
        if message == WM_LBUTTONDOWN
            && over_scrollbar
            && let Some((top, thumb)) = popup.model.scrollbar(height_dip)
        {
            popup.model.scroll.grab = Some(if y >= top && y <= top + thumb {
                y - top
            } else {
                thumb / 2.0
            });
            unsafe {
                SetCapture(hwnd);
            }
        }
        if let Some(grab) = popup.model.scroll.grab {
            popup.model.drag_scrollbar(y, grab, height_dip);
            popup.hide_tip();
            self.input.down = None;
            self.input.focus = None;
            popup.model.focus = None;
            if message == WM_LBUTTONUP {
                popup.model.scroll.grab = None;
                unsafe {
                    ReleaseCapture();
                }
            }
            common::invalidate(hwnd);
            return true;
        }
        false
    }

    fn pointer(&mut self, hwnd: HWND, message: u32, lparam: isize) -> Option<MenuTarget> {
        let point = common::point(lparam);
        if message == WM_MOUSEMOVE && !self.input.tracking_pointer {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            self.input.tracking_pointer = unsafe { TrackMouseEvent(&raw mut tracking) } != 0;
        }
        if (self.content.picker().is_some() || self.input.metrics.viewport.is_some())
            && message == WM_MOUSEMOVE
        {
            let current = POINT {
                x: self.level.bounds.left + point.x,
                y: self.level.bounds.top + point.y,
            };
            if current.x == self.input.pointer.x && current.y == self.input.pointer.y {
                return None;
            }
            self.input.pointer = current;
        }
        if self.picker_consumes_pointer(hwnd, message, point) {
            return None;
        }

        let level = &self.level;
        let rows = level.entries.rows();
        let scale = level.screen.scale();
        let width = (level.bounds.right - level.bounds.left) as f32 / scale;
        let x = point.x as f32 / scale;
        let y = point.y as f32 / scale;
        let hit = match &mut self.content {
            Content::Picker(popup) => {
                let row = popup.model.hit(x, y, width);
                if message == WM_MOUSEMOVE {
                    popup.hover_tip(hwnd, rows, row, scale);
                }
                row.map(MenuTarget::Row)
            }
            Content::Menu { .. } => pointer_hit_styled(
                rows,
                level.action_bar.as_ref(),
                self.input.metrics,
                width,
                x,
                y,
            ),
        };

        if self.input.focus != hit || !self.input.pointer_selected && message == WM_MOUSEMOVE {
            self.input.focus = hit;
            cancel_submenu_hover(hwnd, &mut self.input.submenu_hover);
            if message == WM_MOUSEMOVE {
                self.input.update_action_tooltip(hwnd, level);
                if let Some(MenuTarget::Row(row)) = hit
                    && !rows[row].children.is_empty()
                {
                    // A previous row's timer message may already be in the queue.
                    let timer = self.input.next_submenu_timer;
                    self.input.next_submenu_timer += 1;
                    if unsafe { SetTimer(hwnd, timer, SUBMENU_DELAY_MS, None) } != 0 {
                        self.input.submenu_hover = Some(SubmenuHover { row, timer });
                    }
                }
            }
            common::invalidate(hwnd);
        }
        self.input.pointer_selected = true;
        if message == WM_LBUTTONDOWN {
            cancel_submenu_hover(hwnd, &mut self.input.submenu_hover);
            self.input.down = hit;
        }
        if message == WM_LBUTTONUP && self.input.down.take() == hit {
            cancel_submenu_hover(hwnd, &mut self.input.submenu_hover);
            return hit;
        }

        None
    }

    fn picker_key(
        &mut self,
        hwnd: HWND,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> Option<isize> {
        let level = &self.level;
        let owner = level.owner;
        let mut activate = None;
        let popup = self.content.picker_mut()?;
        match message {
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam as u32) {
                    popup.model.type_char(ch, Instant::now());
                    self.input.pointer_selected = false;
                    self.input.focus = popup.model.focus.map(MenuTarget::Row);
                    popup.hide_tip();
                    common::invalidate(hwnd);
                }
            }
            WM_SYSKEYDOWN if matches!(wparam as u16, VK_UP | VK_DOWN) => {
                level.done.set(true);
            }
            WM_KEYDOWN => {
                popup.hide_tip();
                let page = i32::try_from(popup.model.visible.saturating_sub(1).max(1)).unwrap_or(1);
                match wparam as u16 {
                    VK_ESCAPE | VK_F4 => level.done.set(true),
                    VK_TAB => {
                        level.done.set(true);
                        unsafe {
                            PostMessageW(owner, WM_KEYDOWN, wparam, lparam);
                        }
                    }
                    VK_RETURN | VK_SPACE => {
                        activate = self.input.row().or(popup.model.focus).map(MenuTarget::Row);
                    }
                    VK_UP => popup.model.step(-1),
                    VK_DOWN => popup.model.step(1),
                    VK_HOME => popup.model.edge(false),
                    VK_END => popup.model.edge(true),
                    VK_PRIOR => popup.model.step(-page),
                    VK_NEXT => popup.model.step(page),
                    _ => {}
                }
                self.input.pointer_selected = false;
                self.input.focus = popup.model.focus.map(MenuTarget::Row);
                common::invalidate(hwnd);
            }

            _ => return None,
        }
        self.activate(activate, message, wparam);
        Some(0)
    }

    fn key(&mut self, hwnd: HWND, message: u32, wparam: usize) -> Option<isize> {
        let level = &self.level;
        let rows = level.entries.rows();
        let action_bar = &level.action_bar;
        let parent_row = level.parent_row;
        let show_more_command = level.appearance.style.more();
        let mut activate = None;
        let key = wparam as u16;
        let shift_down = unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0;
        if let Some(more_id) = shift_f10_matches(key, shift_down, show_more_command) {
            cancel_submenu_hover(hwnd, &mut self.input.submenu_hover);
            level.select(more_id);
            return Some(0);
        }
        if message == WM_SYSKEYDOWN {
            return None;
        }
        cancel_submenu_hover(hwnd, &mut self.input.submenu_hover);
        let current_focus = self.input.focus;
        if closes_menu(key, parent_row.is_some()) {
            level.done.set(true);
        } else if matches!(key, VK_LEFT | VK_RIGHT) && self.input.action().is_some() {
            self.input.pointer_selected = false;
            if let Some(MenuTarget::Action(idx)) =
                keyboard_focus(rows, action_bar.as_ref(), current_focus, key)
            {
                self.input.focus = Some(MenuTarget::Action(idx));
                self.input.update_action_tooltip(hwnd, level);
                common::invalidate(hwnd);
            }
        } else if matches!(key, VK_RETURN | VK_SPACE | VK_RIGHT) {
            self.input.pointer_selected = false;
            activate = current_focus;
        } else if matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END)
            || self.input.metrics.viewport.is_some() && matches!(key, VK_PRIOR | VK_NEXT)
        {
            self.input.pointer_selected = false;
            let next = if matches!(key, VK_PRIOR | VK_NEXT) {
                self.input
                    .metrics
                    .page(rows, self.input.row(), key == VK_NEXT)
                    .map(MenuTarget::Row)
            } else {
                keyboard_focus(rows, action_bar.as_ref(), current_focus, key)
            };
            self.input.focus = next;
            if let Some(index) = self.input.row() {
                self.input.metrics.reveal(rows, index);
            } else if let Some(bar) = action_bar.as_ref() {
                self.input
                    .metrics
                    .scroll(rows, if bar.bottom { isize::MAX } else { isize::MIN });
            }
            self.input.update_action_tooltip(hwnd, level);
            common::invalidate(hwnd);
        }

        self.activate(activate, message, wparam);
        Some(0)
    }

    fn activate(&mut self, activate: Option<MenuTarget>, message: u32, wparam: usize) {
        let level = &self.level;
        let rows = level.entries.rows();
        let action_bar = &level.action_bar;
        match activate {
            Some(MenuTarget::Action(idx)) => {
                if let Some(button) = action_bar.as_ref().and_then(|bar| bar.buttons.get(idx))
                    && button.enabled
                {
                    level.select(button.id);
                }
            }
            Some(MenuTarget::Row(index)) if rows[index].enabled => {
                if rows[index].children.is_empty() {
                    if message != WM_KEYDOWN || wparam as u16 != VK_RIGHT {
                        if let Some(popup) = self.content.picker_mut() {
                            popup.model.current = Some(index);
                        }
                        level.select(rows[index].id);
                    }
                } else if !level.child_active.get()
                    && let Content::Menu { renderer, .. } = &self.content
                {
                    let row_y =
                        row_top_styled(rows, index, action_bar.as_ref(), self.input.metrics);
                    level.pending.set(Some(PendingChild {
                        renderer: Box::new(renderer.submenu()),
                        index,
                        initial_focus: message == WM_KEYDOWN,
                        row_y,
                    }));
                }
            }
            _ => {}
        }
    }
}
