//! Native edit notifications, query wakes, navigation and commands.
use super::*;

impl<F: FnMut(Event) -> bool + 'static> SearchWindow<F> {
    pub(super) fn focus_input(hwnd: HWND) -> isize {
        let editor = edit(hwnd);
        if !editor.is_null() {
            unsafe {
                SetFocus(editor);
                SendMessageW(editor, EM_SETSEL, 0, -1);
            }
        }
        0
    }

    pub(super) fn clear_input(hwnd: HWND) -> isize {
        unsafe {
            SetWindowTextW(edit(hwnd), windows_sys::w!(""));
            SetFocus(edit(hwnd));
        }
        0
    }

    pub(super) fn input_changed(&mut self, hwnd: HWND) -> isize {
        let value = text(edit(hwnd));
        if value.trim().is_empty() {
            if let Some(drawing) = self.drawing.as_mut() {
                drawing.clear_icons();
            }
        }
        invalidate(hwnd);
        if value.trim() != self.state.query {
            if let Some(tip) = &mut self.tooltip {
                tip.hide();
            }
            self.last_click = None;
            self.state.change(value);
            resize(hwnd, &mut self.state);
        }
        0
    }

    pub(super) fn queue_input(hwnd: HWND) -> isize {
        unsafe {
            PostMessageW(hwnd, INPUT, 0, 0);
        }
        0
    }

    pub(super) fn poll_results(&mut self, hwnd: HWND) -> isize {
        self.state.wake.received();
        unsafe {
            KillTimer(hwnd, POLL);
        }
        let previous_total = self.state.total;
        if self.state.tick() {
            self.last_click = None;
            if let Some(tip) = &mut self.tooltip {
                tip.hide();
            }
            resize(hwnd, &mut self.state);
            sync_editor(&self.input, hwnd, &self.model, self.drawing.as_ref().and_then(Drawing::resolved_light));
        } else if self.state.total != previous_total || self.state.busy {
            // Count-only changes affect the footer, not the row interactions.
            invalidate(hwnd);
        }
        if let Some(due) = self.state.due {
            let delay =
                due.saturating_duration_since(Instant::now()).as_nanos().div_ceil(1_000_000).clamp(1, 60_000)
                    as u32;
            unsafe {
                SetTimer(hwnd, POLL, delay, None);
            }
        }
        0
    }

    pub(super) fn clear_selection(&mut self, hwnd: HWND) -> isize {
        self.state.selection_mut().clear();
        self.state.focused = None;
        self.state.anchor = None;
        self.last_click = None;
        invalidate(hwnd);
        0
    }

    pub(super) fn peek_selection(&mut self, hwnd: HWND) -> isize {
        action(hwnd, PEEK, self.state.selected());
        0
    }

    pub(super) fn key_down(&mut self, hwnd: HWND, wp: usize, lp: isize) -> Option<isize> {
        let mods = crate::pane::keyboard::Modifiers::current();
        let key = wp as u16;
        if mods.ctrl && key == 0x4c {
            return Some(Self::focus_input(hwnd));
        }
        if key == VK_ESCAPE {
            return Some(Self::clear_input(hwnd));
        }
        if mods.ctrl && key == 0x41 {
            if !self.state.replacing {
                let rows = 0..self.state.entries.len();
                self.state.selection_mut().extend(rows);
            }
            (self.callback.borrow_mut())(Event::PaneItemFocus);
            invalidate(hwnd);
            return Some(0);
        }
        if matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT) {
            if key == VK_UP && self.state.focused == Some(0) && !mods.ctrl && !mods.shift {
                unsafe {
                    SetFocus(edit(hwnd));
                }
                invalidate(hwnd);
                return Some(0);
            }
            if !self.state.entries.is_empty() && !self.state.replacing {
                let current = self.state.focused.unwrap_or(0);
                let index = match key {
                    VK_UP => current.saturating_sub(1),
                    VK_DOWN => {
                        if self.state.focused.is_none() {
                            0
                        } else {
                            current + 1
                        }
                    }
                    VK_HOME => 0,
                    VK_END => self.state.entries.len() - 1,
                    VK_PRIOR => current.saturating_sub(self.state.visible_rows),
                    _ => current + self.state.visible_rows,
                }
                .min(self.state.entries.len() - 1);
                self.state.move_focus(index, mods.ctrl, mods.shift);
                self.state.more();
                (self.callback.borrow_mut())(Event::PaneItemFocus);
                invalidate(hwnd);
            }
            return Some(0);
        }
        let command = if crate::pane::peek::matches(key, &mods, lp & (1 << 30) != 0) {
            Some(PEEK)
        } else {
            match key {
                VK_RETURN => Some(if mods.ctrl { LOCATION } else { OPEN }),
                VK_F5 => Some(REFRESH),
                VK_DELETE if !mods.shift && !mods.ctrl && !mods.alt => Some(DELETE),
                0x43 if mods.ctrl => Some(if mods.shift { COPY_PATH } else { COPY }),
                0x58 if mods.ctrl => Some(CUT),
                _ => None,
            }
        };
        if let Some(command) = command {
            if lp & (1 << 30) == 0 {
                if command == REFRESH {
                    unsafe {
                        PostMessageW(hwnd, WM_COMMAND, command, 0);
                    }
                } else {
                    action(hwnd, command, self.state.selected());
                }
            }
            return Some(0);
        }
        None
    }

    pub(super) fn command(&mut self, hwnd: HWND, wp: usize) -> isize {
        if wp == REFRESH {
            self.last_click = None;
            self.state.change(text(edit(hwnd)));
            resize(hwnd, &mut self.state);
        } else {
            action(hwnd, wp, self.state.selected());
        }
        0
    }
}
