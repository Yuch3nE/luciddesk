use super::*;
use crate::pane::window::*;
use crate::pane::{Item, ViewMode, create_view, events::handle, tests::test_state};
use luciddesk_core::{PanelId, ShellIdentity};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

#[test]
fn topmost_menu_and_reveal_hotkey_preserve_independent_windows_and_shared_tabs() {
    use crate::pane::{menu, show_hotkey, tabs};
    use luciddesk_core::Panel;

    let _apartment = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(test_state()));
    let first = PanelId::new(1);
    let second = PanelId::new(2);
    create_view(&state, first).unwrap();
    create_view(&state, second).unwrap();
    tabs::add(&state, first).unwrap();
    let (active, hwnd, peer, model) = {
        let s = state.borrow();
        let view = &s.views[0];
        (
            view.id,
            view.window.hwnd().cast(),
            s.views[1].window.hwnd().cast(),
            view.model.clone(),
        )
    };
    let check = |expected| {
        let s = state.borrow();
        let stored = s.store.load_workspace().unwrap();
        for workspace in [&s.workspace, &stored] {
            assert_eq!(workspace.panel(first).unwrap().always_on_top(), expected);
            assert_eq!(workspace.panel(active).unwrap().always_on_top(), expected);
            assert!(!workspace.panel(second).unwrap().always_on_top());
        }
        assert_eq!(native_topmost(hwnd), expected);
        assert!(!native_topmost(peer) && !is_pinned(peer));
        let rows = menu::pane_entries(&model.borrow(), is_pinned(hwnd), None);
        let pin = rows.iter().find(|row| row.id == 12).unwrap();
        assert_eq!(!pin.icon.is_empty(), expected);
        assert!(pin.trailing.is_empty());
    };
    let checks = Checks::capture(&model.borrow(), false);
    dispatch_command(12, Some(first), checks, &model, |event| {
        handle(&state, active, event).unwrap()
    });
    check(true);
    tabs::select(&state, active, first).unwrap();
    check(true);
    state
        .borrow()
        .store
        .save_preference("show_panels_enabled", "1")
        .unwrap();
    for _ in 0..3 {
        show_hotkey::activate(&state);
        check(true);
    }
    // The first-created window was raised most recently. A reveal must
    // not swap overlapping panes back into creation order.
    handle(&state, second, Event::SetTopmost(true)).unwrap();
    raise_once(hwnd);
    let first_above = || {
        let order = window_order().unwrap();
        order.rank(hwnd).unwrap() < order.rank(peer).unwrap()
    };
    assert!(first_above());
    show_hotkey::activate(&state);
    assert!(first_above(), "reveal reordered the two pinned panes");
    // A native reorder may demote the other pane before its queued
    // WM_WINDOWPOSCHANGED repair gets a turn.
    unsafe {
        assert_ne!(
            SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION),
            0
        );
    }
    assert!(!native_topmost(hwnd) && is_pinned(hwnd));
    handle(&state, second, Event::SetTopmost(false)).unwrap();
    check(true);
    // A command from a checked menu must never invert an intervening unpin.
    handle(&state, first, Event::SetTopmost(false)).unwrap();
    check(false);
    // Even when the stored preference is already off, honor the menu
    // if its live window still has the pin.
    assert!(set_layer(hwnd, true));
    let checks = Checks::capture(&model.borrow(), true);
    dispatch_command(12, None, checks, &model, |event| {
        handle(&state, first, event).unwrap()
    });
    check(false);
    raise_once(hwnd);
    assert!(first_above());
    show_hotkey::activate(&state);
    assert!(first_above(), "reveal reordered the two ordinary panes");
    check(false);
    // Force a SQLite integer conversion error after synchronizing the tabs.
    state
        .borrow_mut()
        .workspace
        .add_panel(Panel::new(
            PanelId::new(u64::MAX),
            "Invalid",
            RectDip::default(),
        ))
        .unwrap();
    assert!(handle(&state, first, Event::SetTopmost(true)).is_err());
    check(false);
}

#[test]
fn enabled_menu_items_route_to_their_window_or_clicked_tab() {
    use crate::pane::menu;

    let active = PanelId::new(1);
    let other = PanelId::new(2);
    let model = RefCell::new(crate::pane::tests::test_model("Menu"));
    model.borrow_mut().active_tab = active;
    let check = |rows: Vec<menu::Entry>, tab: Option<PanelId>| {
        let target = tab.unwrap_or(active);
        let checks = Checks::capture(&model.borrow(), false);
        let mut pending = rows;
        while let Some(row) = pending.pop() {
            if row.id == 0 || !row.enabled {
                continue;
            }
            if !row.children.is_empty() {
                pending.extend(row.children);
                continue;
            }
            let events = RefCell::new(Vec::new());
            dispatch_command(row.id, tab, checks, &model, |event| {
                assert!(model.try_borrow_mut().is_ok());
                events.borrow_mut().push(event);
                false
            });
            let mut calls = events.into_inner();
            if !row.icon.is_empty() && matches!(row.id, 25 | 26 | 70..=73) {
                assert!(calls.is_empty());
                continue;
            }
            assert_eq!(calls.len(), 1, "command {}", row.id);
            let routed = match (row.id, calls.pop().unwrap()) {
                (1, Event::New)
                | (7, Event::SetAutoHide(_))
                | (9, Event::Refresh)
                | (10, Event::SetLocked(_))
                | (11, Event::ClosePane)
                | (12, Event::SetTopmost(true))
                | (18, Event::Settings)
                | (19, Event::NewFolder)
                | (20, Event::OpenFolder)
                | (21, Event::ChangeFolder)
                | (26, Event::SetViewMode(ViewMode::List))
                | (40, Event::NewTab)
                | (48, Event::SetCollapsed(_))
                | (54, Event::ToggleFixedGrid)
                | (55, Event::ToggleGridAlignment) => true,
                (25 | 70, Event::SetViewMode(ViewMode::Icons { icon_only })) => {
                    icon_only == (row.id == 70)
                }
                (25 | 70..=73, Event::SetPanelIconDisplay(id, _)) => id == active,
                (31..=33, Event::ToggleFolderColumn(c)) => i32::from(c) == row.id - 30,
                (17, Event::PanelSettings(id))
                | (42, Event::CloseTabId(id))
                | (49, Event::DetachTab(id)) => id == target,
                (43, Event::RenameTitle) => tab.is_none(),
                (43, Event::RenameTab(id)) => tab == Some(id),
                (44 | 45, Event::MoveTabId(id, _)) => id == target,
                (46 | 47, Event::SelectTab(id)) => id != target,
                (60..=63, Event::SortFolder(c)) => {
                    model.borrow().folder.is_some() && i32::from(c) == row.id - 60
                }
                (60..=63, Event::SortPaneColumn(id, c)) => {
                    id == target && i32::from(c) == row.id - 60
                }
                _ => false,
            };
            assert!(routed, "command {} for tab {tab:?}", row.id);
        }
    };
    let pane = |tab| {
        let rows = menu::pane_entries(&model.borrow(), false, tab);
        check(rows, tab);
    };
    pane(None);
    model.borrow_mut().tabs = vec![(active, "A".into()), (other, "B".into())];
    pane(None);
    pane(Some(active));
    pane(Some(other));
    model.borrow_mut().tabs.clear();
    model.borrow_mut().folder = Some("Folder".into());
    model.borrow_mut().icon_display.icon_only = true;
    pane(None);
    model.borrow_mut().list_view = true;
    pane(None);
    let rows = panel::monitor_entries(&model.borrow(), false);
    check(rows, None);
}

#[test]
fn menu_target_expires_when_the_window_changes_contents() {
    let mut m = crate::pane::tests::test_model("Menu");
    let other = PanelId::new(2);
    m.tabs = vec![(m.active_tab, "A".into()), (other, "B".into())];
    let target = Target::capture(&m);
    m.tabs[1].1 = "Renamed".into();
    assert!(target.matches(&m));
    m.active_tab = other;
    assert!(!target.matches(&m));
    m.active_tab = m.tabs[0].0;
    m.tabs.clear();
    assert!(!target.matches(&m));
    m.folder = Some("A".into());
    let target = Target::capture(&m);
    m.folder = Some("B".into());
    assert!(!target.matches(&m));
}

#[test]
fn menu_choices_do_not_reverse_an_intervening_change() {
    let model = RefCell::new(crate::pane::tests::test_model("Menu"));
    let fixed_grid = model.borrow().fixed_grid;
    let checks = Checks::capture(&model.borrow(), true);
    {
        let mut m = model.borrow_mut();
        m.locked = !m.locked;
        m.auto_hide = !m.auto_hide;
        m.collapsed = !m.collapsed;
        m.free_layout = !m.free_layout;
        m.fixed_grid = !m.fixed_grid;
        m.folder_visible_columns ^= 1 << 2;
    }
    for command in [54, 55, 32] {
        dispatch_command(command, None, checks, &model, |_| {
            panic!("repeated {command}")
        });
    }
    model.borrow_mut().fixed_grid = fixed_grid;
    dispatch_command(54, None, checks, &model, |_| {
        panic!("overwrote free layout")
    });
    for command in [7, 10, 12, 48] {
        let called = std::cell::Cell::new(false);
        dispatch_command(command, None, checks, &model, |event| {
            let m = model.borrow_mut();
            assert!(match (command, event) {
                (7, Event::SetAutoHide(value)) => value == m.auto_hide,
                (10, Event::SetLocked(value)) => value == m.locked,
                (12, Event::SetTopmost(false)) => true,
                (48, Event::SetCollapsed(value)) => value == m.collapsed,
                _ => false,
            });
            assert!(!called.replace(true));
            false
        });
        assert!(called.get());
    }
}

#[test]
fn list_to_icons_menu_commits_display_and_layout_together() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(test_state()));
    let id = PanelId::new(1);
    create_view(&state, id).unwrap();
    let model = state.borrow().views[0].model.clone();
    let choose = |command, fails| {
        let called = std::cell::Cell::new(false);
        let checks = Checks::capture(&model.borrow(), false);
        dispatch_command(command, None, checks, &model, |event| {
            assert!(!called.replace(true));
            assert_eq!(handle(&state, id, event).is_err(), fails);
            false
        });
        assert!(called.get());
    };
    let check = |list, icon_only| {
        let s = state.borrow();
        let saved = s.store.load_workspace().unwrap();
        for w in [&s.workspace, &saved] {
            let panel = w.panel(id).unwrap();
            assert_eq!(
                (panel.list_view(), panel.icon_display().icon_only),
                (list, icon_only)
            );
        }
        let m = model.borrow();
        assert_eq!((m.is_list(), m.icon_display.icon_only), (list, icon_only));
    };
    choose(26, false);
    choose(70, false);
    check(false, true);
    choose(26, false);
    check(true, true);
    state
        .borrow_mut()
        .workspace
        .add_panel(luciddesk_core::Panel::new(
            PanelId::new(u64::MAX),
            "Invalid",
            RectDip::default(),
        ))
        .unwrap();
    choose(25, true);
    check(true, true);
}

#[test]
fn menu_commands_move_the_active_or_clicked_tab_and_toggle_folder_columns() {
    let active = PanelId::new(1);
    let clicked = PanelId::new(2);
    let mut data = crate::pane::tests::test_model("Menu commands");
    data.active_tab = active;
    let model = RefCell::new(data);
    for (command, context, expected, direction) in
        [(45, None, active, 1), (44, Some(clicked), clicked, -1)]
    {
        let called = std::cell::Cell::new(false);
        let checks = Checks::capture(&model.borrow(), false);
        dispatch_command(command, context, checks, &model, |event| {
            assert!(
                matches!(event, Event::MoveTabId(id, step) if id == expected && step == direction)
            );
            assert!(model.try_borrow_mut().is_ok());
            assert!(!called.replace(true));
            false
        });
        assert!(called.get());
    }
    for column in 1..=3 {
        let called = std::cell::Cell::new(false);
        let checks = Checks::capture(&model.borrow(), false);
        dispatch_command(30 + i32::from(column), None, checks, &model, |event| {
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
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(close_owned_menu), owner as isize);
    }
}

#[test]
#[ignore = "Opens real pane menus; run alone in an interactive desktop session"]
fn unpinning_from_the_real_menu_only_changes_its_own_window() {
    use crate::pane::menu;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

    unsafe extern "system" fn click(popup: HWND, data: isize) -> i32 {
        unsafe {
            let (owner, y) = *(data as *const (HWND, usize));
            if GetWindow(popup, GW_OWNER) != owner
                || IsWindowVisible(popup) == 0
                || IsWindowEnabled(popup) == 0
            {
                return 1;
            }
            let mut title = [0u16; 64];
            let len = GetWindowTextW(popup, title.as_mut_ptr(), 64);
            if String::from_utf16_lossy(&title[..len as usize])
                != crate::i18n::text("ui-group-menu")
            {
                return 1;
            }
            KillTimer(owner, y);
            let point = ((y << 16) | 30) as isize;
            PostMessageW(popup, WM_LBUTTONDOWN, 1, point);
            PostMessageW(popup, WM_LBUTTONUP, 0, point);
            0
        }
    }
    unsafe extern "system" fn choose(owner: HWND, _: u32, y: usize, _: u32) {
        let data = (owner, y);
        unsafe {
            EnumThreadWindows(
                GetCurrentThreadId(),
                Some(click),
                (&raw const data) as isize,
            );
        }
    }
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(test_state()));
    for i in 0..2 {
        let id = PanelId::new(i + 1);
        state
            .borrow_mut()
            .workspace
            .panel_mut(id)
            .unwrap()
            .set_rect(RectDip::new(40.0 + 350.0 * i as f32, 50.0, 300.0, 200.0));
        create_view(&state, id).unwrap();
    }
    let folder = tempfile::tempdir().unwrap();
    handle(
        &state,
        PanelId::new(1),
        Event::MapFolder(folder.path().to_owned()),
    )
    .unwrap();
    assert!(state.borrow().views[2].model.borrow().folder.is_some());
    let mut pinned = [false; 3];
    let mut locked = [false; 3];
    let mut auto_hide = [false; 3];
    for (index, command) in [
        (0, 12),
        (1, 12),
        (0, 12),
        (0, 12),
        (1, 12),
        (1, 12),
        (1, 12),
        (0, 12),
        (2, 12),
        (0, 12),
        (2, 10),
        (1, 10),
        (2, 12),
        (1, 10),
        (2, 10),
        (0, 7),
        (2, 7),
        (0, 7),
        (2, 7),
        (0, 12),
    ] {
        let (hwnd, y) = {
            let s = state.borrow();
            let view = &s.views[index];
            let hwnd = view.window.hwnd().cast();
            let rows = menu::pane_entries(&view.model.borrow(), is_pinned(hwnd), None);
            let row = rows.iter().position(|r| r.id == command).unwrap();
            let y = (menu::row_top(&rows, row) + menu::ROW_HEIGHT / 2.0) * scale(hwnd);
            (hwnd, y.round() as usize)
        };
        unsafe {
            SetForegroundWindow(hwnd);
            SendMessageW(hwnd, WM_CONTEXTMENU, 0, -1);
            assert_ne!(SetTimer(hwnd, y, 90, Some(choose)), 0);
            assert_ne!(SetTimer(hwnd, 0xACE, 2000, Some(dismiss_menu)), 0);
            let deadline = Instant::now() + Duration::from_millis(350);
            while Instant::now() < deadline {
                let mut message = MSG::default();
                while PeekMessageW(&raw mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            KillTimer(hwnd, y);
            KillTimer(hwnd, 0xACE);
        }
        let setting = match command {
            12 => &mut pinned,
            10 => &mut locked,
            7 => &mut auto_hide,
            _ => unreachable!(),
        };
        setting[index] = !setting[index];
        let s = state.borrow();
        let stored = s.store.load_workspace().unwrap();
        for (i, view) in s.views.iter().enumerate() {
            let h = view.window.hwnd().cast();
            let rows = menu::pane_entries(&view.model.borrow(), is_pinned(h), None);
            let checked = |id| !rows.iter().find(|r| r.id == id).unwrap().icon.is_empty();
            let expected = [pinned[i], locked[i], auto_hide[i]];
            assert_eq!(
                [checked(12), checked(10), checked(7)],
                expected,
                "clicked {command} on pane {index}, checking menu {i}"
            );
            assert_eq!(native_topmost(h), pinned[i], "native layer of pane {i}");
            for workspace in [&s.workspace, &stored] {
                let panel = workspace.panel(view.id).unwrap();
                assert_eq!(
                    [panel.always_on_top(), panel.locked(), panel.auto_hide()],
                    expected
                );
            }
        }
    }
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
        (
            previous.model.clone(),
            current.model.clone(),
            current.window.hwnd().cast(),
        )
    };
    for model in [&previous, &current] {
        let mut model = model.borrow_mut();
        model.items = ["A", "B"]
            .map(|name| Item {
                identity: ShellIdentity::Namespace {
                    parsing_name: format!("test:{name}"),
                },
                label: name.into(),
                details: Default::default(),
                image: None,
            })
            .into();
        model.select_all();
    }
    let events = Rc::new(RefCell::new(|event| handle(&state, second, event).unwrap()));
    let mut anchor = POINT { x: 100, y: 12 };
    unsafe {
        ClientToScreen(hwnd, &raw mut anchor);
        assert_ne!(SetTimer(hwnd, 98, 50, Some(dismiss_menu)), 0);
    }
    let point = (usize::from(anchor.x as u16) | (usize::from(anchor.y as u16) << 16)).cast_signed();
    let renderer = crate::pane::render::Renderer::new().unwrap();
    let request = Request::capture(hwnd, hwnd as usize, point, &current.borrow(), &renderer);
    request.show(&current, &events);
    unsafe {
        KillTimer(hwnd, 98);
    }
    assert!(previous.borrow().selection.is_empty());
    assert_eq!(previous.borrow().selected, None);
    assert_eq!(current.borrow().selection.len(), 2);
}

#[test]
fn right_click_routes_title_columns_and_empty_content_separately() {
    let state = test_state();
    let mut model = crate::pane::create_model(&state, PanelId::new(1)).unwrap();
    model.items.clear();
    model.clear_selection();
    let viewport = Viewport {
        scale: 1.0,
        width: 480.0,
        height: 320.0,
    };
    let hit = |model: &GroupModel, y| Destination::pointer(model, viewport, POINT { x: 12, y });
    assert!(matches!(hit(&model, 200), Destination::Pane(_)));
    model.folder = Some(PathBuf::from(r"C:\Data"));
    model.list_view = true;
    let top = model.content_header() as i32;
    assert!(matches!(hit(&model, top - 1), Destination::Pane(_)));
    assert!(matches!(hit(&model, top + 1), Destination::Columns));
    assert!(matches!(
        hit(&model, top + layout::LIST_HEADER as i32 + 1),
        Destination::Folder
    ));
    assert!(matches!(
        Destination::keyboard(&model, false),
        Destination::Folder
    ));
    assert!(matches!(
        Destination::keyboard(&model, true),
        Destination::Pane(None)
    ));
    model.collapsed = true;
    assert!(matches!(
        Destination::keyboard(&model, false),
        Destination::Pane(None)
    ));
}
