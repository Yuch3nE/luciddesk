use super::*;
use crate::pane::tests::test_state;

#[test]
fn sorting_during_a_gesture_only_persists_committed_appearance() {
    let _sta = crate::pane::test_support::apartment();
    let mut app = test_state();
    let id = PanelId::new(1);
    for (at, item) in app.workspace.desktop_items_mut().iter_mut().enumerate() {
        item.set_display_name(["Z", "B", "A"][at]);
        item.set_placement(DesktopPlacement::Pane { pane_id: id, position: GridPosition::new(at as u32, 0) });
    }
    let original = app.workspace.pane_options();
    let material = luciddesk_core::Backdrop::Acrylic.with_strength(12);
    app.workspace.set_appearance(luciddesk_core::PanelTheme::Dark, material);
    app.store.save_workspace(&app.workspace).unwrap();
    let state = Rc::new(RefCell::new(app));
    create_view(&state, id).unwrap();
    let mut app = state.borrow_mut();
    let rev = app.store.change_count();
    sorting::request(&mut app, id, 1).unwrap();
    let preview = material.with_strength(72);
    preview_grid(&mut app, 150.0);
    preview_radius(&mut app, 3.0);
    preview_material(&mut app, preview);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while app.store.change_count() == rev && std::time::Instant::now() < until {
        sorting::poll(&mut app);
        std::thread::yield_now();
    }
    assert_ne!(app.store.change_count(), rev, "sort did not commit");
    let saved = app.store.load_workspace().unwrap();
    assert_eq!(saved.pane_options(), original);
    assert_eq!(saved.appearance_or_default().1, material);
    assert_eq!(saved.panel(id).unwrap().backdrop(), material);
    assert_eq!(app.workspace.pane_options(), original);
    {
        let view = app.views[0].model.borrow();
        assert_eq!(view.options.grid_scale, 150.0);
        assert_eq!(view.options.corner_radius, 3.0);
        assert_eq!(view.backdrop, preview);
    }

    let rev = app.store.change_count();
    preview_grid(&mut app, original.grid_scale);
    preview_radius(&mut app, original.corner_radius);
    preview_material(&mut app, material);
    commit_grid(&mut app, original.grid_scale).unwrap();
    commit_radius(&mut app, original.corner_radius).unwrap();
    commit_material(&mut app, material).unwrap();
    assert_eq!(app.store.change_count(), rev, "returning to the start should not save");
    assert_eq!(app.views[0].model.borrow().options, original);
    assert_eq!(app.views[0].model.borrow().backdrop, material);
}

#[test]
fn finishing_one_gesture_merges_only_its_field_into_the_latest_settings() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(test_state()));
    create_view(&state, PanelId::new(1)).unwrap();
    let original = state.borrow().workspace.pane_options();
    preview_grid(&mut state.borrow_mut(), 150.0);
    preview_radius(&mut state.borrow_mut(), 3.0);

    options(&state, OptionChange::ToggleBorder).unwrap();
    options(&state, OptionChange::CornerRadius(9.0)).unwrap();
    let mut app = state.borrow_mut();
    let updated = PaneOptions { border: !original.border, corner_radius: 9.0, ..original };
    assert_eq!(app.store.load_workspace().unwrap().pane_options(), updated);
    assert_eq!(
        app.views[0].model.borrow().options,
        PaneOptions { grid_scale: 150.0, corner_radius: 3.0, ..updated }
    );

    commit_grid(&mut app, original.grid_scale).unwrap();
    let expected = PaneOptions { grid_scale: 150.0, ..updated };
    assert_eq!(app.store.load_workspace().unwrap().pane_options(), expected);
    assert_eq!(app.views[0].model.borrow().options.corner_radius, 3.0);
    let rev = app.store.change_count();
    preview_radius(&mut app, original.corner_radius);
    commit_radius(&mut app, original.corner_radius).unwrap();
    assert_eq!(app.store.change_count(), rev);
    assert_eq!(app.workspace.pane_options(), expected);
    assert_eq!(app.views[0].model.borrow().options, expected);
}

#[test]
fn failed_gesture_saves_restore_the_committed_appearance_and_leave_no_preview() {
    let _sta = crate::pane::test_support::apartment();
    let mut app = test_state();
    let id = PanelId::new(1);
    let options = app.workspace.pane_options();
    let material = Backdrop::Acrylic.with_strength(12);
    app.workspace.set_appearance(PanelTheme::Dark, material);
    app.store.save_workspace(&app.workspace).unwrap();
    let state = Rc::new(RefCell::new(app));
    create_view(&state, id).unwrap();
    let mut app = state.borrow_mut();
    // Use the storage path itself to reject the write. SQLite integer IDs are signed.
    app.workspace.add_panel(Panel::new(PanelId::new(u64::MAX), "Invalid", RectDip::default())).unwrap();
    preview_grid(&mut app, 150.0);
    preview_radius(&mut app, 3.0);
    preview_material(&mut app, material.with_strength(72));
    assert!(commit_grid(&mut app, options.grid_scale).is_err());
    assert_eq!(app.views[0].model.borrow().options.corner_radius, 3.0);
    assert!(commit_radius(&mut app, options.corner_radius).is_err());
    assert!(commit_material(&mut app, material).is_err());

    assert!(app.preview.grid.is_none() && app.preview.radius.is_none() && app.preview.backdrop.is_none());
    assert_eq!(app.workspace.pane_options(), options);
    assert_eq!(app.workspace.panel(id).unwrap().backdrop(), material);
    assert_eq!(app.views[0].model.borrow().options, options);
    assert_eq!(app.views[0].model.borrow().backdrop, material);
    let saved = app.store.load_workspace().unwrap();
    assert_eq!(saved.pane_options(), options);
    assert_eq!(saved.appearance_or_default().1, material);
    assert_eq!(saved.panel(id).unwrap().backdrop(), material);
}
