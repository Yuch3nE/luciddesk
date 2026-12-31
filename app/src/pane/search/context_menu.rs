//! Result rows share the file menu with panes. Only empty space has local commands.
use super::{Event, GroupModel, Search, common, invalidate, keyboard_menu_point, refresh, scale};
use crate::pane::{
    menu::{self, Anchor, FlyoutMaterial},
    shell_menu::{self, ItemMenu, press},
    window::MenuOwner,
};
use luciddesk_shell::ItemMenuAction;
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::WindowsAndMessaging::{GetClientRect, PostMessageW, WM_CLOSE},
};

impl Search {
    pub(super) fn select_for_menu(&mut self, row: usize) {
        if !self.selection.contains(&row) {
            self.select(row, false, false);
        }
    }

    fn menu_point(&mut self, hwnd: HWND, position: isize) -> POINT {
        let dpi = scale(hwnd);
        if position == -1 {
            let mut rect = RECT::default();
            unsafe { GetClientRect(hwnd, &raw mut rect) };
            let mut point = keyboard_menu_point(self.focused, self.scroll, rect, dpi);
            unsafe { ClientToScreen(hwnd, &raw mut point) };
            return point;
        }
        let point = common::point(position);
        let mut local = point;
        unsafe { ScreenToClient(hwnd, &raw mut local) };
        if let Some(row) = self.row_at(local.y as f32 / dpi) {
            self.select_for_menu(row);
        } else {
            self.selection_mut().clear();
        }
        point
    }

    pub(super) fn show_context_menu(
        &mut self,
        hwnd: HWND,
        position: isize,
        model: &GroupModel,
        drawing: Option<&super::Drawing>,
        event: &Rc<RefCell<impl FnMut(Event) -> bool + 'static>>,
    ) {
        let anchor = Anchor::Point(self.menu_point(hwnd, position));
        invalidate(hwnd);
        let prepared = press::claim(hwnd, position);
        if !self.replacing && !self.selection.is_empty() {
            self.show_item_menu(hwnd, anchor, model, drawing, prepared);
        } else {
            drop(prepared);
            show_background(hwnd, anchor, model, drawing, Rc::clone(event));
        }
    }

    pub(super) fn show_item_menu(
        &mut self,
        hwnd: HWND,
        anchor: Anchor,
        model: &GroupModel,
        drawing: Option<&super::Drawing>,
        prepared: Option<press::Prepared>,
    ) {
        let items = self.selected();
        if items.is_empty() {
            return;
        }
        // The window owns the selection. A query or selection change revokes
        // this snapshot without borrowing the window state across a menu loop.
        let selection = Rc::downgrade(self.menu_selection.insert(Rc::new(())));
        let owner = MenuOwner::capture(hwnd);
        let theme = model.app_theme;
        let backdrop = FlyoutMaterial::panel(model, || drawing.map_or_else(Default::default, super::Drawing::menu_ink));
        let extended = shell_menu::extended_requested();
        shell_menu::defer(move || {
            let menu = ItemMenu {
                owner: &owner,
                anchor,
                items: &items,
                theme,
                backdrop,
                allow_rename: false,
                extended,
            };
            if menu.show(prepared, || selection.upgrade().is_some()) == ItemMenuAction::Deleted
                && owner.is_current()
            {
                refresh(hwnd);
            }
        });
    }
}

fn show_background(
    hwnd: HWND,
    anchor: Anchor,
    model: &GroupModel,
    drawing: Option<&super::Drawing>,
    event: Rc<RefCell<impl FnMut(Event) -> bool + 'static>>,
) {
    const SETTINGS: i32 = 201;
    const CLOSE: i32 = 202;
    let owner = MenuOwner::capture(hwnd);
    let theme = model.app_theme;
    let backdrop = FlyoutMaterial::panel(model, || drawing.map_or_else(Default::default, super::Drawing::menu_ink));
    shell_menu::defer(move || {
        if !owner.is_current() {
            return;
        }
        let entries = vec![
            menu::entry(SETTINGS, crate::i18n::text("ui-settings"), crate::pane::control_style::SETTINGS_ICON, ""),
            menu::entry(0, "", "", ""),
            menu::entry(
                CLOSE,
                crate::i18n::text("ui-close-search-panel"),
                menu::CLOSE_ICON,
                "",
            ),
        ];
        let command = menu::show_entries(hwnd, anchor, theme, backdrop, entries);
        if !owner.is_current() {
            return;
        }
        match command {
            SETTINGS => {
                (event.borrow_mut())(Event::Settings);
            }
            CLOSE => unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            },
            _ => {}
        }
    });
}
