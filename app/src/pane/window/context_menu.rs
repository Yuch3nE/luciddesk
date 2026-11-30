//! Deferred panel, tab and Shell context menus. Never retain a model borrow across dispatch.
use super::*;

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
    let mut anchor = point(lparam);
    let viewport = input::Viewport::read(hwnd);
    if model.borrow().monitor.is_some() {
        if lparam == -1 {
            anchor = POINT { x: client(hwnd).right - (10.0 * viewport.scale) as i32, y: ((HEADER + 4.0) * viewport.scale) as i32 };
            unsafe { ClientToScreen(hwnd, &raw mut anchor); }
        }
        crate::pane::monitor::show_menu(hwnd, anchor, lparam == -1, model, |value| { event(value); });
        return;
    }
    let mut tab_context = None;
    if lparam != -1 {
        let mut p = anchor;
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut p);
        }
        let tab = crate::pane::tabs::hit(
            &model.borrow(),
            viewport.width,
            p.x as f32 / viewport.scale,
            p.y as f32 / viewport.scale,
        );
        if let Some(tab) = tab {
            tab_context = Some(tab);
        }
        let column_menu = {
            let m = model.borrow();
            (m.folder.is_some()
                && m.is_list()
                && !m.collapsed
                && (m.content_header()..m.content_header() + crate::pane::layout::LIST_HEADER)
                    .contains(&(p.y as f32 / viewport.scale)))
            .then_some((m.theme, m.backdrop, m.folder_visible_columns))
        };
        if let Some((theme, backdrop, visible)) = column_menu {
            let command = crate::pane::menu::show_entries(
                hwnd,
                anchor,
                false,
                theme,
                backdrop,
                crate::pane::menu::column_entries(visible),
            );
            if (31..=33).contains(&command) {
                event(Event::ToggleFolderColumn((command - 30) as u8));
            }
            return;
        }
    }
    let index = if lparam == -1 {
        if wparam != 0 {
            let m = model.borrow();
            m.selected
                .filter(|i| m.selection.contains(i))
                .or_else(|| m.selection.first().copied())
        } else {
            None
        }
    } else {
        let mut p = anchor;
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut p);
        }
        let m = model.borrow();
        m.hit(
            viewport.grid(&m),
            p.x as f32 / viewport.scale,
            p.y as f32 / viewport.scale,
            viewport.scale,
        )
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
        if lparam == -1 {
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
            crate::pane::shell_menu::show_many(hwnd, &hook, &identities, anchor, lparam == -1);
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
    let background = {
        let m = model.borrow();
        let y = if lparam == -1 {
            None
        } else {
            let mut p = anchor;
            unsafe {
                windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut p);
            }
            Some(p.y as f32 / viewport.scale)
        };
        crate::pane::folder_context::is_content_background(&m, y, wparam != 0)
    };
    if background && tab_context.is_none() {
        model.borrow_mut().clear_selection();
        update_pointer(hwnd, &model, None);
        invalidate(hwnd);
        if lparam == -1 {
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
    let (auto_hide, locked, theme, backdrop, collapsed) = {
        let m = model.borrow();
        (m.auto_hide, m.locked, m.theme, m.backdrop, m.collapsed)
    };
    update_pointer(hwnd, &model, None);
    invalidate(hwnd);
    let is_folder = {
        let model = model.borrow();
        (model.folder.is_some(), model.is_list())
    };
    let visible_columns = model.borrow().folder_visible_columns;
    let display = model.borrow().icon_display;
    let fixed_grid = model.borrow().fixed_grid;
    let free_layout = model.borrow().free_layout;
    let tab_position = {
        let model = model.borrow();
        crate::pane::menu::tab_position(&model, model.active_tab)
    };
    let command = if tab_context.is_some() {
        let entries = crate::pane::menu::tab_context_entries(
            &model.borrow(),
            crate::pane::quick_reveal::permanent_topmost(hwnd),
            tab_context.unwrap(),
        );
        crate::pane::menu::show_entries(hwnd, anchor, false, theme, backdrop, entries)
    } else {
        menu(
            hwnd,
            lparam,
            auto_hide,
            locked,
            theme,
            backdrop,
            is_folder,
            visible_columns,
            collapsed,
            fixed_grid,
            free_layout,
            { let m = model.borrow(); if m.folder.is_some() { Some(m.folder_sort) } else { m.sort_orders.borrow().get(&m.active_tab).copied() } },
            display,
            tab_position,
        )
    };
    update_pointer(hwnd, &model, None);
    invalidate(hwnd);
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
            super::dispatch_sort_menu(&model, tab_context, (command - 60) as u8, |action| { event(action); });
        },
        49 => {
            let id = tab_context.unwrap_or(model.borrow().active_tab);
            event(Event::DetachTab(id));
        }
        48 => {
            event(Event::Collapse);
        }
        40 => {
            event(Event::NewTab(false));
        }
        41 => {
            event(Event::NewTab(true));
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
            if let Some(id) = tab_context {
                event(Event::MoveTabId(id, step));
            } else {
                event(Event::MoveTab(step));
            }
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
            if model.borrow().is_list() != (command == 26) {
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
        4 => {
            event(Event::Exit);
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

fn menu(
    hwnd: HWND,
    lparam: isize,
    auto_hide: bool,
    locked: bool,
    theme: luciddesk_core::PanelTheme,
    backdrop: luciddesk_core::Backdrop,
    folder: (bool, bool),
    visible_columns: u8,
    collapsed: bool,
    fixed_grid: bool,
    free_layout: bool,
    sort_order: Option<(u8, bool)>,
    display: luciddesk_core::IconDisplay,
    tab_position: Option<(usize, usize)>,
) -> i32 {
    let anchored = lparam == -1;
    let mut anchor = point(lparam);
    if anchored {
        let dpi = scale(hwnd);
        anchor = POINT {
            x: client(hwnd).right - (10.0 * dpi) as i32,
            y: ((HEADER + 4.0) * dpi) as i32,
        };
        unsafe {
            ClientToScreen(hwnd, &raw mut anchor);
        }
    }
    crate::pane::menu::show(
        hwnd,
        anchor,
        anchored,
        auto_hide,
        locked,
        theme,
        backdrop,
        folder,
        visible_columns,
        collapsed,
        fixed_grid,
        free_layout,
        sort_order,
        display,
        tab_position,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{Item, create_view, events::handle, tests::test_state};
    use luciddesk_core::{PanelId, ShellIdentity};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;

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
