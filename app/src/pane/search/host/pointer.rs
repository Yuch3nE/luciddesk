//! Pointer actions, context menus and result tooltips.
use super::*;

impl<F: FnMut(Event) -> bool + 'static> SearchWindow<F> {
    pub(super) fn set_cursor(&mut self, hwnd: HWND) -> isize {
        let mut point = POINT::default();
        unsafe {
            GetCursorPos(&raw mut point);
            ScreenToClient(hwnd, &raw mut point);
            SetCursor(LoadCursorW(
                std::ptr::null_mut(),
                if action_at(
                    &self.state,
                    client_width(hwnd),
                    GetWindowTextLengthW(edit(hwnd)) > 0,
                    point.x as f32 / scale(hwnd),
                    point.y as f32 / scale(hwnd),
                )
                .is_some()
                    || row_action_at(
                        &self.state,
                        client_width(hwnd),
                        point.x as f32 / scale(hwnd),
                        point.y as f32 / scale(hwnd),
                    )
                    .is_some()
                {
                    IDC_HAND
                } else if point.y as f32 / scale(hwnd) < TOP
                    && point.x as f32 / scale(hwnd) < client_width(hwnd) - 44.0
                {
                    IDC_IBEAM
                } else {
                    IDC_ARROW
                },
            ));
        }
        1
    }

    pub(super) fn wheel(&mut self, hwnd: HWND, wp: usize) -> isize {
        self.state.hovered = None;
        if let Some(tip) = &mut self.tooltip {
            tip.hide();
        }
        let delta = (wp >> 16) as u16 as i16;
        if delta > 0 {
            self.state.scroll = self.state.scroll.saturating_sub(3);
        } else {
            self.state.scroll =
                (self.state.scroll + 3).min(self.state.entries.len().saturating_sub(self.state.visible_rows));
            self.state.more();
        }
        invalidate(hwnd);
        0
    }

    pub(super) fn right_down(&mut self, hwnd: HWND, lp: isize) -> isize {
        let y = common::point(lp).y as f32 / scale(hwnd);
        if let Some(row) = self.state.row_at(y) {
            unsafe {
                SetFocus(hwnd);
            }
            self.state.select_for_menu(row);
            (self.callback.borrow_mut())(Event::PaneItemFocus);
            invalidate(hwnd);
            let theme = self.model.borrow().app_theme;
            crate::pane::shell_menu::press::begin(hwnd, self.state.selected(), false, theme);
        }
        0
    }

    pub(super) fn left_down(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
        let dpi_scale = scale(hwnd);
        let point = common::point(lp);
        let x = point.x as f32 / dpi_scale;
        let y = point.y as f32 / dpi_scale;
        let width = client_width(hwnd);
        let hit_action = action_at(&self.state, width, unsafe { GetWindowTextLengthW(edit(hwnd)) } > 0, x, y);
        if hit_action == Some(Action::Clear) {
            return Self::clear_input(hwnd);
        }
        if hit_action == Some(Action::Retry) {
            refresh(hwnd);
            return 0;
        }
        if let Some((row, button)) = row_action_at(&self.state, width, x, y) {
            self.last_click = None;
            self.state.select_for_menu(row);
            unsafe {
                SetFocus(hwnd);
            }
            (self.callback.borrow_mut())(Event::PaneItemFocus);
            if button == RowAction::Location {
                action(hwnd, LOCATION, vec![ShellIdentity::from_path(&self.state.entries[row].path)]);
            } else if let Some(bounds) = row_action_rect(button, width, row_top(row, self.state.scroll)) {
                let anchor = crate::pane::menu::screen_button(hwnd, bounds, dpi_scale);
                self.state.show_item_menu(hwnd, anchor, &self.model.borrow(), self.drawing.as_ref(), None);
            }
            if let Some(tip) = &mut self.tooltip {
                tip.hide();
            }
            invalidate(hwnd);
            return 0;
        }
        if y < TOP {
            let editor = edit(hwnd);
            let mut point = common::point(lp);
            unsafe {
                MapWindowPoints(hwnd, editor, &raw mut point, 1);
                if GetFocus() != editor {
                    SetFocus(editor);
                }
                let position = (point.x as u16 as usize) | ((point.y as u16 as usize) << 16);
                SendMessageW(editor, msg, wp, position as isize);
            }
        } else if let Some(row) = self.state.row_at(y) {
            unsafe {
                SetFocus(hwnd);
            }
            let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
            self.state.select(row, ctrl, shift);
            (self.callback.borrow_mut())(Event::PaneItemFocus);
            if !ctrl
                && !shift
                && same_click_target(
                    self.last_click.as_ref(),
                    &self.state.entries[row].path,
                    Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() })),
                )
            {
                action(hwnd, OPEN, self.state.selected());
                self.last_click = None;
            } else {
                self.last_click = Some((self.state.entries[row].path.clone(), Instant::now()));
            }
        }
        invalidate(hwnd);
        0
    }

    pub(super) fn mouse_leave(&mut self, hwnd: HWND) {
        self.state.hovered = None;
        self.state.hovered_action = None;
        self.state.hovered_row_action = None;
        self.error_tip = false;
        if let Some(tip) = &mut self.tooltip {
            tip.hide();
        }
        invalidate(hwnd);
    }

    pub(super) fn mouse_move(&mut self, hwnd: HWND, wp: usize, lp: isize) {
        let point = common::point(lp);
        let s = scale(hwnd);
        let x = point.x as f32 / s;
        let y = point.y as f32 / s;
        let action =
            action_at(&self.state, client_width(hwnd), unsafe { GetWindowTextLengthW(edit(hwnd)) } > 0, x, y);
        if action != self.state.hovered_action {
            self.state.hovered_action = action;
            invalidate(hwnd);
        }
        let row_action = row_action_at(&self.state, client_width(hwnd), x, y);
        let action_changed = row_action != self.state.hovered_row_action;
        if action_changed {
            self.state.hovered_row_action = row_action;
            invalidate(hwnd);
        }
        let hovered = self.state.row_at(y);
        if hovered != self.state.hovered {
            crate::pane::shell_menu::press::hover(hwnd, hovered.is_some(), wp);
        }
        let show_error =
            self.state.failed && self.state.entries.is_empty() && (TOP + 10.0..TOP + 56.0).contains(&y);
        if hovered != self.state.hovered || show_error != self.error_tip || action_changed {
            self.state.hovered = hovered;
            self.error_tip = show_error;
            if self.tooltip.is_none() {
                self.tooltip = crate::pane::tooltip::create(hwnd);
            }
            if let Some(tip) = &mut self.tooltip {
                if let Some((row, button)) = row_action {
                    let key = if button == RowAction::Location {
                        "ui-open-file-location"
                    } else {
                        "ui-search-more-actions"
                    };
                    tip.show(crate::i18n::text(key), row_tooltip_rect(hwnd, row_top(row, self.state.scroll)));
                } else if let Some(row) = hovered {
                    tip.show(
                        &self.state.entries[row].path.to_string_lossy(),
                        row_tooltip_rect(hwnd, row_top(row, self.state.scroll)),
                    );
                } else if show_error {
                    tip.show(
                        self.state.status.as_deref().unwrap_or(crate::i18n::text("ui-please-try-again")),
                        row_tooltip_rect(hwnd, TOP + 10.0),
                    );
                } else {
                    tip.hide();
                }
            }
            invalidate(hwnd);
        }
        luciddesk_ui::input::track_leave(hwnd);
    }

    pub(super) fn context_menu(&mut self, hwnd: HWND, lp: isize) -> isize {
        if let Some(tip) = &mut self.tooltip {
            tip.hide();
        }
        self.state.show_context_menu(hwnd, lp, &self.model.borrow(), self.drawing.as_ref(), &self.callback);
        0
    }
}
