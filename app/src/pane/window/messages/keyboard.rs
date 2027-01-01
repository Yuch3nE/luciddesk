//! Pane and tab shortcuts, navigation and keyboard selection.
use super::{HWND, PaneWindow, WindowMessage};
use crate::pane::keyboard::{self, Command, Modifiers};
use crate::pane::window::{Event, PostMessageW, ReleaseCapture, Viewport, WM_CONTEXTMENU, invalidate};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_LEFT;

impl<F: FnMut(Event) -> bool + 'static> PaneWindow<F> {
    pub(super) fn tab_shortcut(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { wparam, .. } = msg;
        let model = &self.model;
        match wparam {
            0x09 => {
                let step = if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) } < 0 {
                    -1
                } else {
                    1
                };
                let next = {
                    let model = model.borrow();
                    crate::pane::tabs::adjacent_from(&model, model.active_tab, step)
                };
                if let Some(next) = next {
                    self.emit(Event::SelectTab(next));
                }
            }
            0x54 => {
                if model.borrow().folder.is_none() {
                    self.emit(Event::NewTab);
                }
            }
            _ => {
                self.emit(Event::CloseTab);
            }
        }
        0
    }

    pub(super) fn key_down(&mut self, msg: WindowMessage) -> Option<isize> {
        let WindowMessage { hwnd, wparam, lparam, .. } = msg;
        let model = &self.model;
        let modifiers = Modifiers::current();
        if model.borrow().folder.is_some()
            && model.borrow().renaming.is_none()
            && modifiers.alt
            && !modifiers.ctrl
            && !modifiers.shift
            && wparam as u16 == VK_LEFT
        {
            self.emit(Event::FolderBack);
            return Some(0);
        }
        if model.borrow().renaming.is_some() {
            return None;
        }
        let repeated = lparam & (1 << 30) != 0;
        let key = u16::try_from(wparam).ok()?;
        let command = if crate::pane::peek::matches(key, &modifiers, repeated) {
            Command::Peek
        } else {
            keyboard::command(key, &modifiers, repeated)?
        };
        match command {
            Command::Cancel => {
                if let Some(selection) = self.pointer.marquee.take() {
                    selection.restore(&mut model.borrow_mut());
                    self.graphics.renderer.marquee = None;
                    unsafe {
                        ReleaseCapture();
                    }
                } else if self.pointer.item_drag.press.take().is_some() {
                    self.pointer.item_drag.cancel();
                    unsafe {
                        ReleaseCapture();
                    }
                } else {
                    model.borrow_mut().clear_selection();
                }
                invalidate(hwnd);
            }
            Command::Open => {
                self.emit(Event::ActivateSelection);
            }
            Command::Peek => {
                self.emit(Event::Peek);
            }
            Command::Rename => {
                let identity = {
                    let m = model.borrow();
                    if m.selection.len() == 1 {
                        m.selection.first().and_then(|i| m.items.get(*i)).map(|i| i.identity.clone())
                    } else {
                        None
                    }
                };
                if let Some(identity) = identity {
                    self.emit(Event::RenameItem(identity));
                }
            }
            Command::SelectAll => {
                model.borrow_mut().select_all();
                if !model.borrow().selection.is_empty() {
                    self.emit(Event::PaneItemFocus);
                }
                invalidate(hwnd);
            }
            Command::ToggleSelection => {
                let mut m = model.borrow_mut();
                let index = m.selected.or_else(|| (!m.items.is_empty()).then_some(0));
                if let Some(index) = index {
                    m.select_item(index, true, false);
                }
                drop(m);
                if index.is_some() {
                    self.emit(Event::PaneItemFocus);
                }
                invalidate(hwnd);
            }
            Command::Refresh => {
                self.emit(Event::Refresh);
            }
            Command::File(command) => {
                self.emit(Event::FileCommand(command));
            }
            Command::Menu => unsafe {
                PostMessageW(hwnd, WM_CONTEXTMENU, hwnd as usize, -1);
            },
            Command::Navigate(key) => self.navigate(hwnd, key, &modifiers),
        }
        Some(0)
    }

    fn navigate(&mut self, hwnd: HWND, key: u16, modifiers: &Modifiers) {
        let mut m = self.model.borrow_mut();
        if m.collapsed {
            return;
        }
        let viewport = Viewport::read(hwnd);
        let grid = viewport.grid(&m);
        let next = m.next_selection(key, grid);
        if let Some(next) = next {
            if modifiers.ctrl && !modifiers.shift {
                if m.selection_anchor.is_none() {
                    m.selection_anchor = m.selected;
                }
                m.selected = Some(next);
            } else {
                m.select_item(next, modifiers.ctrl, modifiers.shift);
            }
            m.ensure_visible(grid, next, viewport.scale);
        }
        drop(m);
        if next.is_some() {
            self.emit(Event::PaneItemFocus);
        }
        invalidate(hwnd);
    }
}
