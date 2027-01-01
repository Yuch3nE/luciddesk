use super::*;
use crate::pane::native_graphics::GpuDevice;

pub(super) fn test_state() -> (tempfile::TempDir, Rc<RefCell<PaneApp>>) {
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let directory = tempfile::tempdir().unwrap();
    state.borrow_mut().store =
        WorkspaceStore::open(&directory.path().join("workspace.db")).unwrap();
    let config = Classification {
        enabled: false,
        rules: ["pdf", "png"]
            .into_iter()
            .map(|ext| ClassificationRule {
                target_panel: 1,
                enabled: true,
                item_type: None,
                extensions: vec![ext.into()],
                name_contains: None,
                name_regex: None,
            })
            .collect(),
    };
    save(&state.borrow(), &config).unwrap();
    (directory, state)
}

#[test]
fn trial_rejects_invalid_or_stale_edits_and_never_writes_settings() {
    let (_directory, state) = test_state();
    let initial = load(&state.borrow()).unwrap();
    let before = state.borrow().workspace.desktop_items().to_vec();
    let window = windows_window::Window::new("Classification trial").create().unwrap();
    let hwnd = window.hwnd().cast();
    let mut editor = Editor::default();
    editor.execute(&state, hwnd, Command::Edit(0));
    let extensions = unsafe { GetDlgItem(hwnd, Field::Extensions.id()) };
    assert_ne!(unsafe { SetWindowTextW(extensions, windows_sys::w!("*.pdf")) }, 0);
    editor.execute(&state, hwnd, Command::TestRule);
    assert_eq!(editor.error.as_deref(), Some(t("classification-extension-invalid")));
    assert_ne!(unsafe { SetWindowTextW(extensions, windows_sys::w!("pdf")) }, 0);
    let keyword = unsafe { GetDlgItem(hwnd, Field::Keyword.id()) };
    editor.execute(&state, hwnd, Command::DraftRegex);
    assert_ne!(unsafe { SetWindowTextW(keyword, windows_sys::w!("[")) }, 0);
    for command in [Command::TestRule, Command::Save] {
        editor.execute(&state, hwnd, command);
        assert_eq!(editor.error.as_deref(), Some(t("classification-regex-invalid")));
        assert!(matches!(editor.take_reveal(Tab::Rules), Some(Command::Input(Field::Keyword))));
    }
    assert_ne!(unsafe { SetWindowTextW(keyword, windows_sys::w!("")) }, 0);
    editor.draft.as_mut().unwrap().trial = Some(trial_label(hybrid::RuleTrial::default()));
    editor.execute(&state, hwnd, Command::DraftEnabled);
    assert!(editor.draft.as_ref().unwrap().trial.is_none());
    editor.execute(&state, hwnd, Command::TestRule);
    assert_eq!(editor.error.as_deref(), Some(t("classification-desktop-unavailable")));
    assert!(!editor.draft.as_ref().unwrap().rule.enabled);
    assert_eq!(state.borrow().store.classification_text().unwrap(), encode(&initial).unwrap());
    let mut changed = initial;
    changed.rules.swap(0, 1);
    save(&state.borrow(), &changed).unwrap();
    editor.execute(&state, hwnd, Command::TestRule);
    assert_eq!(editor.error.as_deref(), Some(t("classification-conflict")));
    assert!(editor.editing());
    assert_eq!(state.borrow().store.classification_text().unwrap(), encode(&changed).unwrap());
    assert_eq!(state.borrow().workspace.desktop_items(), before);
    assert!(state.borrow().last_organize.is_none());
}

#[test]
fn legacy_extensions_can_be_reopened_and_repaired_one_rule_at_a_time() {
    let (directory, state) = test_state();
    let legacy = r#"{"enabled":false,"rules":[{"target_panel":1,"extensions":["pdf\tdocx"]},{"target_panel":1,"extensions":["bad:name"]}]}"#;
    state.borrow().store.save_settings(&[(KEY.into(), SettingValue::Text(legacy.into()))].into_iter().collect()).unwrap();
    let database = directory.path().join("workspace.db");
    state.borrow_mut().store = WorkspaceStore::open(&database).unwrap();
    let initial = load(&state.borrow()).unwrap();
    assert_eq!(initial.rules[0].extensions, ["pdf\tdocx"]);
    assert_eq!(initial.rules[1].extensions, ["bad:name"]);

    let window = windows_window::Window::new("Legacy classification extensions").create().unwrap();
    let hwnd = window.hwnd().cast();
    let mut editor = Editor::default();
    editor.execute(&state, hwnd, Command::Edit(0));
    let extensions = unsafe { GetDlgItem(hwnd, Field::Extensions.id()) };
    assert!(!extensions.is_null());
    for (input, key) in [(windows_sys::w!("*.pdf"), "classification-extension-invalid"),
        (windows_sys::w!(""), "classification-condition-required")] {
        assert_ne!(unsafe { SetWindowTextW(extensions, input) }, 0);
        editor.execute(&state, hwnd, Command::Save);
        assert_eq!(editor.error.as_deref(), Some(t(key)));
        assert!(matches!(editor.reveal[Tab::Rules as usize], Some(Command::Input(Field::Extensions))));
        assert_eq!(load(&state.borrow()).unwrap().rules, initial.rules);
    }
    assert_ne!(unsafe { SetWindowTextW(extensions, windows_sys::w!(".PDF、docx\ttxt\u{3000}zip，png；log, pdf; .DoCx")) }, 0);
    editor.execute(&state, hwnd, Command::Save);
    assert!(editor.error.is_none(), "{:?}", editor.error);
    state.borrow_mut().store = WorkspaceStore::open(&database).unwrap();
    let partially_repaired = load(&state.borrow()).unwrap();
    assert_eq!(partially_repaired.rules[0].extensions, [".PDF", "docx", "txt", "zip", "png", "log"]);
    assert_eq!(partially_repaired.rules[1].extensions, ["bad:name"]);

    editor.execute(&state, hwnd, Command::Edit(1));
    let extensions = unsafe { GetDlgItem(hwnd, Field::Extensions.id()) };
    assert_ne!(unsafe { SetWindowTextW(extensions, windows_sys::w!("pdf")) }, 0);
    editor.execute(&state, hwnd, Command::Save);
    assert!(editor.error.is_none(), "{:?}", editor.error);
    state.borrow_mut().store = WorkspaceStore::open(&database).unwrap();
    assert_eq!(load(&state.borrow()).unwrap().rules[1].extensions, ["pdf"]);
}

#[test]
fn settings_and_tray_share_one_preview_and_manage_rules_returns_to_settings() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    super::super::host::show_at(&state, PanelId::new(1), 16).unwrap();
    let settings: HWND = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    crate::pane::test_support::wait_until_revealed(settings);
    assert!(state.borrow().organizer.is_none());
    unsafe {
        let scale = GetDpiForWindow(settings).max(96) as f32 / 96.0;
        let mut bounds = RECT::default();
        GetClientRect(settings, &raw mut bounds);
        let width = bounds.right as f32 / scale;
        let mut body = scene(width, bounds.bottom as f32 / scale - TITLE_HEIGHT, 16, false,
            (PanelTheme::System, Backdrop::Mica), Default::default());
        let config = state.borrow().store.classification_rules();
        settings_entry(
            &mut body,
            width,
            state.borrow().workspace.panels(),
            state.borrow().store.classification_text().ok().map(SettingValue::Text).as_ref(),
            config.as_deref().map_err(ToString::to_string),
            &Editor::default(),
        );
        let scene = with_titlebar(body, width, false);
        assert!(scene.controls.iter().any(|control| matches!(control.action, Action::ClassificationAuto(true))));
        let action = scene.controls.iter().find(|control| matches!(control.action, Action::OpenOrganizer)).unwrap();
        let x = ((action.bounds.left + action.bounds.right) * 0.5 * scale) as u16;
        let y = ((action.bounds.top + action.bounds.bottom) * 0.5 * scale) as u16;
        let point = (u32::from(x) | (u32::from(y) << 16)) as isize;
        SendMessageW(settings, WM_PAINT, 0, 0);
        SendMessageW(settings, WM_LBUTTONDOWN, 1, point);
        SendMessageW(settings, WM_LBUTTONUP, 0, point);
        let organizer: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
        crate::pane::test_support::wait_until_revealed(organizer);
        assert_ne!(organizer, settings);
        let screen = luciddesk_window::PlacementScreen::for_window(settings as isize).unwrap();
        let expected = centered_bounds(screen, (DEFAULT_WINDOW_WIDTH as i32, DEFAULT_WINDOW_HEIGHT as i32));
        assert_ne!(GetWindowRect(organizer, &raw mut bounds), 0);
        assert_eq!((bounds.left, bounds.top, bounds.right, bounds.bottom),
            (expected.left, expected.top, expected.right, expected.bottom));
        assert_ne!(IsWindowEnabled(settings), 0);
        assert!(GetWindow(organizer, GW_OWNER).is_null());
        if !windows_before_11() {
            use windows::Win32::Graphics::Dwm::{
                DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmGetWindowAttribute,
            };
            let mut preference = 0i32;
            DwmGetWindowAttribute(
                windows::Win32::Foundation::HWND(organizer),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw mut preference).cast(),
                size_of::<i32>() as u32,
            ).unwrap();
            assert_eq!(preference, DWMWCP_DONOTROUND.0);
        }
        SendMessageW(organizer, WM_SYSCOMMAND, SC_MAXIMIZE as usize, 0);
        assert_ne!(IsZoomed(organizer), 0);
        SendMessageW(organizer, WM_PAINT, 0, 0);
        SendMessageW(organizer, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
        assert_eq!(IsZoomed(organizer), 0);
        SendMessageW(organizer, WM_PAINT, 0, 0);
        assert_eq!(SendMessageW(organizer, host::INSPECT_TAB, 0, 0), Tab::Organize as isize + 1);
        assert_eq!(SendMessageW(organizer, host::INSPECT_TAB, 1, 0), 1);

        ShowWindow(organizer, SW_MINIMIZE);
        assert_ne!(IsIconic(organizer), 0);
        InvalidateRect(organizer, std::ptr::null(), 0);
        SendMessageW(organizer, WM_PAINT, 0, 0);
        assert_eq!(GetUpdateRect(organizer, std::ptr::null_mut(), 0), 0);
        show_organize_preview(&state, settings).unwrap();
        assert_eq!(IsIconic(organizer), 0);
        assert_eq!(state.borrow().organizer.as_ref().unwrap().hwnd().cast::<std::ffi::c_void>(), organizer);
        assert_eq!(SendMessageW(organizer, host::INSPECT_TAB, 0, 0), Tab::Organize as isize + 1);
        assert_eq!(SendMessageW(organizer, host::INSPECT_TAB, 1, 0), 1);

        let scale = GetDpiForWindow(organizer).max(96) as f32 / 96.0;
        GetClientRect(organizer, &raw mut bounds);
        let width = bounds.right as f32 / scale;
        let mut preview = Editor::default();
        preview.execute(&state, organizer, Command::Run);
        let body = window_scene((width, bounds.bottom as f32 / scale), Backdrop::Mica, Tab::Organize, &[], None, &preview, false);
        let body = organizer_titlebar(body, width, false);
        // Standalone organize window no longer duplicates the Rules tab; it offers a quiet link back to Settings.
        assert!(!body.controls.iter().any(|control| matches!(control.action, Action::OrganizeTab(_))));
        let manage = body.controls.iter().find(|control| {
            matches!(control.action, Action::Classification(Command::OpenRulesSettings))
        }).unwrap();
        let x = ((manage.bounds.left + manage.bounds.right) * 0.5 * scale) as u16;
        let y = ((manage.bounds.top + manage.bounds.bottom) * 0.5 * scale) as u16;
        let point = (u32::from(x) | (u32::from(y) << 16)) as isize;
        SendMessageW(settings, super::super::SELECT_TEST_PAGE, 0, 0);
        assert_eq!(SendMessageW(settings, super::super::INSPECT_PAGE, 0, 0), 0);
        SendMessageW(organizer, WM_LBUTTONDOWN, 1, point);
        SendMessageW(organizer, WM_LBUTTONUP, 0, point);
        assert_eq!(SendMessageW(settings, super::super::INSPECT_PAGE, 0, 0), 16);
        ValidateRect(settings, std::ptr::null());
        ValidateRect(organizer, std::ptr::null());
        events::preview_material(&mut state.borrow_mut(), Backdrop::Solid { color: 0x364050, opacity: 1.0 });
        assert_ne!(GetUpdateRect(settings, std::ptr::null_mut(), 0), 0);
        assert_ne!(GetUpdateRect(organizer, std::ptr::null_mut(), 0), 0);
        SendMessageW(settings, WM_CLOSE, 0, 0);
        assert!(state.borrow().settings.is_none());
        assert_ne!(IsWindow(organizer), 0);
        SendMessageW(organizer, WM_CLOSE, 0, 0);
        assert!(state.borrow().organizer.is_none());
    }
}

fn assert_rule_input_drag(owner: HWND, input: HWND) {
    use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_SETSEL};
    unsafe {
        let mut bounds = RECT::default();
        GetClientRect(input, &raw mut bounds);
        let mut end = POINT { x: bounds.right - 2, y: bounds.bottom / 2 };
        let pos = |p: POINT| ((p.x & 0xffff) | (p.y << 16)) as isize;
        MapWindowPoints(input, owner, &raw mut end, 1);
        SendMessageW(input, EM_SETSEL, 0, 0);
        // Only the parent sees presses in the blank area after the text.
        SendMessageW(owner, WM_LBUTTONDOWN, 1, pos(end));
        assert_eq!(GetCapture(), input);
        let start = pos(POINT { x: 0, y: bounds.bottom / 2 });
        SendMessageW(input, WM_MOUSEMOVE, 1, start);
        SendMessageW(input, WM_LBUTTONUP, 0, start);
        assert_eq!(SendMessageW(input, EM_GETSEL, 0, 0), (GetWindowTextLengthW(input) as isize) << 16);
    }
}

#[test]
fn settings_rule_inputs_forward_tab_escape_and_enter() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    super::super::host::show_at(&state, PanelId::new(1), 16).unwrap();
    let hwnd: HWND = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    crate::pane::test_support::wait_until_revealed(hwnd);
    unsafe {
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let mut rect = RECT::default();
        GetClientRect(hwnd, &raw mut rect);
        let width = rect.right as f32 / scale;
        let mut body = scene(width, rect.bottom as f32 / scale - TITLE_HEIGHT, 16, false,
            (PanelTheme::System, Backdrop::Mica), Default::default());
        let config = load(&state.borrow()).unwrap();
        settings_entry(&mut body, width, state.borrow().workspace.panels(), None, Ok(&config), &Editor::default());
        let scene = with_titlebar(body, width, false);
        let edit = scene.controls.iter().find(|c| Command::Edit(0).is_control(&c.action)).unwrap().bounds;
        let open = || {
            let x = ((edit.left + edit.right) * 0.5 * scale) as u16;
            let y = ((edit.top + edit.bottom) * 0.5 * scale) as u16;
            let point = (u32::from(x) | (u32::from(y) << 16)) as isize;
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            let extensions = GetDlgItem(hwnd, Field::Extensions.id());
            assert!(!extensions.is_null());
            extensions
        };
        let press = |input, key: u16| {
            SendMessageW(input, WM_KEYDOWN, usize::from(key), 0);
            let mut message = MSG::default();
            assert_ne!(PeekMessageW(&raw mut message, hwnd, CLASSIFICATION_KEY, CLASSIFICATION_KEY, PM_REMOVE), 0);
            DispatchMessageW(&raw const message);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        };
        let extensions = open();
        assert_rule_input_drag(hwnd, extensions);
        SetWindowTextW(extensions, windows_sys::w!("txt"));
        press(extensions, VK_TAB);
        let keyword = GetDlgItem(hwnd, Field::Keyword.id());
        assert_eq!(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus(), keyword);
        press(keyword, VK_ESCAPE);
        assert!(GetDlgItem(hwnd, Field::Extensions.id()).is_null());
        assert_eq!(load(&state.borrow()).unwrap().rules[0].extensions, ["pdf"]);
        let extensions = open();
        SetWindowTextW(extensions, windows_sys::w!("txt"));
        press(extensions, VK_RETURN);
        assert!(GetDlgItem(hwnd, Field::Extensions.id()).is_null());
        assert_eq!(load(&state.borrow()).unwrap().rules[0].extensions, ["txt"]);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn settings_undo_remains_available_after_deleting_the_last_rule() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let mut editor = Editor::default();
    let hwnd = std::ptr::null_mut();
    let original = load(&state.borrow()).unwrap();
    for _ in &original.rules {
        editor.execute(&state, hwnd, Command::Delete(0));
    }
    let (raw, config) = state.borrow().store.classification().unwrap();
    assert!(config.rules.is_empty());
    let mut body = scene(800.0, 620.0, 16, false, (PanelTheme::System, Backdrop::Mica), Default::default());
    settings_entry(&mut body, 800.0, state.borrow().workspace.panels(), Some(&SettingValue::Text(raw)), Ok(&config), &editor);
    let undo = body.controls.iter().find(|c| Command::UndoDelete.is_control(&c.action)).unwrap();
    assert!(undo.enabled && !body.fixed_control(undo));
    editor.execute(&state, hwnd, Command::UndoDelete);
    assert_eq!(state.borrow().store.classification_text().unwrap(), encode(&original).unwrap());
}

#[test]
fn classification_controls_persist_toggle_delete_and_enable() {
    let (_directory, state) = test_state();
    let mut editor = Editor::default();
    let hwnd = std::ptr::null_mut();
    for command in [
        Command::Toggle(0),
        Command::Enable(true),
    ] {
        editor.execute(&state, hwnd, command);
        assert!(editor.error.is_none());
    }
    let saved = load(&state.borrow()).unwrap();
    assert!(saved.enabled);
    assert_eq!(saved.rules[0].extensions, ["pdf"]);
    assert!(!saved.rules[0].enabled);
    editor.execute(&state, hwnd, Command::Delete(0));
    assert!(editor.error.is_none());
    assert_eq!(load(&state.borrow()).unwrap().rules[0].extensions, ["png"]);
    let before = state.borrow().workspace.clone();
    assert!(hybrid::preview_organize(&state.borrow()).is_err());
    assert_eq!(state.borrow().workspace, before);
}

#[test]
fn both_rule_hosts_preserve_keyboard_focus_and_reject_stale_moves_and_deletes() {
    let _sta = crate::pane::test_support::apartment();
    for host in [RuleHost::Organizer, RuleHost::Settings] {
        let (_directory, state) = test_state();
        let expected = SettingValue::Text(state.borrow().store.classification_text().unwrap());
        let delete = RuleDeleteRequest { index: 0, expected: expected.clone() };
        assert!(delete.still_current(&state));
        let mut editor = Editor::default();
        let scene = {
            let app = state.borrow();
            match host {
                RuleHost::Organizer => window_scene(
                    (900.0, 700.0), Backdrop::Mica, Tab::Rules, app.workspace.panels(),
                    Some(&expected), &editor, false,
                ),
                RuleHost::Settings => {
                    let mut scene = layout::scene(
                        900.0, 700.0, CLASSIFICATION_PAGE, false,
                        app.visible_appearance(), app.visible_options(),
                    );
                    let rules = load(&app).unwrap();
                    page::draw_settings_page(&mut scene, 900.0, app.workspace.panels(), Some(&expected), Ok(&rules), &editor);
                    scene
                }
            }
        };
        let focus = scene.controls.iter().position(|control| {
            matches!(control.action, Action::Classification(Command::Delete(0)))
        }).unwrap();
        let mut motion = RuleReorderMotion::default();
        let rows = RuleScene { scene: &scene, expected: &expected };
        let revision = state.borrow().store.change_count();
        assert!(matches!(
            motion.keyboard(&state, &mut editor, host, rows, focus, true),
            KeyMove::Boundary
        ));
        assert_eq!(state.borrow().store.change_count(), revision);
        assert!(matches!(
            motion.keyboard(&state, &mut editor, host, rows, focus, false),
            KeyMove::Moved
        ));
        assert!(matches!(editor.take_reveal(Tab::Rules), Some(Command::Delete(1))));
        assert_eq!(load(&state.borrow()).unwrap().rules[0].extensions[0], "png");
        assert!(!delete.still_current(&state));
        let revision = state.borrow().store.change_count();
        assert!(matches!(
            motion.keyboard(&state, &mut editor, host, rows, focus, false),
            KeyMove::Failed
        ));
        assert_eq!(state.borrow().store.change_count(), revision);
        assert_eq!(editor.error.as_deref(), Some(t("classification-conflict")));
    }
}

#[test]
fn a_removed_drag_source_cannot_float_or_reorder_another_row() {
    let mut scene = Scene::empty(Backdrop::Mica, Tokens::MARGIN, 96.0);
    scene.viewport = Some(Rect::from_xywh(0.0, 96.0, 480.0, 320.0));
    scene.rule_rows.push(RuleRow {
        bounds: Rect::from_xywh(40.0, 100.0, 400.0, 70.0),
        ..RuleRow::default()
    });
    let drag = RuleDrag { from: 1, start_y: 180.0, grab_offset: 10.0, pointer: (52.0, 112.0), active: true };
    assert_eq!(drag.drop_target(&scene), None);
    for animate in [true, false] {
        let mut motion = RuleReorderMotion::default();
        motion.place(&mut scene, Some(&drag), Instant::now(), animate);
        assert_eq!(scene.floating_rule, None);
        assert!(motion.offsets.is_empty());
    }
}

#[test]
fn rule_drag_saves_insertion_on_release_and_cancels_other_drops() {
    let _sta = crate::pane::test_support::apartment();
    let (directory, state) = test_state();
    let mut config = load(&state.borrow()).unwrap();
    for extension in ["zip", "lnk"] {
        let mut rule = config.rules[0].clone();
        rule.extensions = vec![extension.into()];
        config.rules.push(rule);
    }
    save(&state.borrow(), &config).unwrap();
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    let mut bounds = RECT::default();
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    assert_ne!(unsafe { GetClientRect(hwnd, &raw mut bounds) }, 0);
    let render = || {
        let (width, height) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
        let owner = state.borrow();
        let scene = window_scene((width, height), Backdrop::Mica, Tab::Rules, owner.workspace.panels(),
            owner.store.settings().unwrap().get(KEY), &Editor::default(), false);
        let mut scene = organizer_titlebar(scene, width, false);
        scene.scroll_to(width, height, &mut 0.0);
        scene
    };
    let order = || load(&state.borrow()).unwrap().rules.into_iter()
        .map(|rule| rule.extensions[0].clone()).collect::<Vec<_>>();
    let mouse = |message, x: f32, y: f32| {
        let x = (x * scale).round() as i16 as u16;
        let y = (y * scale).round() as i16 as u16;
        let point = (u32::from(x) | (u32::from(y) << 16)) as isize;
        unsafe { SendMessageW(hwnd, message, if message == WM_LBUTTONUP { 0 } else { 1 }, point) };
    };
    let snapshot = render();
    let first = snapshot.rule_rows[0].grip();
    let (x, y) = ((first.left + first.right) / 2.0, (first.top + first.bottom) / 2.0);
    let third = snapshot.rule_rows[2].bounds;
    let below_third = third.bottom - 4.0;
    let initial = ["pdf", "png", "zip", "lnk"];
    mouse(WM_LBUTTONDOWN, x, y);
    mouse(WM_LBUTTONUP, x, y);
    assert_eq!(order(), initial);

    mouse(WM_LBUTTONDOWN, x, y);
    mouse(WM_MOUSEMOVE, x, below_third);
    assert_eq!(order(), initial);
    unsafe { SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE.into(), 0); }
    mouse(WM_LBUTTONUP, x, below_third);
    assert_eq!(order(), initial);
    assert_ne!(unsafe { IsWindow(hwnd) }, 0);

    mouse(WM_LBUTTONDOWN, x, y);
    mouse(WM_MOUSEMOVE, x, below_third);
    unsafe {
        SendMessageW(hwnd, WM_SIZE, SIZE_MINIMIZED as usize, 0);
        SendMessageW(hwnd, WM_SIZE, 0, 0);
    }
    mouse(WM_LBUTTONUP, x, below_third);
    assert_eq!(order(), initial, "minimizing must cancel a pending rule move");

    mouse(WM_LBUTTONDOWN, x, y);
    mouse(WM_MOUSEMOVE, x, below_third);
    mouse(WM_LBUTTONUP, 4.0, below_third);
    assert_eq!(order(), initial);
    unsafe { SendMessageW(hwnd, WM_PAINT, 0, 0); }
    std::thread::sleep(SETTINGS_DURATION);

    mouse(WM_LBUTTONDOWN, x, y);
    mouse(WM_MOUSEMOVE, x, below_third);
    config.rules[3].enabled = false;
    save(&state.borrow(), &config).unwrap();
    mouse(WM_LBUTTONUP, x, below_third);
    assert_eq!(order(), initial);
    assert!(!load(&state.borrow()).unwrap().rules[3].enabled);

    mouse(WM_LBUTTONDOWN, x, y);
    mouse(WM_MOUSEMOVE, x, below_third);
    assert_eq!(order(), initial);
    mouse(WM_LBUTTONUP, x, below_third);
    assert_eq!(order(), ["png", "zip", "pdf", "lnk"]);
    unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(SendMessageW(hwnd, host::HAS_CONTROL_FOCUS, 0, 0), 0);
    }

    let persisted = WorkspaceStore::open(&directory.path().join("workspace.db")).unwrap();
    let restored = decode(persisted.settings().unwrap().get(KEY)).unwrap();
    assert_eq!(restored.rules[2].extensions, ["pdf"]);
    unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
}

#[test]
fn classification_shows_saved_batch_undo_and_reports_the_outcome() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let state = state.borrow();
    let settings = state.store.settings().unwrap();
    let render = |editor: &Editor, undo_available| {
        window_scene((800.0, 560.0), Backdrop::Mica, Tab::Organize, state.workspace.panels(),
            settings.get(KEY), editor, undo_available)
    };
    let mut editor = Editor::default();
    let has_undo = |body: &Scene| body.controls.iter().any(|control| Command::UndoOrganize.is_control(&control.action));
    let assert_preview_button = |body: &Scene, label| {
        let button = body.controls.iter().find(|control| Command::Run.is_control(&control.action)).unwrap();
        assert!(button.enabled && matches!(button.kind, ControlKind::PrimaryButton));
        assert_eq!(button.label, t(label));
    };
    let initial = render(&editor, true);
    assert!(has_undo(&initial));
    assert_preview_button(&initial, "organizer-generate-preview");

    let assert_summary = |body: &Scene, title: &str, icon: &str, counts: &[(&str, &str)]| {
        let bounds = |label: &str, style: usize| body.text.iter().find_map(|(bounds, text, format)| {
            (text == label && *format == style).then_some(*bounds)
        }).unwrap();
        let title = bounds(title, Tokens::SECTION_TITLE);
        assert!(bounds(icon, 4).right < title.left);
        for &(value, label) in counts {
            let label = bounds(label, 6);
            assert!(title.bottom <= label.top);
            assert!(body.text.iter().any(|(bounds, text, style)| {
                text == value && *style == 2 && bounds.top == label.top && bounds.right == label.left
            }));
        }
    };
    use luciddesk_ui::control_style::{CHECK_MARK, INFO, WARNING};
    let (sender, receiver) = std::sync::mpsc::channel();
    editor.applying = Some(PendingOrganize { command: Command::ApplyPreview, result: receiver });
    let moves = [
        (1, "Documents", "Report.pdf"),
        (2, "Images", "Photo.png"),
        (1, "Documents", "Notes.docx"),
    ].into_iter().map(|(id, group, name)| hybrid::OrganizeMove {
        identity: ShellIdentity::from_path(name),
        item_name: name.into(),
        target: PanelId::new(id),
        target_name: group.into(),
        rule: id as usize,
    }).collect();
    sender.send(Ok(hybrid::OrganizeOutcome::Applied(moves))).unwrap();
    assert!(editor.poll_organize());
    let applied = render(&editor, true);
    assert!(has_undo(&applied));
    assert_preview_button(&applied, "organizer-generate-preview");
    assert_summary(&applied, t("organizer-applied-heading"), CHECK_MARK, &[("3", t("organizer-organized"))]);
    let [documents, images] = applied.section_headers.as_slice() else { panic!("expected two destination groups") };
    assert_eq!(documents.title, "Documents");
    assert_eq!(images.title, "Images");
    for (group, count) in [(documents, "2"), (images, "1")] {
        assert_eq!(group.summary, crate::i18n::format("organizer-group-count", &[("count", count.into())]));
    }
    let row = |name| applied.text.iter().find(|(_, text, _)| text == name).unwrap().0;
    assert!(row(t("organizer-organized-icons")).bottom < documents.bounds.top);
    for name in ["Report.pdf", "Notes.docx"] {
        assert!(documents.bounds.bottom <= row(name).top && row(name).bottom < images.bounds.top);
    }
    assert!(images.bounds.bottom <= row("Photo.png").top);

    for (restored, skipped, title, icon) in [
        (2, 0, "organizer-undo-heading", CHECK_MARK),
        (2, 1, "organizer-undo-summary", WARNING),
        (0, 2, "organizer-undo-summary", WARNING),
        (0, 0, "organizer-undo-summary", INFO),
    ] {
        let (sender, receiver) = std::sync::mpsc::channel();
        editor.applying = Some(PendingOrganize { command: Command::UndoOrganize, result: receiver });
        sender.send(Ok(hybrid::OrganizeOutcome::Undone { restored, skipped })).unwrap();
        assert!(editor.poll_organize());
        let body = render(&editor, false);
        assert!(!has_undo(&body));
        assert!(body.section_headers.is_empty());
        assert_preview_button(&body, "organizer-return-to-preview");
        assert_summary(&body, t(title), icon, &[
            (&restored.to_string(), t("organizer-restored")),
            (&skipped.to_string(), t("organizer-undo-not-restored")),
        ]);
    }
}

#[test]
fn preview_keeps_distinct_targets_with_the_same_name() {
    let _sta = crate::pane::test_support::apartment();
    let title = "Reference documents for the new desktop organization workflow";
    let entries = [(1, "One.pdf"), (2, "Two.pdf"), (1, "Three.pdf")]
        .map(|(target, name)| hybrid::PreviewEntry::Move(hybrid::OrganizeMove {
            identity: ShellIdentity::from_path(name),
            item_name: name.into(),
            target: PanelId::new(target),
            target_name: title.into(),
            rule: target as usize,
        }));
    let editor = Editor {
        preview: Some(hybrid::OrganizePreview::fixture(entries.into(), None)),
        ..Editor::default()
    };
    let scene = window_scene((480.0, 380.0), Backdrop::Mica, Tab::Organize, &[], None, &editor, false);
    assert_eq!(scene.section_headers.len(), 2);
    assert_eq!(scene.section_headers[0].title, format!("#1 · {title}"));
    assert_eq!(scene.section_headers[1].title, format!("#2 · {title}"));
    let second_group = scene.section_headers[1].bounds;
    let row = |name| scene.text.iter().find(|(_, value, _)| value == name).unwrap().0;
    assert!(row("Three.pdf").bottom < second_group.top);
    assert!(row("Two.pdf").top >= second_group.bottom);
}

#[test]
fn preview_and_reconfirmation_identify_a_single_destination_with_a_duplicate_title() {
    let _sta = crate::pane::test_support::apartment();
    let panels = [1, 2].map(|id| Panel::new(PanelId::new(id), "Reports", RectDip::default()));
    let entry = |target| hybrid::PreviewEntry::Move(hybrid::OrganizeMove {
        identity: ShellIdentity::from_path("Report.pdf"),
        item_name: "Report.pdf".into(),
        target: PanelId::new(target),
        target_name: "Reports".into(),
        rule: 1,
    });
    let changes = vec![hybrid::PreviewChange::Changed { before: entry(1), after: entry(2) }];
    let editor = Editor {
        preview: Some(hybrid::OrganizePreview::fixture(vec![entry(2)], Some(changes))),
        ..Editor::default()
    };
    let scene = window_scene((480.0, 380.0), Backdrop::Mica, Tab::Organize, &panels, None, &editor, false);
    assert_eq!(scene.section_headers[0].title, "#2 · Reports");
    let change = &scene.destination_changes[0];
    assert_eq!(change.before.group, "#1 · Reports");
    assert_eq!(change.after.group, "#2 · Reports");
}

#[test]
fn apply_enqueue_failure_keeps_confirmed_preview_and_expanded_skipped_items() {
    let (_directory, state) = test_state();
    let window = windows_window::Window::new("Organize enqueue failure").create().unwrap();
    let hwnd = window.hwnd().cast();
    let item = hybrid::PreviewEntry::Move(hybrid::OrganizeMove {
        identity: ShellIdentity::from_path("report.pdf"),
        item_name: "report.pdf".into(), target: PanelId::new(1), target_name: "Documents".into(), rule: 1,
    });
    let entries = vec![item.clone(), hybrid::PreviewEntry::Skip {
        identity: ShellIdentity::Namespace { parsing_name: "test:virtual".into() },
        item_name: "Virtual icon".into(), reason: hybrid::SkipReason::VirtualIcon,
    }];
    let mut editor = Editor {
        preview: Some(hybrid::OrganizePreview::fixture(entries.clone(), Some(vec![hybrid::PreviewChange::Added(item.clone())]))),
        show_skipped: Some(true),
        ..Editor::default()
    };
    editor.reveal(Command::ToggleSkipped);
    assert!(state.borrow().session.is_none());
    editor.execute(&state, hwnd, Command::ApplyPreview);
    assert_eq!(editor.organize_error.as_deref(), Some(t("classification-desktop-unavailable")));
    let preview = editor.preview.as_ref().unwrap();
    assert_eq!(preview.entries, entries);
    assert!(matches!(preview.changes.as_deref(), Some([hybrid::PreviewChange::Added(entry)]) if *entry == item));
    assert_eq!(editor.show_skipped, Some(true));
    assert!(matches!(editor.reveal[Tab::Organize as usize], Some(Command::ToggleSkipped)));
    assert!(editor.applying.is_none());
}

#[test]
fn reconfirm_keeps_rule_changes_and_expandable_skip_reasons() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let item = hybrid::OrganizeMove {
        identity: ShellIdentity::from_path("Report.pdf"),
        item_name: "Report.pdf".into(),
        target: PanelId::new(1),
        target_name: "Documents".into(),
        rule: 2,
    };
    let moved = hybrid::PreviewEntry::Move(item.clone());
    let skipped = hybrid::PreviewEntry::Skip {
        identity: ShellIdentity::from_path("Draft.docx"),
        item_name: "Draft.docx".into(),
        reason: hybrid::SkipReason::TemporaryFile,
    };
    let preview = hybrid::OrganizePreview::fixture(vec![moved.clone(), skipped], Some(vec![
        hybrid::PreviewChange::Changed {
            before: hybrid::PreviewEntry::Move(hybrid::OrganizeMove { rule: 1, ..item }),
            after: moved,
        },
    ]));
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut editor = Editor {
        applying: Some(PendingOrganize { command: Command::ApplyPreview, result: receiver }),
        ..Editor::default()
    };
    sender.send(Ok(hybrid::OrganizeOutcome::Reconfirm(preview))).unwrap();
    assert!(editor.poll_organize());
    let render = |editor: &Editor| {
        window_scene((480.0, 380.0), Backdrop::Mica, Tab::Organize, &[], None, editor, false)
    };
    let closed = render(&editor);
    assert!(closed.destination_changes.is_empty());
    assert!(closed.controls.iter().any(|control| {
        Command::ApplyPreview.is_control(&control.action) && control.label == t("classification-preview-confirm")
    }));
    assert!(!closed.text.iter().any(|(_, text, _)| text == t("classification-skip-temporary")));
    editor.execute(&state, std::ptr::null_mut(), Command::ToggleSkipped);
    let expanded = render(&editor);
    assert!(expanded.text.iter().any(|(_, text, _)| text == t("classification-skip-temporary")));
    assert!(expanded.controls.iter().any(|control| {
        Command::ToggleSkipped.is_control(&control.action) && control.selected
    }));
}

#[test]
fn classification_stages_align_and_render() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    show_rules(&state).unwrap();
    let hwnd = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    let mut draft = Editor::default();
    draft.execute(&state, hwnd, Command::AddTemplate(Template::Documents));
    assert!(draft.editing());

    let move_to = |name: &str, target, target_name: &str, rule| {
        hybrid::PreviewEntry::Move(hybrid::OrganizeMove {
            identity: ShellIdentity::from_path(name),
            item_name: name.into(),
            target: PanelId::new(target),
            target_name: target_name.into(),
            rule,
        })
    };
    let document = move_to("季度报告.pdf", 1, "文档", 1);
    let image = move_to("项目封面.png", 2, "项目素材", 2);
    let notes = move_to("会议纪要.docx", 1, "文档", 3);
    let skipped = hybrid::PreviewEntry::Skip {
        identity: ShellIdentity::from_path("预算草稿.docx"),
        item_name: "预算草稿.docx".into(),
        reason: hybrid::SkipReason::NoMatch,
    };
    let mut before_skip = skipped.clone();
    if let hybrid::PreviewEntry::Skip { reason, .. } = &mut before_skip {
        *reason = hybrid::SkipReason::MissingTarget;
    }
    let entries = vec![document.clone(), image, notes, skipped.clone()];
    let organized = entries.iter().filter_map(|entry| match entry {
        hybrid::PreviewEntry::Move(item) => Some(item.clone()),
        hybrid::PreviewEntry::Skip { .. } => None,
    }).collect();
    let (_sender, receiver) = std::sync::mpsc::channel();
    let mut stages = [
        ("rules", Editor::default(), false),
        ("rule-details", Editor { expanded: Some(1), ..Editor::default() }, false),
        ("edit", draft, false),
        ("preview", Editor {
            preview: Some(hybrid::OrganizePreview::fixture(entries.clone(), None)),
            ..Editor::default()
        }, true),
        ("updated", Editor {
            preview: Some(hybrid::OrganizePreview::fixture(entries, Some(vec![
                hybrid::PreviewChange::Changed {
                    before: move_to("季度报告.pdf", 2, "项目素材", 2),
                    after: document,
                },
                hybrid::PreviewChange::Changed { before: before_skip, after: skipped },
            ]))),
            show_skipped: Some(true),
            ..Editor::default()
        }, false),
        ("empty", Editor {
            preview: Some(hybrid::OrganizePreview::fixture(vec![], None)),
            ..Editor::default()
        }, false),
        ("undoing", Editor {
            applying: Some(PendingOrganize { command: Command::UndoOrganize, result: receiver }),
            ..Editor::default()
        }, false),
        ("result", Editor {
            result: Some(OrganizeResult::Applied(organized)),
            ..Editor::default()
        }, true),
        ("undo-result", Editor {
            result: Some(OrganizeResult::Undone { restored: 2, skipped: 0 }),
            ..Editor::default()
        }, false),
        ("undo-partial", Editor {
            result: Some(OrganizeResult::Undone { restored: 2, skipped: 1 }),
            ..Editor::default()
        }, false),
    ];
    let (mut panels, mut settings) = {
        let state = state.borrow();
        (state.workspace.panels().to_vec(), state.store.settings().unwrap())
    };
    let mut rules = decode(settings.get(KEY)).unwrap();
    panels.iter_mut().find(|panel| panel.id() == PanelId::new(1)).unwrap().set_title("文档");
    panels.iter_mut().find(|panel| panel.id() == PanelId::new(2)).unwrap().set_title("项目素材");
    rules.rules[0].item_type = Some(ClassificationItemType::File);
    rules.rules[0].extensions = ["pdf", "docx", "xlsx"].map(str::to_owned).into();
    rules.rules[0].name_contains = Some("报告".into());
    rules.rules[1].target_panel = 2;
    rules.rules[1].extensions = ["png", "jpg", "webp"].map(str::to_owned).into();
    rules.rules[1].name_regex = Some("^(screenshot|capture)-[0-9]{8}-[0-9]{6}$".into());
    rules.rules.push(ClassificationRule {
        target_panel: 99,
        enabled: false,
        item_type: Some(ClassificationItemType::Shortcut),
        extensions: Vec::new(),
        name_contains: None,
        name_regex: None,
    });
    settings.insert(KEY.into(), SettingValue::Text(encode(&rules).unwrap()));
    let device = GpuDevice::new_warp().unwrap();
    let export = std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some();
    for locale in 0..crate::i18n::LANGUAGES.len() - 1 {
        crate::i18n::with_locale(locale, || {
            let painter = Painter::new().unwrap();
            for (width, height, scale, dark) in [
                (480.0, 380.0, 1.0, false), (800.0, 560.0, 1.0, false),
                (800.0, 560.0, 1.0, true), (940.0, 620.0, 1.5, true),
            ] {
                for (name, editor, undo_available) in &mut stages {
                    if let Some(draft) = &mut editor.draft {
                        draft.rule.target_panel = 1;
                        draft.trial = (dark || width < 500.0).then(|| trial_label(hybrid::RuleTrial {
                            matched: 5,
                            superseded: 2,
                            examples: vec!["季度报告.pdf".into(), "Project Notes.docx".into(), "List.xlsx".into()],
                        }));
                    }
                    let tab = if matches!(*name, "rules" | "rule-details" | "edit") { Tab::Rules } else { Tab::Organize };
                    let layout = |height| window_scene(
                        (width, height), Backdrop::Mica, tab, &panels,
                        settings.get(KEY), editor, *undo_available,
                    );
                    let fit_example = locale == 0 && width == 800.0 && *name == "updated";
                    let height = if fit_example {
                        let scene = organizer_titlebar(layout(height), width, false);
                        preferred_preview_height(&scene)
                    } else {
                        height
                    };
                    let body = layout(height);
                    let tabs: Vec<_> = body.controls.iter().filter(|control| matches!(control.kind, ControlKind::Tab(_))).collect();
                    if tab == Tab::Organize {
                        assert!(tabs.is_empty());
                    } else {
                        let [rules, organize] = tabs.as_slice() else { panic!("expected two organizer tabs") };
                        assert_eq!(rules.bounds.left, SIDE_MARGIN);
                        assert_eq!(rules.bounds.right + Tokens::GAP, organize.bounds.left);
                        assert!(tabs.iter().any(|control| control.selected
                            && matches!(control.action, Action::OrganizeTab(selected) if selected == tab)));
                        for control in tabs {
                            assert_eq!(control.bounds.bottom - control.bounds.top, NavigationItem::HEIGHT);
                            assert!(painter.label_width(&control.label).unwrap() <= control.bounds.right - control.bounds.left
                                - NavigationItem::LABEL_INSET - NavigationItem::END_INSET + 0.01);
                        }
                    }
                    for card in &body.cards {
                        assert_eq!(card.left, SIDE_MARGIN);
                        assert!((card.right - (width - SIDE_MARGIN)).abs() < 0.01);
                    }
                    assert!(body.cards.windows(2).all(|cards| cards[0].bottom <= cards[1].top));
                    if let Some(last) = body.controls.iter().rev().find(|control| {
                        matches!(control.action, Action::Classification(command) if command.is_footer())
                    }) {
                        assert!((last.bounds.right - (width - SIDE_MARGIN)).abs() < 0.01);
                    }
                    let control = |command: Command| body.controls.iter().find(|control| command.is_control(&control.action));
                    if let Some(draft) = &editor.draft {
                        let test = control(Command::TestRule).unwrap();
                        assert_eq!(test.label, t("classification-test"));
                        let cancel = control(Command::Cancel).unwrap();
                        let save = control(Command::Save).unwrap();
                        assert!(test.bounds.right < cancel.bounds.left && cancel.bounds.right < save.bounds.left);
                        assert!((test.bounds.left - SIDE_MARGIN).abs() < 0.01);
                        for button in [test, cancel, save] {
                            assert!(painter.label_width(&button.label).unwrap() <= button.bounds.right - button.bounds.left);
                        }
                        let title = t("classification-test-title");
                        assert_eq!(body.text.iter().any(|(_, text, _)| text == title), draft.trial.is_some());
                        if let Some(trial) = &draft.trial {
                            let line = |value: &str| body.text.iter().find(|(_, text, _)| text == value).unwrap().0;
                            assert!(line(title).bottom < line(&trial.summary).top);
                            assert!(line(&trial.summary).bottom < line(&trial.examples).top);
                        }
                    }
                    if let Some(preview) = &editor.preview {
                        let refresh = control(Command::Run).unwrap();
                        assert!(refresh.enabled && matches!(refresh.kind, ControlKind::QuietButton(_)));
                        assert_eq!(refresh.label, t("organizer-refresh-preview"));
                        assert_eq!(refresh.bounds.left, SIDE_MARGIN);
                        assert!(control(Command::CancelPreview).unwrap().enabled);
                        assert_eq!(control(Command::ApplyPreview).is_some_and(|button| button.enabled && matches!(button.kind, ControlKind::PrimaryButton)),
                            preview.move_count() > 0);
                        if !preview.entries.is_empty() {
                            for key in ["organizer-to-group", "organizer-skipped"] {
                                let label = body.text.iter().find(|(_, label, _)| label == t(key)).unwrap().0;
                                assert!(body.cards[0].left < label.left && label.right < body.cards[0].right);
                                if let Some(undo) = control(Command::UndoOrganize) {
                                    assert!(label.right < undo.bounds.left || label.bottom < undo.bounds.top);
                                }
                            }
                        }
                        if preview.move_count() > 0 {
                            let row_top = |key| body.text.iter().find(|(_, text, _)| text == t(key)).unwrap().0.top;
                            let skipped = control(Command::ToggleSkipped).unwrap();
                            let ControlKind::SectionDisclosure { summary_width } = skipped.kind else {
                                panic!("expected a skipped section heading");
                            };
                            assert_eq!(skipped.label, t("classification-preview-skipped"));
                            let count_text = crate::i18n::format("organizer-group-count", &[("count", "1".into())]);
                            let skipped_count = body.text.iter().find(|(bounds, text, style)| {
                                bounds.top == skipped.bounds.top && text == &count_text && *style == Tokens::SECONDARY_VALUE
                            }).unwrap().0;
                            assert_eq!(skipped_count.right - skipped_count.left, summary_width);
                            let padding = luciddesk_ui::controls::InlineControl::SECTION_DISCLOSURE_PADDING;
                            assert_eq!(skipped_count.right + padding, skipped.bounds.right);
                            assert!(row_top("classification-preview-moves") < skipped.bounds.top);
                            let expanded = preview.changes.is_some();
                            assert_eq!(skipped.selected, expanded);
                            assert_eq!(body.text.iter().any(|(bounds, text, _)| {
                                bounds.top >= skipped.bounds.bottom && text == "预算草稿.docx"
                            }), expanded);
                            let groups: Vec<_> = body.section_headers.iter().map(|header| header.title.as_str()).collect();
                            assert_eq!(groups, ["文档", "项目素材"]);
                            for (header, count) in body.section_headers.iter().zip([2, 1]) {
                                let summary = crate::i18n::format("organizer-group-count", &[("count", count.to_string())]);
                                assert_eq!(header.summary, summary);
                                assert!(summary.contains(&count.to_string()));
                                let [icon, title, count] = header.cells();
                                assert_eq!(header.bounds.left, icon.left);
                                assert!(icon.right < title.left && title.right < count.left);
                                assert_eq!(count.right, header.bounds.right);
                            }
                            let item_row = |name| body.text.iter()
                                .find(|(_, value, style)| value == name && *style != Tokens::SECTION_TITLE)
                                .unwrap().0;
                            assert!(body.section_headers[0].bounds.bottom <= item_row("季度报告.pdf").top);
                            assert!(item_row("季度报告.pdf").bottom < item_row("会议纪要.docx").top);
                            assert!(item_row("会议纪要.docx").bottom < body.section_headers[1].bounds.top);
                            assert!(body.section_headers[1].bounds.bottom <= item_row("项目封面.png").top);
                            assert!(item_row("项目封面.png").bottom < skipped.bounds.top);
                            let matched_rule = crate::i18n::format("organizer-matched-rule", &[("rule", "3".into())]);
                            assert_eq!(item_row(&matched_rule).top, item_row("会议纪要.docx").top);
                            let [_, title, count] = body.section_headers[0].cells();
                            assert_eq!(item_row("季度报告.pdf").left, title.left);
                            assert_eq!(item_row(&matched_rule).right, count.right);
                            assert_eq!(skipped_count.right, count.right);
                            if preview.changes.is_some() {
                                assert!(row_top("classification-preview-differences") < row_top("classification-preview-moves"));
                                assert_eq!(control(Command::ApplyPreview).unwrap().label, t("classification-preview-confirm"));
                                let [change] = body.destination_changes.as_slice() else { panic!("expected one destination change") };
                                let title_row = |name| body.text.iter()
                                    .find(|(_, text, style)| text == name && *style == Tokens::SECTION_TITLE)
                                    .unwrap().0;
                                let filename = title_row("季度报告.pdf");
                                let status = body.text.iter().find(|(bounds, text, style)| {
                                    *style == Tokens::SECONDARY_VALUE && bounds.top == filename.top
                                        && text == t("classification-diff-changed")
                                }).unwrap().0;
                                assert!(filename.right < status.left && filename.bottom < change.bounds.top);
                                assert_eq!(change.before.group, "项目素材");
                                assert_eq!(change.after.group, "文档");
                                assert!(change.before.rule.contains('2') && change.after.rule.contains('1'));
                                let [original, arrow, updated] = change.cells();
                                assert_eq!(original.right, arrow.left);
                                assert_eq!(arrow.right, updated.left);
                                assert!(body.cards[1].left < original.left && updated.right < body.cards[1].right);
                                assert_eq!(change.bounds.bottom - change.bounds.top, DestinationChange::HEIGHT);
                                for (bounds, destination) in change.destinations() {
                                    let [group, rule] = destination.cells(bounds);
                                    assert_eq!(group.top, rule.top);
                                    assert_eq!(group.bottom, rule.bottom);
                                    assert!(group.right < rule.left && rule.right <= bounds.right);
                                    assert!(!destination.truncated);
                                }
                                let reason_change = crate::i18n::format("classification-diff-transition", &[
                                    ("before", t("classification-skip-target").into()),
                                    ("after", t("classification-skip-no-match").into()),
                                ]);
                                let reason = item_row(&reason_change);
                                assert!(reason.top > change.bounds.bottom);
                                assert!(reason.top >= title_row("预算草稿.docx").bottom);
                            } else {
                                assert!(body.destination_changes.is_empty());
                            }
                        }
                    }
                    if editor.editing() {
                        assert!(matches!(control(Command::Save).unwrap().kind, ControlKind::PrimaryButton));
                        assert!(control(Command::Run).is_none());
                        assert_eq!(body.cards.len(), 1);
                        let regex = control(Command::DraftRegex).unwrap();
                        assert!(regex.bounds.right - regex.bounds.left >=
                            components::text_width(&regex.label, 14.0) + Tokens::CHECKBOX_INSET);
                    }
                    if editor.applying.is_some() {
                        assert!(control(Command::ApplyPreview).is_none() && control(Command::UndoOrganize).is_none());
                    }
                    if let Some(result) = &editor.result {
                        let has_details = matches!(result, OrganizeResult::Applied(moves) if !moves.is_empty());
                        assert_eq!(body.cards.len(), if has_details { 2 } else { 1 });
                        for (bounds, _, _) in &body.text {
                            assert!(body.cards.iter().any(|card| {
                                card.left < bounds.left && bounds.right <= card.right
                                    && card.top < bounds.top && bounds.bottom < card.bottom
                            }));
                            if let Some(undo) = control(Command::UndoOrganize) {
                                assert!(bounds.top >= undo.bounds.bottom || bounds.right <= undo.bounds.left || bounds.bottom <= undo.bounds.top);
                            }
                        }
                        assert!(control(Command::Run).unwrap().enabled);
                    }
                    if *undo_available {
                        assert!(control(Command::UndoOrganize).unwrap().enabled);
                    }
                    let mut scrolled = organizer_titlebar(
                        window_scene((width, height), Backdrop::Mica, tab, &panels, settings.get(KEY), editor, *undo_available),
                        width, false,
                    );
                    let mut offset = f32::MAX;
                    scrolled.scroll_to(width, height, &mut offset);
                    for (header, original) in scrolled.section_headers.iter().zip(&body.section_headers) {
                        assert_eq!(header.bounds.top, (original.bounds.top + TITLE_HEIGHT) - offset);
                    }
                    for (change, original) in scrolled.destination_changes.iter().zip(&body.destination_changes) {
                        assert_eq!(change.bounds.top, (original.bounds.top + TITLE_HEIGHT) - offset);
                    }

                    let mut body = organizer_titlebar(body, width, false);
                    assert_eq!(body.caption_icon.unwrap().left, SIDE_MARGIN);
                    body.scroll_to(width, height, &mut 0.0);
                    if fit_example {
                        assert_eq!(body.scroll_max, 0.0);
                        assert_eq!(body.viewport.unwrap().bottom - body.content_bottom(), Tokens::MARGIN);
                    }
                    for control in &body.controls {
                        assert!(control.bounds.left >= 0.0 && control.bounds.right <= width + 0.01);
                        if matches!(control.action, Action::Classification(command) if command.is_footer()) {
                            let viewport = body.viewport.unwrap();
                            assert!(control.bounds.top > viewport.bottom && control.bounds.bottom < height);
                            assert!(body.accepts_pointer(control, control.bounds.left + 2.0, control.bounds.top + 2.0));
                        }
                    }
                    let w = (width * scale) as u32;
                    let h = (height * scale) as u32;
                    let bitmap = crate::pane::canvas::Offscreen::new(&device, w, h).unwrap();
                    painter.paint(&bitmap.target, &body, width, height, scale, dark, false, None, None, &HashMap::new()).unwrap();
                    let pixels = bitmap.pixels().unwrap();
                    assert_eq!(pixels[0] < 128, dark);
                    if *name == "rules" && width == 800.0 {
                        let grip = body.rule_rows[0].grip();
                        let left = grip.left.round() as u32;
                        let right = grip.right.round() as u32;
                        let top = grip.top.round() as u32;
                        let bottom = grip.bottom.round() as u32;
                        let sample = |x, y| pixels[((y * w + x) * 4) as usize];
                        let background = sample(left, (top + bottom) / 2);
                        let points: Vec<_> = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)))
                            .filter(|&(x, y)| sample(x, y).abs_diff(background) > 40)
                            .collect();
                        let ink_left = points.iter().map(|&(x, _)| x).min().unwrap();
                        let ink_right = points.iter().map(|&(x, _)| x).max().unwrap();
                        assert!((ink_left + ink_right + 1).abs_diff(left + right) <= 2);
                        let bands = points.windows(2).filter(|pair| pair[1].1 > pair[0].1 + 1).count() + 1;
                        assert_eq!(bands, 3);
                    }
                    if export && locale == 0 && width == 800.0 {
                        let mut bmp = vec![0u8; 54];
                        bmp[0..2].copy_from_slice(b"BM");
                        bmp[2..6].copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
                        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
                        bmp[18..22].copy_from_slice(&(w as i32).to_le_bytes());
                        bmp[22..26].copy_from_slice(&(-(h as i32)).to_le_bytes());
                        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
                        bmp[28..30].copy_from_slice(&32u16.to_le_bytes());
                        bmp.extend(pixels);
                        let theme = if dark { "dark" } else { "light" };
                        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../target").join(format!("desktop-organizer-{name}-{theme}.bmp"));
                        std::fs::write(path, bmp).unwrap();
                    }
                }
            }
        });
    }
    drop(stages);
    unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
}

#[test]
fn classification_templates_prefill_editable_rules_and_require_a_target() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    for id in [PanelId::new(1), PanelId::new(2)] {
        state.borrow_mut().workspace.panel_mut(id).unwrap().set_locked(true);
    }
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    let mut editor = Editor::default();

    {
        let state = state.borrow();
        let settings = state.store.settings().unwrap();
        let no_targets = window_scene((480.0, 380.0), Backdrop::Mica, Tab::Rules, &[], settings.get(KEY), &editor, false);
        for label in ["classification-add", "organizer-rule-templates"] {
            assert!(no_targets.controls.iter().any(|control| control.label == t(label) && !control.enabled));
        }
        assert!(no_targets.text.iter().any(|(_, text, _)| text == t("classification-no-target")));
    }

    for (template, example) in [
        (Template::Documents, "pdf"),
        (Template::Images, "png"),
        (Template::Videos, "mp4"),
        (Template::Audio, "flac"),
        (Template::Installers, "msi"),
        (Template::Archives, "zip"),
        (Template::Shortcuts, "lnk"),
    ] {
        editor.execute(&state, hwnd, Command::AddTemplate(template));
        assert!(matches!(editor.take_reveal(Tab::Rules), Some(Command::Target(id)) if id.get() == 0));
        let draft = editor.draft.as_ref().unwrap();
        let rule = draft.edited_rule();
        assert!(rule.extensions.iter().any(|ext| ext == example));
        let file_only = matches!(template, Template::Documents | Template::Videos | Template::Audio | Template::Installers);
        assert_eq!(rule.item_type, file_only.then_some(ClassificationItemType::File));
        assert_eq!(rule.target_panel, 0, "two groups are available");
        editor.execute(&state, hwnd, Command::Save);
        assert!(editor.editing() && editor.error.is_some());
        assert_eq!(load(&state.borrow()).unwrap().rules.len(), 2);
        editor.execute(&state, hwnd, Command::Cancel);
    }

    editor.execute(&state, hwnd, Command::AddTemplate(Template::Documents));
    let body = {
        let state = state.borrow();
        let settings = state.store.settings().unwrap();
        window_scene((800.0, 560.0), Backdrop::Mica, Tab::Rules, state.workspace.panels(), settings.get(KEY), &editor, false)
    };
    let shown_types = body.controls.iter().find_map(|control| match &control.action {
        Action::Dropdown(options) if options.iter().any(|(_, action, _)| {
            matches!(action, Action::Classification(Command::DraftItemType(_)))
        }) => Some(options),
        _ => None,
    }).unwrap();
    assert_eq!(shown_types.len(), 4);
    assert!(shown_types.iter().any(|(_, action, selected)| {
        *selected && Command::DraftItemType(Some(ClassificationItemType::File)).is_control(action)
    }));
    let extensions = unsafe { GetDlgItem(hwnd, Field::Extensions.id()) };
    unsafe {
        SetWindowTextW(extensions, windows_sys::w!("pdf, docx"));
    }
    editor.execute(&state, hwnd, Command::Target(PanelId::new(2)));
    editor.execute(&state, hwnd, Command::Save);
    assert!(editor.error.is_none());
    assert!(!editor.editing());
    let saved = load(&state.borrow()).unwrap();
    assert!(!saved.enabled);
    assert_eq!(saved.rules.len(), 3);
    assert_eq!(saved.rules[2].target_panel, 2);
    assert_eq!(saved.rules[2].extensions, ["pdf", "docx"]);
    assert_eq!(saved.rules[2].item_type, Some(ClassificationItemType::File));
    assert!(saved.rules[..2].iter().all(|rule| rule.item_type.is_none()));

    editor.execute(&state, hwnd, Command::Add);
    editor.execute(&state, hwnd, Command::DraftItemType(Some(ClassificationItemType::Folder)));
    editor.execute(&state, hwnd, Command::Save);
    assert!(editor.error.is_none());
    let saved = load(&state.borrow()).unwrap();
    assert_eq!(saved.rules[3].item_type, Some(ClassificationItemType::Folder));
    assert!(saved.rules[3].extensions.is_empty());

    editor.execute(&state, hwnd, Command::Edit(2));
    editor.execute(&state, hwnd, Command::DraftItemType(None));
    editor.execute(&state, hwnd, Command::Save);
    assert!(editor.error.is_none());
    assert_eq!(load(&state.borrow()).unwrap().rules[2].item_type, None);
    unsafe {
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn classification_details_show_one_rule_without_writing_settings() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let mut config = load(&state.borrow()).unwrap();
    config.rules[0].item_type = Some(ClassificationItemType::File);
    config.rules[0].extensions.extend(["presentation", "spreadsheet", "technical-drawing", "document-template"].map(str::to_owned));
    config.rules[0].name_contains = Some("报告".into());
    config.rules[1].name_regex = Some("^Screenshot-.*$".into());
    config.rules[1].target_panel = 99;
    config.rules[1].enabled = false;
    save(&state.borrow(), &config).unwrap();
    let revision = state.borrow().store.change_count();
    let mut editor = Editor::default();
    let render = |editor: &Editor| {
        let mut body = Scene::empty(Backdrop::Mica, Tokens::MARGIN, TITLE_HEIGHT);
        table::draw(
            &mut body,
            Rect::from_xywh(Tokens::MARGIN, 0.0, 480.0 - 2.0 * Tokens::MARGIN, 0.0),
            state.borrow().workspace.panels(),
            &config.rules,
            editor,
            None,
        );
        body
    };
    let contains = |body: &Scene, value: &str, format: usize| body.text.iter().any(|(_, text, style)| text == value && *style == format);
    let hwnd = std::ptr::null_mut();
    let collapsed = render(&editor);
    let extensions = config.rules[0].extensions.join(", ");
    let condition_values = [extensions.as_str(), "报告", "png", "^Screenshot-.*$"];
    assert!(!collapsed.text.iter().any(|(_, value, _)| {
        condition_values.contains(&value.as_str())
    }));
    assert_eq!(
        collapsed.rule_rows[0].bounds.bottom - collapsed.rule_rows[0].bounds.top,
        collapsed.rule_rows[1].bounds.bottom - collapsed.rule_rows[1].bounds.top,
    );
    let unavailable = collapsed.controls.iter().find(|control| Command::ToggleDetails(1).is_control(&control.action)).unwrap();
    assert_eq!(unavailable.label, t("classification-missing"));
    assert!(matches!(
        unavailable.kind,
        ControlKind::RuleDisclosure { missing_target: true, enabled: false, .. }
    ));
    assert!(collapsed.controls.iter().any(|control| Command::Toggle(1).is_control(&control.action) && !control.selected));
    for (bounds, _, _) in &collapsed.text {
        assert!(bounds.left >= Tokens::MARGIN && bounds.right <= 480.0 - Tokens::MARGIN);
    }

    editor.execute(&state, hwnd, Command::ToggleDetails(0));
    let first = render(&editor);
    assert!(contains(&first, &extensions, 1));
    assert!(contains(&first, "报告", 1));
    assert!(!first.text.iter().any(|(_, value, _)| value == "png"));
    assert!(first.controls.iter().any(|control| {
        Command::ToggleDetails(0).is_control(&control.action) && control.selected
    }));

    editor.detail_motions.insert(0, Motion::settled(0.5, Instant::now()));
    let expanding = render(&editor);
    let clip = &expanding.disclosure_clips[0].bounds;
    let (extension_index, _) = expanding.text.iter().enumerate()
        .find(|(_, (_, value, _))| value == &extensions).unwrap();
    assert!(expanding.disclosure_text_clip(extension_index).is_some());
    assert!(collapsed.rule_rows[1].bounds.top < expanding.rule_rows[1].bounds.top);
    assert!(expanding.rule_rows[1].bounds.top < first.rule_rows[1].bounds.top);
    assert!(clip.bottom <= expanding.rule_rows[1].bounds.top);
    editor.finish_disclosure_animations();

    editor.execute(&state, hwnd, Command::ToggleDetails(1));
    let second = render(&editor);
    assert!(!contains(&second, &extensions, 1));
    assert!(contains(&second, "png", 1));
    assert!(contains(&second, "^Screenshot-.*$", 1));
    editor.execute(&state, hwnd, Command::ToggleDetails(1));
    assert!(!contains(&render(&editor), "png", 1));
    assert_eq!(state.borrow().store.change_count(), revision);
}

#[test]
fn rule_animations_reverse_and_clear_after_the_transition() {
    let _sta = crate::pane::test_support::apartment();
    let start = Instant::now();
    let mut editor = Editor { expanded: Some(0), ..Editor::default() };
    editor.animate_details(None, start);
    assert_eq!(editor.detail_fraction(0, start), 0.0);
    let halfway = start + SETTINGS_DURATION / 2;
    let fraction = editor.detail_fraction(0, halfway);
    assert!(fraction > 0.0 && fraction < 1.0);

    editor.expanded = None;
    editor.animate_details(Some(0), halfway);
    assert_eq!(editor.detail_fraction(0, halfway), fraction);
    assert!(editor.tick_disclosure_animations(halfway));
    let finished = halfway + SETTINGS_DURATION;
    assert!(!editor.tick_disclosure_animations(finished));
    assert_eq!(editor.detail_fraction(0, finished), 0.0);
}

#[test]
fn skipped_preview_animates_the_visible_rows_and_reverses_without_jumping() {
    let _sta = crate::pane::test_support::apartment();
    let preview = hybrid::OrganizePreview::fixture((1..=8).map(|index| {
        let item_name = format!("Draft {index}.txt");
        hybrid::PreviewEntry::Skip {
            identity: ShellIdentity::from_path(&item_name),
            item_name,
            reason: hybrid::SkipReason::NoMatch,
        }
    }).collect(), None);
    let render = |expanded, fraction| {
        let mut scene = Scene::empty(Backdrop::Mica, SIDE_MARGIN, TITLE_HEIGHT);
        table::draw_preview(&mut scene, Rect::from_xywh(SIDE_MARGIN, TITLE_HEIGHT, 768.0, 0.0), &[], &preview, (expanded, fraction));
        scene
    };
    let start = Instant::now();
    let mut editor = Editor { show_skipped: Some(true), ..Editor::default() };
    assert!(editor.animate_skipped(false, start, true));
    assert_eq!(editor.skipped_fraction(true, start), 0.0);
    let halfway = start + SETTINGS_DURATION / 2;
    let fraction = editor.skipped_fraction(true, halfway);
    assert!(fraction > 0.0 && fraction < 1.0);

    let closed = render(false, 0.0);
    let expanding = render(true, fraction);
    let open = render(true, 1.0);
    let clip = &expanding.disclosure_clips[0];
    assert!(!clip.text.is_empty() && !clip.separators.is_empty());
    assert!(expanding.disclosure_text_clip(clip.text.start).is_some());
    assert!(expanding.disclosure_separator_clip(clip.separators.end - 1).is_some());
    assert!(closed.content_bottom() < expanding.content_bottom());
    assert!(expanding.content_bottom() < open.content_bottom());

    editor.show_skipped = Some(false);
    assert!(editor.animate_skipped(true, halfway, true));
    assert!((editor.skipped_fraction(false, halfway) - fraction).abs() < 0.001);
    assert!(!editor.tick_disclosure_animations(halfway + SETTINGS_DURATION));
    assert_eq!(editor.skipped_fraction(false, halfway + SETTINGS_DURATION), 0.0);
    editor.show_skipped = Some(true);
    assert!(!editor.animate_skipped(false, halfway + SETTINGS_DURATION, false));
    assert_eq!(editor.skipped_fraction(true, halfway + SETTINGS_DURATION), 1.0);
}

#[test]
fn classification_editing_survives_tab_switch_and_only_saves_valid_input() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    unsafe {
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let mut rect = RECT::default();
        GetClientRect(hwnd, &raw mut rect);
        let w = rect.right as f32 / scale;
        let owner = state.borrow();
        let appearance = owner
            .workspace
            .appearance()
            .unwrap_or((PanelTheme::System, Backdrop::Mica));
        let body = window_scene((w, rect.bottom as f32 / scale), appearance.1, Tab::Rules, owner.workspace.panels(),
            owner.store.settings().unwrap().get(KEY), &Editor::default(), false);
        drop(owner);
        let body = organizer_titlebar(body, w, false);
        assert!(
            body.text
                .iter()
                .any(|(_, text, _)| text == t("classification-enabled"))
        );
        assert!(!body.text.iter().any(|(_, text, _)| matches!(text.as_str(), "1" | "2")));
        for row in &body.rule_rows {
            let grip = row.grip();
            assert!(body.controls.iter().any(|control| {
                control.label == "Group 1"
                    && (control.bounds.top - grip.top).abs() < 0.01
                    && control.bounds.left > grip.right
                    && matches!(control.kind, ControlKind::RuleDisclosure { missing_target: false, enabled: true, .. })
            }));
        }
        assert!(body.controls.iter().any(|control| {
            Command::Add.is_control(&control.action)
                && matches!(control.kind, ControlKind::PrimaryButton)
        }));
        assert!(!body.controls.iter().any(|control| Command::Run.is_control(&control.action)));
        let templates = body
            .controls
            .iter()
            .find(|control| control.label == t("organizer-rule-templates"))
            .unwrap();
        assert!(matches!(templates.kind, ControlKind::Combo));
        let Action::Dropdown(options) = &templates.action else {
            panic!("Rule templates must open the template menu");
        };
        assert_eq!(options.len(), Template::ALL.len());
        for (option, template) in options.iter().zip(Template::ALL) {
            assert_eq!(option.0, template.label());
            assert!(
                matches!(option.1, Action::Classification(Command::AddTemplate(value)) if value == template)
            );
        }
        assert!(body.controls.iter().any(|control| {
            matches!(control.action, Action::Classification(Command::Toggle(0)))
                && control.is_toggle()
        }));
        let click = |command: Command| {
            let bounds = body
                .controls
                .iter()
                .find(|c| command.is_control(&c.action))
                .unwrap()
                .bounds;
            let x = ((bounds.left + bounds.right) * 0.5 * scale) as u16;
            let y = ((bounds.top + bounds.bottom) * 0.5 * scale) as u16;
            let point = (u32::from(x) | (u32::from(y) << 16)) as isize;
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        };
        let press = |input, key| {
            SendMessageW(input, WM_KEYDOWN, usize::from(key), 0);
            let mut message = MSG::default();
            assert_ne!(
                PeekMessageW(
                    &raw mut message,
                    hwnd,
                    CLASSIFICATION_KEY,
                    CLASSIFICATION_KEY,
                    PM_REMOVE
                ),
                0
            );
            DispatchMessageW(&raw const message);
        };
        click(Command::Add);
        let new_rule = GetDlgItem(hwnd, Field::Extensions.id());
        assert!(!new_rule.is_null());
        press(new_rule, VK_ESCAPE);
        assert!(GetDlgItem(hwnd, Field::Extensions.id()).is_null());
        click(Command::Toggle(0));
        assert!(!load(&state.borrow()).unwrap().rules[0].enabled);
        click(Command::Edit(0));
        let extensions = GetDlgItem(hwnd, Field::Extensions.id());
        let keyword = GetDlgItem(hwnd, Field::Keyword.id());
        assert!(!extensions.is_null());
        assert!(!keyword.is_null());
        assert_eq!(GetParent(extensions), hwnd);
        assert_eq!(
            GetWindowLongW(extensions, GWL_STYLE) as u32 & (WS_CHILD | WS_POPUP),
            WS_CHILD
        );
        assert_ne!(GetWindowLongW(extensions, GWL_STYLE) as u32 & WS_VISIBLE, 0);
        assert_ne!(IsWindowEnabled(hwnd), 0);

        assert_rule_input_drag(hwnd, extensions);
        SetWindowTextW(extensions, windows_sys::w!("draft"));
        SendMessageW(hwnd, host::SELECT_TAB, Tab::Organize as usize, 0);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_ne!(IsWindow(extensions), 0, "page changes preserve the draft");
        assert_eq!(IsWindowVisible(extensions), 0, "inputs stay hidden on other pages");
        SendMessageW(hwnd, host::SELECT_TAB, Tab::Rules as usize, 0);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(GetDlgItem(hwnd, Field::Extensions.id()), extensions);
        let mut retained = [0u16; 32];
        let length = GetWindowTextW(extensions, retained.as_mut_ptr(), retained.len() as i32);
        assert_eq!(String::from_utf16_lossy(&retained[..length as usize]), "draft");
        SetWindowTextW(extensions, windows_sys::w!(""));
        press(extensions, VK_RETURN);
        assert_ne!(
            IsWindow(extensions),
            0,
            "invalid input keeps the editor open"
        );
        assert_eq!(load(&state.borrow()).unwrap().rules[0].extensions, ["pdf"]);

        SetWindowTextW(extensions, windows_sys::w!("docx，txt"));
        SetWindowTextW(keyword, windows_sys::w!("报告"));
        press(keyword, VK_RETURN);
        assert_eq!(IsWindow(extensions), 0);
        let saved = load(&state.borrow()).unwrap();
        assert_eq!(saved.rules[0].extensions, ["docx", "txt"]);
        assert_eq!(saved.rules[0].name_contains.as_deref(), Some("报告"));
        assert!(!saved.rules[0].enabled);

        // Reopen through the same list entry, then cancel without writing.
        SendMessageW(hwnd, host::SELECT_TAB, Tab::Rules as usize, 0);
        click(Command::Edit(0));
        let extensions = GetDlgItem(hwnd, Field::Extensions.id());
        assert!(!extensions.is_null());
        SetWindowTextW(extensions, windows_sys::w!("zip"));
        let mut changed = load(&state.borrow()).unwrap();
        changed.enabled = true;
        save(&state.borrow(), &changed).unwrap();
        press(extensions, VK_RETURN);
        assert_ne!(
            IsWindow(extensions),
            0,
            "a conflicting change keeps the draft open"
        );
        press(extensions, VK_ESCAPE);
        assert_eq!(IsWindow(extensions), 0);
        assert_eq!(
            load(&state.borrow()).unwrap().rules[0].extensions,
            ["docx", "txt"]
        );
        assert!(load(&state.borrow()).unwrap().enabled);

        SendMessageW(hwnd, host::SELECT_TAB, Tab::Rules as usize, 0);
        click(Command::Edit(1));
        let extensions = GetDlgItem(hwnd, Field::Extensions.id());
        let keyword = GetDlgItem(hwnd, Field::Keyword.id());
        assert!(!extensions.is_null());
        assert!(!keyword.is_null());
        assert_eq!(load(&state.borrow()).unwrap().rules.len(), 2);
        SetWindowTextW(extensions, windows_sys::w!(""));
        press(keyword, VK_TAB);
        SendMessageW(hwnd, WM_KEYDOWN, VK_SPACE as usize, 0);
        SetWindowTextW(keyword, windows_sys::w!("["));
        press(keyword, VK_RETURN);
        assert_ne!(
            IsWindow(keyword),
            0,
            "invalid regular expressions keep the draft open"
        );
        assert_eq!(load(&state.borrow()).unwrap().rules.len(), 2);
        SetWindowTextW(keyword, windows_sys::w!("^(报告|合同)[0-9]+$"));
        press(keyword, VK_RETURN);
        let saved = load(&state.borrow()).unwrap();
        assert_eq!(saved.rules.len(), 2);
        assert_eq!(
            saved.rules[1].name_regex.as_deref(),
            Some("^(报告|合同)[0-9]+$")
        );
        assert!(saved.rules[1].name_contains.is_none());
        assert_eq!(IsWindow(extensions), 0);
        SendMessageW(hwnd, host::SELECT_TAB, Tab::Rules as usize, 0);
        SendMessageW(hwnd, host::SELECT_TAB, Tab::Organize as usize, 0);
        assert_eq!(SendMessageW(hwnd, host::INSPECT_TAB, 1, 0), 1);
        assert_ne!(
            IsWindowEnabled(hwnd),
            0,
            "disconnected status stays in the organize tab"
        );
        assert_eq!(load(&state.borrow()).unwrap().rules.len(), 2);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn clicking_delete_requires_confirmation_and_footer_undo_restores_the_rule() {
    use std::cell::Cell;
    use std::ptr::null_mut;
    use std::time::Duration;

    thread_local! {
        static DELETE_ANSWER: Cell<(HWND, i32)> = const { Cell::new((null_mut(), 0)) };
        static CAPTION_ICON: Cell<bool> = const { Cell::new(false) };
    }

    unsafe extern "system" fn answer_dialog(_: HWND, _: u32, timer: usize, _: u32) {
        let (owner, answer) = DELETE_ANSWER.with(Cell::get);
        let popup = unsafe { GetLastActivePopup(owner) };
        if popup != owner && !unsafe { GetDlgItem(popup, answer) }.is_null() {
            unsafe {
                let has_icon = SendMessageW(popup, WM_GETICON, ICON_SMALL as usize, 0) != 0;
                let allows_icon = GetWindowLongW(popup, GWL_EXSTYLE) as u32 & WS_EX_DLGMODALFRAME == 0;
                CAPTION_ICON.with(|slot| slot.set(has_icon && allows_icon));
                KillTimer(null_mut(), timer);
                PostMessageW(popup, WM_COMMAND, answer as usize, 0);
            }
            DELETE_ANSWER.with(|slot| slot.set((owner, 0)));
        }
    }

    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let original = encode(&load(&state.borrow()).unwrap()).unwrap();
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    let mut bounds = RECT::default();
    assert_ne!(unsafe { GetClientRect(hwnd, &raw mut bounds) }, 0);
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    let (width, height) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
    let mut scene = {
        let owner = state.borrow();
        window_scene(
            (width, height), Backdrop::Mica, Tab::Rules, owner.workspace.panels(),
            owner.store.settings().unwrap().get(KEY), &Editor::default(), false,
        )
    };
    scene = organizer_titlebar(scene, width, false);
    scene.scroll_to(width, height, &mut 0.0);
    let actions = &scene.controls[scene.rule_rows[0].controls.clone()];
    let delete = actions.iter().find(|control| Command::Delete(0).is_control(&control.action)).unwrap();
    assert!(matches!(delete.kind, ControlKind::IconButton(luciddesk_ui::control_style::DELETE)));
    assert!(actions.iter().all(|control| !matches!(control.action, Action::Dropdown(_))));
    let x = ((delete.bounds.left + delete.bounds.right) * 0.5 * scale).round() as u16;
    let y = ((delete.bounds.top + delete.bounds.bottom) * 0.5 * scale).round() as u16;
    let click = |x: u16, y: u16| {
        let point = (u32::from(x) | (u32::from(y) << 16)) as isize;
        unsafe {
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        }
    };
    let answer = |answer| {
        click(x, y);
        assert_eq!(encode(&load(&state.borrow()).unwrap()).unwrap(), original);
        DELETE_ANSWER.with(|slot| slot.set((hwnd, answer)));
        CAPTION_ICON.with(|slot| slot.set(false));
        let timer = unsafe { SetTimer(null_mut(), 0, 20, Some(answer_dialog)) };
        assert_ne!(timer, 0);
        let deadline = Instant::now() + Duration::from_secs(3);
        while DELETE_ANSWER.with(Cell::get).1 != 0 && Instant::now() < deadline {
            let mut message = MSG::default();
            if unsafe { PeekMessageW(&raw mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                unsafe { DispatchMessageW(&raw const message); }
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        unsafe { KillTimer(null_mut(), timer); }
        assert_eq!(DELETE_ANSWER.with(Cell::get).1, 0, "the organizer must open a confirmation dialog");
        assert!(CAPTION_ICON.with(Cell::get), "the confirmation must show the app's caption icon");
    };
    answer(IDCANCEL);
    assert_eq!(encode(&load(&state.borrow()).unwrap()).unwrap(), original);
    answer(IDOK);
    unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(SendMessageW(hwnd, host::HAS_CONTROL_FOCUS, 0, 0), 0);
        SendMessageW(hwnd, WM_KEYDOWN, VK_RETURN.into(), 1 << 30);
    }
    let saved = load(&state.borrow()).unwrap();
    assert_eq!(saved.rules.len(), 1);
    assert_eq!(saved.rules[0].extensions, ["png"]);
    let undo_x = ((width - SIDE_MARGIN - Tokens::CONTROL_HEIGHT) * scale).round() as u16;
    let undo_y = ((height - Tokens::INSET - Tokens::CONTROL_HEIGHT * 0.5) * scale).round() as u16;
    click(undo_x, undo_y);
    assert_eq!(encode(&load(&state.borrow()).unwrap()).unwrap(), original);
    unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
}

#[test]
fn delete_undo_restores_order_and_rejects_concurrent_rule_changes() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let mut editor = Editor::default();
    let hwnd = std::ptr::null_mut();
    let original = encode(&load(&state.borrow()).unwrap()).unwrap();
    let render = |editor: &Editor| {
        let owner = state.borrow();
        organizer_titlebar(window_scene((780.0, 560.0), Backdrop::Mica, Tab::Rules,
            owner.workspace.panels(), owner.store.settings().unwrap().get(KEY), editor, false), 780.0, false)
    };
    let list_top = render(&editor).rule_rows[0].bounds.top;
    editor.execute(&state, hwnd, Command::Delete(0));
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(load(&state.borrow()).unwrap().rules[0].extensions, ["png"]);
    let mut scene = render(&editor);
    assert_eq!(scene.rule_rows[0].bounds.top, list_top);
    let mut offset = f32::MAX;
    scene.scroll_to(780.0, 560.0, &mut offset);
    let undo = scene.controls.iter().find(|control| Command::UndoDelete.is_control(&control.action)).unwrap();
    let (status, text) = scene.footer_status.as_ref().unwrap();
    assert_eq!(text, t("classification-deleted"));
    assert!(undo.enabled && scene.fixed_control(undo));
    assert!(status.top >= scene.viewport.unwrap().bottom && status.right < undo.bounds.left);
    assert_eq!(status.top, undo.bounds.top);
    editor.execute(&state, hwnd, Command::UndoDelete);
    assert!(editor.error.is_none());
    assert_eq!(encode(&load(&state.borrow()).unwrap()).unwrap(), original);
    assert!(editor.deleted.is_none());
    assert!(render(&editor).footer_status.is_none());
    editor.execute(&state, hwnd, Command::Delete(1));
    let mut changed = load(&state.borrow()).unwrap();
    changed.rules[0].extensions = vec!["docx".into()];
    save(&state.borrow(), &changed).unwrap();
    editor.execute(&state, hwnd, Command::UndoDelete);
    assert!(editor.error.is_some());
    assert_eq!(encode(&load(&state.borrow()).unwrap()).unwrap(), encode(&changed).unwrap());
}

#[test]
fn consecutive_deletions_show_a_count_and_undo_as_one_batch() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let mut config = load(&state.borrow()).unwrap();
    for extension in ["zip", "jpg", "txt"] {
        let mut rule = config.rules[0].clone();
        rule.extensions = vec![extension.into()];
        config.rules.push(rule);
    }
    save(&state.borrow(), &config).unwrap();
    let original = encode(&config).unwrap();
    let mut editor = Editor::default();
    let hwnd = std::ptr::null_mut();
    for index in [3, 0, 1] {
        editor.execute(&state, hwnd, Command::Delete(index));
        assert!(editor.error.is_none());
    }
    let remaining = load(&state.borrow()).unwrap().rules;
    assert_eq!(remaining.iter().map(|rule| rule.extensions[0].as_str()).collect::<Vec<_>>(), ["png", "txt"]);
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            let owner = state.borrow();
            let scene = window_scene((480.0, 450.0), Backdrop::Mica, Tab::Rules, owner.workspace.panels(),
                owner.store.settings().unwrap().get(KEY), &editor, false);
            let (_, label) = scene.footer_status.unwrap();
            assert!(label.contains('3'), "{label}");
            let undo = scene.controls.iter().find(|control| Command::UndoDelete.is_control(&control.action)).unwrap();
            assert!(undo.enabled && matches!(undo.kind, ControlKind::PrimaryButton));
        });
    }
    editor.execute(&state, hwnd, Command::UndoDelete);
    assert!(editor.error.is_none() && editor.deleted.is_none());
    assert_eq!(encode(&load(&state.borrow()).unwrap()).unwrap(), original);

    editor.execute(&state, hwnd, Command::Delete(0));
    let mut changed = load(&state.borrow()).unwrap();
    changed.rules[0].extensions = vec!["webp".into()];
    save(&state.borrow(), &changed).unwrap();
    editor.execute(&state, hwnd, Command::Delete(2));
    assert_eq!(editor.deleted.as_ref().unwrap().rules.len(), 1);
    editor.execute(&state, hwnd, Command::UndoDelete);
    assert!(editor.error.is_none());
    assert_eq!(encode(&load(&state.borrow()).unwrap()).unwrap(), encode(&changed).unwrap());
}

#[test]
fn rule_presence_shrinks_and_regrows_the_original_slot() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let owner = state.borrow();
    let mut rules = load(&owner).unwrap().rules;
    rules.push(rules[0].clone());
    rules.push(rules[1].clone());
    let render = |rules: &[ClassificationRule], editor: &Editor, presence| {
        let mut scene = Scene::empty(Backdrop::Mica, SIDE_MARGIN, TITLE_HEIGHT);
        table::draw(&mut scene, Rect::from_xywh(SIDE_MARGIN, 0.0, 748.0, 0.0),
            owner.workspace.panels(), rules, editor, presence);
        scene
    };
    let mut editor = Editor::default();
    let before = render(&rules, &editor, None);
    let slot = before.rule_rows[1].bounds;
    let mut remaining = rules.clone();
    editor.deleted = Some(DeletedRules { rules: [(1, remaining.remove(1))].into(), after: String::new() });
    let now = Instant::now();
    let leaving = RulePresence { rows: RulePresenceRows::Leaving { index: 1, original: 1, details: 0.0 },
        expected: String::new(), motion: Motion::settled(0.0, now) };
    let removing = render(&remaining, &editor, Some((&leaving, 0.5)));
    let entering = RulePresence { rows: RulePresenceRows::Restoring { indices: vec![1, 3], partial: None },
        expected: String::new(), motion: Motion::settled(1.0, now) };
    let restoring = render(&rules, &editor, Some((&entering, 0.5)));
    assert_eq!(removing.rule_rows.len(), 3);
    assert_eq!(restoring.rule_rows.len(), 4);
    assert_eq!(restoring.rule_transitions.len(), 2);
    assert_eq!(removing.rule_rows[0].bounds.top, before.rule_rows[0].bounds.top);
    assert_eq!(restoring.rule_rows[1].bounds.top, slot.top);
    assert_eq!(removing.rule_rows[1].bounds.top, restoring.rule_rows[2].bounds.top);
    assert_eq!(restoring.rule_rows[2].bounds.top, slot.top + slot.height() * 0.5);

    let painter = Painter::new().unwrap();
    let device = GpuDevice::new_warp().unwrap();
    let target = canvas::Offscreen::new(&device, 780, 560).unwrap();
    for mut scene in [removing, restoring] {
        for row in &scene.rule_transitions {
            assert_eq!(row.row.bounds.height(), slot.height() * 0.5);
            assert!(scene.controls[row.row.controls.clone()].iter().all(|control| !control.enabled));
        }
        scene = organizer_titlebar(scene, 780.0, false);
        scene.scroll_to(780.0, 560.0, &mut 0.0);
        painter.paint(&target.target, &scene, 780.0, 560.0, 1.0, true, false, None, None, &HashMap::new()).unwrap();
    }
}

#[test]
fn rule_input_outline_follows_native_focus_even_after_mouse_press() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    crate::pane::test_support::wait_until_revealed(hwnd);
    let mut page = PageController::default();
    let appearance = (PanelTheme::Dark, Backdrop::Mica);
    page.invoke(&state, hwnd, appearance, Command::Edit(0), &mut None, &mut None);
    let mut body = scene(940.0, 740.0, 16, false, appearance, luciddesk_core::PaneOptions::default());
    let config = load(&state.borrow()).unwrap();
    page.draw(&mut body, 940.0, state.borrow().workspace.panels(), Ok(&config));
    let index = |field| body.controls.iter().position(|c| Command::Input(field).is_control(&c.action)).unwrap();
    let mut focused = || page.sync_inputs(16, &body, 1.0, true, None);
    assert_eq!(focused(), Some(index(Field::Extensions)));
    let keyword = index(Field::Keyword);
    let bounds = body.controls[keyword].bounds;
    let point = POINT { x: bounds.left as i32 + 16, y: bounds.top.midpoint(bounds.bottom) as i32 };
    assert!(Field::Keyword.press(hwnd, point, 1));
    unsafe { SendMessageW(GetDlgItem(hwnd, Field::Keyword.id()), WM_LBUTTONUP, 0, 0); }
    assert_eq!(focused(), Some(keyword));
    unsafe { SetFocus(hwnd); }
    assert_eq!(focused(), None);
    drop(page);
    unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
}

#[test]
fn rule_page_enter_tracks_native_fields_and_only_restarts_on_navigation() {
    use std::time::Duration;
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let window = windows_window::Window::new("Rule page motion").create().unwrap();
    let hwnd = window.hwnd().cast();
    let mut editor = Editor::default();
    let mut motion = motions::InterfaceMotion::default();
    let start = Instant::now();
    let mut frame = |editor: &mut Editor, ms, enabled| {
        let mut body = scene(940.0, 740.0, 16, false, (PanelTheme::Dark, Backdrop::Mica), luciddesk_core::PaneOptions::default());
        let config = load(&state.borrow()).unwrap();
        settings_entry(&mut body, 940.0, state.borrow().workspace.panels(), None, Ok(&config), editor);
        let (frame, _) = motion.frame(&body, motions::MotionInput {
            owner: hwnd, hover: None, pressed: None, scrollbar: None,
            now: start + Duration::from_millis(ms), enabled,
        });
        editor.sync(&body, 1.5, true, frame.page_enter);
        frame.page_enter
    };
    let read_input = |field: Field| unsafe {
        let input = GetDlgItem(hwnd, field.id());
        let mut rect = RECT::default();
        assert_ne!(GetWindowRect(input, &raw mut rect), 0);
        let (mut alpha, mut flags) = (0, 0);
        assert_ne!(GetLayeredWindowAttributes(input, std::ptr::null_mut(), &raw mut alpha, &raw mut flags), 0);
        assert_eq!(flags & (LWA_COLORKEY | LWA_ALPHA), LWA_COLORKEY | LWA_ALPHA);
        (rect.top, alpha)
    };

    assert!(frame(&mut editor, 0, true).is_none());
    editor.execute(&state, hwnd, Command::Edit(0));
    let (dy, opacity) = frame(&mut editor, 100, true).unwrap();
    let fields = [Field::Extensions, Field::Keyword];
    let initial = fields.map(read_input);
    editor.execute(&state, hwnd, Command::DraftRegex);
    let (next_dy, next_opacity) = frame(&mut editor, 150, true).unwrap();
    assert!(next_dy < dy && next_opacity > opacity);
    assert!(frame(&mut editor, 350, true).is_none());
    for ((top, alpha), (end, final_alpha)) in initial.into_iter().zip(fields.map(read_input)) {
        assert_eq!(top - end, (dy * 1.5).round() as i32);
        assert_eq!(alpha, (opacity * 255.0).round() as u8);
        assert_eq!(final_alpha, 255);
    }
    editor.execute(&state, hwnd, Command::Cancel);
    assert!(frame(&mut editor, 400, true).is_some());
    editor.execute(&state, hwnd, Command::Add);
    assert!(frame(&mut editor, 450, true).is_some());
    assert!(frame(&mut editor, 460, false).is_none());
    assert_eq!(read_input(Field::Extensions).1, 255);
    editor.execute(&state, hwnd, Command::Cancel);
    assert!(frame(&mut editor, 500, false).is_none());
}

#[test]
fn rule_inputs_leave_the_field_background_to_direct2d_across_theme_changes() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    let rule = load(&state.borrow()).unwrap().rules[0].clone();
    let mut inputs = Inputs::new(hwnd, &rule).unwrap();
    let mut body = scene(800.0, 560.0, 16, false, (PanelTheme::Light, Backdrop::Mica), luciddesk_core::PaneOptions::default());
    body.controls.clear();
    body.viewport = None;
    let fields = [Field::Extensions, Field::Keyword];
    for (i, field) in fields.into_iter().enumerate() {
        let rect = Rect::from_xywh(220.0, 80.0 + i as f32 * 64.0, 300.0, 32.0);
        body.button(rect, "", Action::Classification(Command::Input(field)), false);
    }
    for dark in [false, true, false] {
        inputs.sync(&body, 1.5, dark, None);
        for field in fields {
            unsafe {
                let input = GetDlgItem(hwnd, field.id());
                let (mut key, mut flags) = (0, 0);
                assert_ne!(GetLayeredWindowAttributes(input, &raw mut key, std::ptr::null_mut(), &raw mut flags), 0);
                assert_ne!(flags & LWA_COLORKEY, 0);
                assert_eq!(key, luciddesk_ui::native_edit::color_key(dark));
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                assert!(!dc.is_null());
                assert_ne!(SendMessageW(hwnd, WM_CTLCOLOREDIT, dc as usize, input as isize), 0);
                assert_eq!(GetBkColor(dc), key);
                assert_eq!(GetDCBrushColor(dc), key);
                assert_eq!(SetTextColor(dc, 0), icon::colorref(components::Palette::for_theme(dark).ink));
                DeleteDC(dc);
            }
        }
    }
    drop(inputs);
    unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
}

#[test]
fn partially_visible_native_input_uses_a_region_and_restores_full_text_area() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
    crate::pane::test_support::wait_until_revealed(hwnd);
    let rule = load(&state.borrow()).unwrap().rules[0].clone();
    let mut inputs = Inputs::new(hwnd, &rule).unwrap();
    let mut body = scene(800.0, 560.0, 16, false, (PanelTheme::Light, Backdrop::Mica), Default::default());
    body.controls.clear();
    body.viewport = Some(Rect::from_xywh(200.0, 50.0, 400.0, 80.0));
    body.button(Rect::from_xywh(220.0, 25.0, 200.0, 40.0), "", Action::Classification(Command::Input(Field::Extensions)), false);
    inputs.sync(&body, 1.0, false, None);
    unsafe {
        let input = GetDlgItem(hwnd, Field::Extensions.id());
        assert_ne!(IsWindowVisible(input), 0);
        crate::pane::test_support::assert_editor_stable(input, || {
            inputs.sync(&body, 1.0, false, None);
        });
        let region = CreateRectRgn(0, 0, 0, 0);
        assert_ne!(GetWindowRgn(input, region), 0);
        let mut bounds = RECT::default();
        GetRgnBox(region, &raw mut bounds);
        assert!(bounds.top > 0 && bounds.bottom > bounds.top);
        body.controls[0].bounds = Rect::from_xywh(220.0, 60.0, 200.0, 40.0);
        inputs.sync(&body, 1.0, false, None);
        GetWindowRgn(input, region);
        GetRgnBox(region, &raw mut bounds);
        assert_eq!(bounds.top, 0);
        DeleteObject(region);
        drop(inputs);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn editor_missing_target_reveals_target_dropdown_and_input_supports_focus_sync_and_select_all() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    show_rules(&state).unwrap();
    let hwnd: HWND = state.borrow().organizer.as_ref().unwrap().hwnd().cast();

    let mut editor = Editor::default();
    editor.execute(&state, hwnd, Command::AddTemplate(Template::Documents));
    editor.execute(&state, hwnd, Command::Save);
    assert_eq!(editor.error.as_deref(), Some(t("classification-no-target")));
    assert!(matches!(editor.reveal[Tab::Rules as usize], Some(Command::Target(id)) if id.get() == 0));

    let body = {
        let owner = state.borrow();
        let settings = owner.store.settings().unwrap();
        window_scene(
            (780.0, 560.0), Backdrop::Mica, Tab::Rules, owner.workspace.panels(),
            settings.get(KEY), &editor, false,
        )
    };
    assert!(body.controls.iter().any(|control| Command::Target(PanelId::new(0)).is_control(&control.action)));
    assert!(body.text.iter().any(|(_, text, style)| text == luciddesk_ui::control_style::ERROR_BADGE && *style == 4));

    unsafe {
        let extensions = GetDlgItem(hwnd, Field::Extensions.id());
        let keyword = GetDlgItem(hwnd, Field::Keyword.id());
        assert!(!extensions.is_null() && !keyword.is_null());
        SetWindowTextW(keyword, windows_sys::w!("report-2026"));
        // Ctrl+A selects the entire text inside the native EDIT control.
        let mut selection_start = 0u32;
        let mut selection_end = 0u32;
        SendMessageW(keyword, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, 0);
        SendMessageW(keyword, windows_sys::Win32::UI::Controls::EM_GETSEL,
            (&raw mut selection_start) as usize, (&raw mut selection_end) as isize);
        assert_eq!((selection_start, selection_end), (0, 0));

        // Focusing the keyword input posts INPUT_FOCUS to keep Organizer's painted focus ring aligned.
        SendMessageW(keyword, WM_SETFOCUS, 0, 0);
        let mut msg = MSG::default();
        assert_ne!(
            PeekMessageW(&raw mut msg, hwnd, host::INPUT_FOCUS, host::INPUT_FOCUS, PM_REMOVE),
            0
        );
        assert_eq!(msg.lParam, keyword as isize);
        drop(editor);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn skipped_only_preview_defaults_collapsed_and_rule_table_shows_condition_summary() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let mut config = load(&state.borrow()).unwrap();
    config.rules[0].item_type = Some(ClassificationItemType::File);
    config.rules[0].extensions = vec!["pdf".into(), "docx".into()];
    config.rules[0].name_contains = Some("报告".into());
    config.rules[1].enabled = false;
    config.rules[1].extensions = vec!["png".into()];
    config.rules[1].name_regex = Some("^shot-[0-9]+$".into());
    save(&state.borrow(), &config).unwrap();

    // 1. Skip-only preview (0 moves) defaults to collapsed until toggled.
    let skip_only = hybrid::OrganizePreview::fixture(
        vec![hybrid::PreviewEntry::Skip {
            identity: ShellIdentity::from_path("Loose.tmp"),
            item_name: "Loose.tmp".into(),
            reason: hybrid::SkipReason::NoMatch,
        }],
        None,
    );
    let mut editor = Editor {
        preview: Some(skip_only),
        ..Editor::default()
    };
    let closed = window_scene((780.0, 620.0), Backdrop::Mica, Tab::Organize, &[], None, &editor, false);
    let skipped_toggle = closed
        .controls
        .iter()
        .find(|control| Command::ToggleSkipped.is_control(&control.action))
        .unwrap();
    assert!(!skipped_toggle.selected);
    assert!(!closed.text.iter().any(|(_, text, _)| text == "Loose.tmp"));
    editor.execute(&state, std::ptr::null_mut(), Command::ToggleSkipped);
    let opened = window_scene((780.0, 620.0), Backdrop::Mica, Tab::Organize, &[], None, &editor, false);
    assert!(opened.text.iter().any(|(_, text, _)| text == "Loose.tmp"));

    // 2. Wide rule table shows the Conditions column, compact summary, and disabled flag.
    let (panels, settings) = {
        let owner = state.borrow();
        (owner.workspace.panels().to_vec(), owner.store.settings().unwrap())
    };
    let wide = window_scene(
        (780.0, 620.0),
        Backdrop::Mica,
        Tab::Rules,
        &panels,
        settings.get(KEY),
        &Editor::default(),
        false,
    );
    assert!(wide.text.iter().any(|(_, text, style)| text == t("classification-conditions") && *style == 8));
    let expected_first = format!("{} · pdf, docx · 报告", t("classification-item-type-file"));
    assert!(wide.text.iter().any(|(_, text, style)| text == &expected_first && *style == 0));
    assert!(wide.text.iter().any(|(_, text, style)| text == "png · /^shot-[0-9]+$/" && *style == 0));
    let first_disclosure = wide
        .controls
        .iter()
        .find(|control| Command::ToggleDetails(0).is_control(&control.action))
        .unwrap();
    let second_disclosure = wide
        .controls
        .iter()
        .find(|control| Command::ToggleDetails(1).is_control(&control.action))
        .unwrap();
    assert!(matches!(
        first_disclosure.kind,
        ControlKind::RuleDisclosure { missing_target: false, enabled: true, summary_width } if summary_width > 0.0
    ));
    assert!(matches!(
        second_disclosure.kind,
        ControlKind::RuleDisclosure { missing_target: false, enabled: false, summary_width } if summary_width > 0.0
    ));

    // 3. Narrow rule table omits the separate column header and stacks the summary under the group name.
    let narrow = window_scene(
        (480.0, 380.0),
        Backdrop::Mica,
        Tab::Rules,
        &panels,
        settings.get(KEY),
        &Editor::default(),
        false,
    );
    assert!(!narrow.text.iter().any(|(_, text, _)| text == t("classification-conditions")));
    assert!(narrow.text.iter().any(|(_, text, style)| text == &expected_first && *style == 0));
    let narrow_first = narrow
        .controls
        .iter()
        .find(|control| Command::ToggleDetails(0).is_control(&control.action))
        .unwrap();
    assert!(matches!(
        narrow_first.kind,
        ControlKind::RuleDisclosure { summary_width, .. } if summary_width == 0.0
    ));
}

#[test]
fn settings_classification_page_renders_dual_line_rules_templates_and_inline_editor() {
    let _sta = crate::pane::test_support::apartment();
    let (_directory, state) = test_state();
    let panels = state.borrow().workspace.panels().to_vec();
    let empty = Classification { enabled: true, rules: Vec::new() };
    let populated = Classification {
        enabled: true,
        rules: vec![
            ClassificationRule {
                target_panel: 1,
                enabled: true,
                item_type: Some(ClassificationItemType::File),
                extensions: vec!["pdf".into(), "docx".into()],
                name_contains: None,
                name_regex: None,
            },
            ClassificationRule {
                target_panel: 99,
                enabled: false,
                item_type: None,
                extensions: vec!["png".into()],
                name_contains: None,
                name_regex: None,
            },
        ],
    };

    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            // Empty state with panels renders the 7-template quick-start grid.
            let mut empty_body = scene(800.0, 620.0, 16, false, (PanelTheme::Dark, Backdrop::Mica), Default::default());
            settings_entry(&mut empty_body, 800.0, &panels, None, Ok(&empty), &Editor::default());
            let tiles: Vec<_> = empty_body.controls.iter()
                .filter(|c| matches!(c.action, Action::Classification(Command::AddTemplate(_))))
                .collect();
            assert_eq!(tiles.len(), Template::ALL.len());

            // Populated state renders dual-line RuleRows with centered grips and inline Toggle/Edit/Delete.
            let mut body = scene(940.0, 640.0, 16, false, (PanelTheme::Dark, Backdrop::Mica), Default::default());
            settings_entry(&mut body, 940.0, &panels, None, Ok(&populated), &Editor::default());
            assert_eq!(body.rule_rows.len(), 2);
            assert!(body.controls.iter().any(|c| matches!(c.action, Action::OpenOrganizer) && matches!(c.kind, ControlKind::PrimaryButton)));
            assert!(body.controls.iter().any(|c| matches!(c.action, Action::Classification(Command::Toggle(0))) && c.selected));
            assert!(body.controls.iter().any(|c| matches!(c.action, Action::Classification(Command::Edit(0)))));
            assert!(body.controls.iter().any(|c| matches!(c.action, Action::Classification(Command::Delete(0)))));
            assert!(body.text.iter().any(|(_, text, style)| text == t("classification-missing") && *style == Tokens::STATUS_ERROR));
            for pair in body.cards.windows(2) {
                assert!(pair[0].bottom <= pair[1].top, "classification cards overlap in locale={locale}");
            }

            if locale == 0 {
                let mut full = with_titlebar(body, 940.0, false);
                full.scroll_to(940.0, 640.0, &mut 0.0);
                let painter = Painter::new().unwrap();
                let device = GpuDevice::new_warp().unwrap();
                for dark in [false, true] {
                    let bitmap = super::super::super::canvas::Offscreen::new(&device, 940, 640).unwrap();
                    painter.paint(&bitmap.target, &full, 940.0, 640.0, 1.0, dark,
                        false, None, None, &Default::default()).unwrap();
                    assert!(bitmap.pixels().unwrap().chunks_exact(4).all(|pixel| pixel[3] == 255));
                }
            }
        });
    }
}
