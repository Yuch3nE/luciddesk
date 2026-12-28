//! Resolve a right-click while its window and hit-test data are current.
//! Release every model borrow before showing a popup or dispatching an event.
use super::{MenuOwner, input::Viewport, invalidate, point, update_pointer};
use crate::pane::{
    Event, GroupModel, layout,
    menu::{
        self, Anchor, FlyoutMaterial,
        panel::{self, Checks, dispatch_command},
    },
    shell_menu::{self, press},
    tabs,
};
use luciddesk_core::{PanelId, RectDip, ShellIdentity};
use luciddesk_shell::{FolderMenuResult, ItemMenuAction};
use std::{cell::RefCell, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
};

#[cfg(test)]
mod tests;

struct Target {
    active: PanelId,
    tabs: Vec<PanelId>,
    folder: Option<PathBuf>,
}

impl Target {
    fn capture(model: &GroupModel) -> Self {
        Self {
            active: model.active_tab,
            tabs: model.tabs.iter().map(|t| t.0).collect(),
            folder: model.folder.clone(),
        }
    }

    fn matches(&self, model: &GroupModel) -> bool {
        self.active == model.active_tab
            && self.folder == model.folder
            && self.tabs.iter().copied().eq(model.tabs.iter().map(|t| t.0))
    }
}

enum Destination {
    Monitor,
    Columns,
    Pane(Option<PanelId>),
    Folder,
    Items(ItemTarget),
}

struct ItemTarget {
    index: usize,
    was_selected: bool,
    identities: Vec<ShellIdentity>,
}

impl ItemTarget {
    fn capture(model: &GroupModel, index: usize) -> Self {
        let was_selected = model.selection.contains(&index);
        let identities = if was_selected {
            model.selected_identities()
        } else {
            vec![model.items[index].identity.clone()]
        };
        Self {
            index,
            was_selected,
            identities,
        }
    }

    fn matches(&self, model: &GroupModel) -> bool {
        model.selected_identity_refs().eq(&self.identities)
    }

    fn select(&self, model: &mut GroupModel) -> bool {
        // A deferred request must never reselect a cleared row or follow a reused index.
        if model.selection.contains(&self.index) != self.was_selected {
            return false;
        }
        if self.was_selected {
            if !self.matches(model) {
                return false;
            }
            model.selected = Some(self.index);
        } else {
            let Some(item) = model.items.get(self.index) else {
                return false;
            };
            if self.identities != std::slice::from_ref(&item.identity) {
                return false;
            }
            model.select_item(self.index, false, false);
        }
        true
    }
}

impl Destination {
    fn pointer(model: &GroupModel, viewport: Viewport, local: POINT) -> Self {
        if model.monitor.is_some() {
            return Self::Monitor;
        }
        let (x, y) = viewport.point(local);
        let header = model.content_header();
        let folder = model.folder.is_some() && !model.collapsed;
        if folder && model.is_list() && (header..header + layout::LIST_HEADER).contains(&y) {
            return Self::Columns;
        }
        if let Some(index) = model.hit(viewport.grid(model), x, y, viewport.scale) {
            return Self::Items(ItemTarget::capture(model, index));
        }
        let tab = tabs::hit(model, viewport.width, x, y);
        if folder && tab.is_none() && y >= header {
            return Self::Folder;
        }
        Self::Pane(tab)
    }

    fn keyboard(model: &GroupModel, header_button: bool) -> Self {
        if model.monitor.is_some() {
            return Self::Monitor;
        }
        if header_button {
            return Self::Pane(None);
        }
        let selected = model
            .selected
            .filter(|i| model.selection.contains(i))
            .or_else(|| model.selection.first().copied());
        if let Some(index) = selected.filter(|&index| index < model.items.len()) {
            return Self::Items(ItemTarget::capture(model, index));
        }
        if model.folder.is_some() && !model.collapsed {
            return Self::Folder;
        }
        Self::Pane(None)
    }

    fn keyboard_anchor(&self, hwnd: HWND, viewport: Viewport, model: &GroupModel) -> Anchor {
        let (x, y) = match self {
            Self::Items(items) => {
                let grid = viewport.grid(model);
                let (x, y) = model.cell(grid, items.index);
                (
                    (x + grid.cell_width * 0.5).clamp(0.0, viewport.width),
                    (y + grid.icon_size).clamp(0.0, viewport.height),
                )
            }
            Self::Folder => (16.0, model.content_header() + 48.0),
            _ => {
                let bounds = RectDip::from_bounds(
                    layout::header_button_x(viewport.width, 1),
                    layout::HEADER_INSET,
                    layout::HEADER_BUTTON_SIZE,
                    layout::HEADER_BUTTON_SIZE,
                );
                return menu::screen_button(hwnd, bounds, viewport.scale);
            }
        };
        let mut point = POINT {
            x: (x * viewport.scale).round() as i32,
            y: (y * viewport.scale).round() as i32,
        };
        unsafe { ClientToScreen(hwnd, &raw mut point) };
        Anchor::Point(point)
    }
}

pub(super) fn prepare(hwnd: HWND, local: POINT, model: &GroupModel) {
    // A press only predicts the selection. It must never move focus or select a row.
    if let Destination::Items(items) = Destination::pointer(model, Viewport::read(hwnd), local) {
        press::begin(hwnd, items.identities, true, model.app_theme);
    }
}

pub(super) struct Request {
    owner: MenuOwner,
    target: Target,
    destination: Destination,
    anchor: Anchor,
    backdrop: FlyoutMaterial,
    extended: bool,
    prepared: Option<press::Prepared>,
}

impl Request {
    pub(super) fn capture(
        hwnd: HWND, wparam: usize, lparam: isize, model: &GroupModel,
        renderer: &crate::pane::render::Renderer,
    ) -> Self {
        let viewport = Viewport::read(hwnd);
        let (destination, anchor) = if lparam == -1 {
            // Only the header button posts WM_CONTEXTMENU with no source HWND.
            let destination = Destination::keyboard(model, wparam == 0);
            let anchor = destination.keyboard_anchor(hwnd, viewport, model);
            (destination, anchor)
        } else {
            let screen = point(lparam);
            let mut local = screen;
            unsafe { ScreenToClient(hwnd, &raw mut local) };
            (
                Destination::pointer(model, viewport, local),
                Anchor::Point(screen),
            )
        };
        let prepared =
            press::claim(hwnd, lparam).filter(|_| matches!(destination, Destination::Items(_)));
        let backdrop = FlyoutMaterial::panel(model, || {
            let mut point = anchor.point();
            unsafe { ScreenToClient(hwnd, &raw mut point) };
            renderer.menu_ink([point.x as f32 / viewport.scale, point.y as f32 / viewport.scale])
        });
        Self {
            owner: MenuOwner::capture(hwnd),
            target: Target::capture(model),
            destination,
            anchor,
            backdrop,
            extended: shell_menu::extended_requested(),
            prepared,
        }
    }

    fn current(&self, model: &RefCell<GroupModel>) -> bool {
        self.owner.is_current() && self.target.matches(&model.borrow())
    }

    fn reset_pointer(&self, model: &RefCell<GroupModel>) {
        let hwnd = self.owner.hwnd();
        update_pointer(hwnd, model, None);
        invalidate(hwnd);
    }

    pub(super) fn show(
        mut self,
        model: &RefCell<GroupModel>,
        events: &RefCell<impl FnMut(Event) -> bool>,
    ) {
        let prepared = self.prepared.take();
        let event = |value| self.current(model) && (events.borrow_mut())(value);
        // Handoffs between non-activating panes need not generate WM_SETFOCUS.
        event(Event::PaneItemFocus);
        if !self.current(model) {
            return;
        }

        let hwnd = self.owner.hwnd();
        let pinned = super::is_pinned(hwnd);
        let (rows, tab) = match &self.destination {
            Destination::Items(items) => {
                if let Some(rename) = self.show_items(model, items, prepared) {
                    event(rename);
                }
                return;
            }
            Destination::Folder => {
                if let Some(created) = self.show_folder(model) {
                    event(created);
                }
                return;
            }
            Destination::Monitor => (panel::monitor_entries(&model.borrow(), pinned), None),
            Destination::Columns => (
                panel::column_entries(model.borrow().folder_visible_columns),
                None,
            ),
            Destination::Pane(tab) => {
                self.reset_pointer(model);
                (menu::pane_entries(&model.borrow(), pinned, *tab), *tab)
            }
        };

        let (theme, checks) = {
            let m = model.borrow();
            (
                m.app_theme,
                Checks::capture(&m, pinned),
            )
        };
        let command = menu::show_entries(hwnd, self.anchor, theme, self.backdrop, rows);
        if !self.current(model) {
            return;
        }
        if matches!(self.destination, Destination::Pane(_)) {
            self.reset_pointer(model);
        }
        dispatch_command(command, tab, checks, model, event);
    }

    fn show_items(
        &self,
        model: &RefCell<GroupModel>,
        items: &ItemTarget,
        prepared: Option<press::Prepared>,
    ) -> Option<Event> {
        if !items.select(&mut model.borrow_mut()) {
            return None;
        }
        let menu = {
            let m = model.borrow();
            shell_menu::ItemMenu {
                owner: &self.owner,
                anchor: self.anchor,
                items: &items.identities,
                theme: m.app_theme,
                backdrop: self.backdrop,
                allow_rename: true,
                extended: self.extended,
            }
        };
        let action = menu.show(prepared, || {
            let m = model.borrow();
            self.target.matches(&m) && items.matches(&m)
        });
        match (action, items.identities.as_slice()) {
            (ItemMenuAction::Rename, [identity]) => Some(Event::RenameItem(identity.clone())),
            _ => None,
        }
    }

    fn show_folder(&self, model: &RefCell<GroupModel>) -> Option<Event> {
        let path = self.target.folder.as_deref()?;
        model.borrow_mut().clear_selection();
        self.reset_pointer(model);
        let theme = model.borrow().app_theme;
        let valid = || self.current(model) && model.borrow().selection.is_empty();
        let result = shell_menu::run_folder(
            self.owner.hwnd(),
            self.anchor.point(),
            path,
            self.extended,
            theme,
            valid,
        );
        if self.current(model) {
            self.reset_pointer(model);
        }
        match result {
            Ok(FolderMenuResult::Invoked {
                created: Some(path),
            }) => Some(Event::FolderItemCreated(path)),
            Ok(_) => None,
            Err(message) => {
                crate::error_report::error_in(0, "folder.menu", &message);
                None
            }
        }
    }
}
