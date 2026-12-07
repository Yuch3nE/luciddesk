//! Deferred panel, tab and Shell context menus. Never retain a model borrow across dispatch.
use super::*;
use crate::pane::{layout, menu::Anchor};

pub(super) fn show<F: FnMut(Event) -> bool>(
    hwnd: HWND,
    lparam: isize,
    wparam: usize,
    model: &Rc<RefCell<GroupModel>>,
    events: &Rc<RefCell<F>>,
) {
    let event = |value| (events.borrow_mut())(value);
    // The deferred menu handoff can run without a native focus change.
    event(Event::PaneItemFocus);
    let keyboard = lparam == -1;
    let keyboard_item_menu = keyboard && wparam != 0;
    let screen = (!keyboard).then(|| point(lparam));
    let mut anchor = screen.unwrap_or_default();
    let viewport = input::Viewport::read(hwnd);
    let pane_anchor = || screen.map_or_else(|| header_menu_anchor(hwnd, viewport), Anchor::Point);
    if model.borrow().monitor.is_some() {
        crate::pane::monitor::show_menu(hwnd, pane_anchor(), model, |value| { event(value); });
        return;
    }
    let local = screen.map(|mut point| {
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut point);
        }
        viewport.point(point)
    });
    let column_menu = local.and_then(|(_, y)| {
        let m = model.borrow();
        (m.folder.is_some()
            && m.is_list()
            && !m.collapsed
            && (m.content_header()..m.content_header() + layout::LIST_HEADER).contains(&y))
        .then_some((m.theme, m.backdrop, m.folder_visible_columns))
    });
    if let Some((theme, backdrop, visible)) = column_menu {
        let command = crate::pane::menu::show_entries(
            hwnd,
            Anchor::Point(anchor),
            theme,
            backdrop,
            crate::pane::menu::column_entries(visible),
        );
        dispatch_command(command, None, model, event);
        return;
    }
    let (tab_context, index) = {
        let m = model.borrow();
        if let Some((x, y)) = local {
            (
                crate::pane::tabs::hit(&m, viewport.width, x, y),
                m.hit(viewport.grid(&m), x, y, viewport.scale),
            )
        } else {
            let selected = if keyboard_item_menu {
                m.selected
                    .filter(|i| m.selection.contains(i))
                    .or_else(|| m.selection.first().copied())
            } else {
                None
            };
            (None, selected)
        }
    };
    if let Some(index) = index {
        let (identity, identities) = {
            let mut m = model.borrow_mut();
            if !m.selection.contains(&index) {
                m.select_item(index, false, false);
            }
            m.selected = Some(index);
            (m.items[index].identity.clone(), m.selected_identities())
        };
        if keyboard {
            let m = model.borrow();
            let g = viewport.grid(&m);
            let (x, y) = m.cell(g, index);
            let s = viewport.scale;
            let mut rect = RECT::default();
            unsafe {
                GetClientRect(hwnd, &raw mut rect);
                anchor = POINT {
                    x: ((x + g.cell_width * 0.5) * s)
                        .round()
                        .clamp(0.0, rect.right.max(0) as f32) as i32,
                    y: ((y + g.icon_size) * s)
                        .round()
                        .clamp(0.0, rect.bottom.max(0) as f32) as i32,
                };
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &raw mut anchor);
            }
        }
        invalidate(hwnd);
        if model.borrow().folder.is_some() || !crate::pane::interface_flags::COMPACT_MENU.get() {
            let result = luciddesk_shell::show_file_items_menu(
                windows::Win32::Foundation::HWND(hwnd),
                &identities,
                windows::Win32::Foundation::POINT {
                    x: anchor.x,
                    y: anchor.y,
                },
                crate::i18n::text("ui-open-file-location"),
            );
            match result {
                Ok(true) => {
                    event(Event::RenameItem(identity));
                }
                Ok(false) => {}
                Err(error) => crate::error_report::with_cause(
                    0, "shell.menu.classic", crate::i18n::text("error-operation-title"), &error.to_string(), &error,
                ),
            }
            return;
        }
        let reply = Rc::new(RefCell::new(None));
        event(Event::BeginItemMenu(Rc::clone(&reply)));
        let hook = reply
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err(crate::i18n::text("ui-menu-is-not-ready").into()));
        let hook = match hook {
            Ok(hook) => hook,
            Err(message) => {
                crate::error_report::error_in(0, "shell.menu.acquire", &message);
                return;
            }
        };
        let result =
            crate::pane::shell_menu::show_many(hwnd, &hook, &identities, anchor, keyboard);
        event(Event::EndItemMenu);
        match result {
            Ok(true) => {
                event(Event::RenameItem(identity));
            }
            Ok(false) => {}
            Err(message) => crate::error_report::error_in(0, "shell.menu", &message),
        }
        // Inventory polling detects rename/delete; dismissing a menu must not
        // discard every image and trigger a visible reload.
        return;
    }
    let background = crate::pane::folder_context::is_content_background(
        &model.borrow(),
        local.map(|(_, y)| y),
        keyboard_item_menu,
    );
    if background && tab_context.is_none() {
        model.borrow_mut().clear_selection();
        update_pointer(hwnd, &model, None);
        invalidate(hwnd);
        if keyboard {
            anchor = POINT {
                x: (16.0 * viewport.scale) as i32,
                y: ((model.borrow().content_header() + 48.0) * viewport.scale) as i32,
            };
            unsafe {
                ClientToScreen(hwnd, &raw mut anchor);
            }
        }
        if let Err(message) = crate::pane::folder_context::show(hwnd, anchor, &model, |value| {
            event(value);
        }) {
            crate::error_report::error_in(0, "folder.menu", &message);
        }
        update_pointer(hwnd, &model, None);
        invalidate(hwnd);
        return;
    }
    update_pointer(hwnd, model, None);
    invalidate(hwnd);
    let (theme, backdrop, entries) = {
        let topmost = crate::pane::quick_reveal::permanent_topmost(hwnd);
        let m = model.borrow();
        (m.theme, m.backdrop, crate::pane::menu::pane_entries(&m, topmost, tab_context))
    };
    let command = crate::pane::menu::show_entries(hwnd, pane_anchor(), theme, backdrop, entries);
    update_pointer(hwnd, model, None);
    invalidate(hwnd);
    dispatch_command(command, tab_context, model, event);
}

fn dispatch_command(
    command: i32,
    tab_context: Option<luciddesk_core::PanelId>,
    model: &RefCell<GroupModel>,
    event: impl Fn(Event) -> bool,
) {
    match command {
        25 | 70..=73 => {
            let (target, mut display) = { let m = model.borrow(); (m.active_tab, m.icon_display) };
            let previous = display;
            match command {
                25 => display.icon_only = false,
                70 => display.icon_only = true,
                71 => display.size = luciddesk_core::IconSize::Small,
                72 => display.size = luciddesk_core::IconSize::Medium,
                _ => display.size = luciddesk_core::IconSize::Large,
            }
            if display != previous { event(Event::SetPanelIconDisplay(target, display)); }
            let is_list = model.borrow().is_list();
            if matches!(command, 25 | 70) && is_list { event(Event::ToggleListView); }
        },
        54 => { event(Event::ToggleFixedGrid); },
        55 => { event(Event::ToggleGridAlignment); },
        60..=63 => {
            super::dispatch_sort_menu(model, tab_context, (command - 60) as u8, |action| { event(action); });
        },
        49 => {
            let id = tab_context.unwrap_or(model.borrow().active_tab);
            event(Event::DetachTab(id));
        }
        48 => {
            event(Event::Collapse);
        }
        40 => {
            event(Event::NewTab);
        }
        42 => {
            let id = tab_context.unwrap_or(model.borrow().active_tab);
            event(Event::CloseTabId(id));
        }
        43 => {
            if let Some(id) = tab_context {
                event(Event::RenameTab(id));
            } else {
                event(Event::RenameTitle);
            }
        }
        44 | 45 => {
            let step = if command == 44 { -1 } else { 1 };
            let target = tab_context.unwrap_or_else(|| model.borrow().active_tab);
            event(Event::MoveTabId(target, step));
        }
        46 | 47 => {
            let next = {
                let model = model.borrow();
                crate::pane::tabs::adjacent_from(
                    &model, tab_context.unwrap_or(model.active_tab), if command == 46 { -1 } else { 1 })
            };
            if let Some(next) = next {
                event(Event::SelectTab(next));
            }
        }
        31..=33 => {
            event(Event::ToggleFolderColumn((command - 30) as u8));
        }
        10 => {
            event(Event::ToggleLocked);
        }
        26 => {
            if !model.borrow().is_list() {
                event(Event::ToggleListView);
            }
        }
        19 => {
            event(Event::NewFolder);
        }
        20 => {
            event(Event::OpenFolder);
        }
        21 => {
            event(Event::ChangeFolder);
        }
        1 => {
            event(Event::New);
        }
        7 => {
            event(Event::ToggleAutoHide);
        }
        12 => {
            event(Event::ToggleTopmost);
        }
        9 => {
            event(Event::Refresh);
        }
        11 => {
            event(Event::ClosePane);
        }
        18 => {
            event(Event::Settings);
        }
        _ => {}
    }
}

fn header_menu_anchor(hwnd: HWND, viewport: input::Viewport) -> Anchor {
    let bounds = luciddesk_core::RectDip::from_bounds(
        layout::header_button_x(viewport.width, 1), layout::HEADER_INSET,
        layout::HEADER_BUTTON_SIZE, layout::HEADER_BUTTON_SIZE,
    );
    crate::pane::menu::screen_button(hwnd, bounds, viewport.scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{Item, create_view, events::handle, tests::test_state};
    use luciddesk_core::{PanelId, ShellIdentity};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;

    #[test]
    fn menu_commands_move_the_active_or_clicked_tab_and_toggle_folder_columns() {
        let active = PanelId::new(1);
        let clicked = PanelId::new(2);
        let mut data = crate::pane::tests::test_model("Menu commands");
        data.active_tab = active;
        let model = RefCell::new(data);
        for (command, context, expected, direction) in [
            (45, None, active, 1),
            (44, Some(clicked), clicked, -1),
        ] {
            let called = std::cell::Cell::new(false);
            dispatch_command(command, context, &model, |event| {
                assert!(matches!(event, Event::MoveTabId(id, step) if id == expected && step == direction));
                assert!(model.try_borrow_mut().is_ok());
                assert!(!called.replace(true));
                false
            });
            assert!(called.get());
        }
        for column in 1..=3 {
            let called = std::cell::Cell::new(false);
            dispatch_command(30 + i32::from(column), None, &model, |event| {
                assert!(matches!(event, Event::ToggleFolderColumn(id) if id == column));
                assert!(!called.replace(true));
                false
            });
            assert!(called.get());
        }
    }

    unsafe extern "system" fn close_owned_menu(popup: HWND, owner: isize) -> i32 {
        unsafe {
            if GetWindow(popup, GW_OWNER) == owner as HWND {
                PostMessageW(popup, WM_CLOSE, 0, 0);
            }
        }
        1
    }

    unsafe extern "system" fn dismiss_menu(owner: HWND, _: u32, _: usize, _: u32) {
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(close_owned_menu), owner as isize); }
    }

    #[test]
    #[ignore = "Opens a real popup; run alone in an interactive desktop session"]
    fn right_clicking_another_pane_clears_its_predecessors_selection() {
        let _apartment = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(test_state()));
        let first = PanelId::new(1);
        let second = PanelId::new(2);
        for id in [first, second] {
            create_view(&state, id).unwrap();
        }
        let (previous, current, hwnd) = {
            let app = state.borrow();
            let previous = &app.views[0];
            let current = &app.views[1];
            (previous.model.clone(), current.model.clone(), current.window.hwnd().cast())
        };
        for model in [&previous, &current] {
            let mut model = model.borrow_mut();
            model.items = ["A", "B"].map(|name| Item {
                identity: ShellIdentity::Namespace { parsing_name: format!("test:{name}") },
                label: name.into(),
                details: Default::default(),
                image: None,
            }).into();
            model.select_all();
        }
        let events = Rc::new(RefCell::new(|event| handle(&state, second, event).unwrap()));
        let mut anchor = POINT { x: 100, y: 12 };
        unsafe {
            ClientToScreen(hwnd, &raw mut anchor);
            assert_ne!(SetTimer(hwnd, 98, 50, Some(dismiss_menu)), 0);
        }
        let point = (usize::from(anchor.x as u16) | (usize::from(anchor.y as u16) << 16)).cast_signed();
        show(hwnd, point, hwnd as usize, &current, &events);
        unsafe { KillTimer(hwnd, 98); }
        assert!(previous.borrow().selection.is_empty());
        assert_eq!(previous.borrow().selected, None);
        assert_eq!(current.borrow().selection.len(), 2);
    }
}
