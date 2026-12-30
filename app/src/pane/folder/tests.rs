use super::*;

#[test]
fn folder_icons_match_fixed_views_and_bound_preview_variants() {
    let mut model = crate::pane::tests::test_model("Icons");
    let edge = |model: &GroupModel, scale| folder_icon_edge(model, model.grid(400.0, 320.0), scale);
    assert_eq!(edge(&model, 1.0), 48);
    assert_eq!(edge(&model, 1.5), 72);
    let sizes = (50..=200).map(|percent| {
        model.options.grid_scale = percent as f32;
        edge(&model, 1.5)
    }).collect::<HashSet<_>>();
    assert_eq!(sizes, HashSet::from([64, 72, 96, 128, 192]));
    model.icon_display = luciddesk_core::IconDisplay {
        icon_only: true,
        size: luciddesk_core::IconSize::Medium,
    };
    assert_eq!(edge(&model, 1.5), 84);
    model.list_view = true;
    assert_eq!(edge(&model, 1.5), 30);
}

#[test]
fn disconnected_folder_worker_stops_loading_and_preserves_last_items() {
    let root = tempfile::tempdir().unwrap();
    let mut source = Source::start(root.path().into(), wake::Wake::default()).unwrap();
    let (sender, receiver) = mpsc::channel();
    source.updates = receiver;
    drop(sender);
    source.items = items_for(&super::super::tests::test_state(), PanelId::new(1));
    let count = source.items.len();
    assert!(source.poll_scan());
    assert!(!source.loading);
    assert!(source.status.is_some());
    assert_eq!(source.items.len(), count);
    let revision = source.content_revision;
    assert!(!source.poll_scan());
    assert_eq!(source.content_revision, revision);
}

#[test]
fn new_item_is_selected_after_scan_and_stale_navigation_is_ignored() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    let id = PanelId::new(1);
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    state.borrow_mut().workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
    ensure(&mut state.borrow_mut(), id).unwrap();
    create_view(&state, id).unwrap();
    let path = root.path().join("New folder");
    std::fs::create_dir(&path).unwrap();
    item_created(&mut state.borrow_mut(), id, path.clone());
    let deadline = Instant::now() + Duration::from_secs(10);
    let rename = loop {
        if let Some(rename) = poll(&mut state.borrow_mut()).into_iter().next() { break rename; }
        assert!(Instant::now() < deadline, "created item must arrive without a timer refresh");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(rename.0, id);
    assert_eq!(rename.1.file_system_path(), Some(path.as_path()));
    let model = state.borrow().views[0].model.clone();
    assert_eq!(model.borrow().selected_identities(), [rename.1]);
    item_created(&mut state.borrow_mut(), id, root.path().join("elsewhere").join("stale"));
    assert!(state.borrow().folders[&id].pending_rename.is_none());
    assert!(poll(&mut state.borrow_mut()).is_empty(), "rename must only be requested once");

}

#[test]
fn folder_type_follows_live_language_despite_cached_shell_name() {
    let mut details = ItemDetails { folder: true, kind: "文件夹".into(), ..Default::default() };
    for (locale, expected) in [
        (2, "Folder"), (0, "文件夹"), (1, "資料夾"), (3, "フォルダー"),
        (4, "폴더"), (5, "Ordner"), (6, "Папка"), (2, "Folder"),
    ] {
        crate::i18n::with_locale(locale, || assert_eq!(details.kind_text(), expected));
        assert_eq!(details.kind.as_ref(), "文件夹", "cached metadata must remain unchanged");
    }
    details.folder = false;
    details.kind = "Custom document type".into();
    crate::i18n::with_locale(2, || assert_eq!(details.kind_text(), "Custom document type"));
}

fn patch_item() -> Item {
    Item {
        identity: ShellIdentity::from_path(r"C:\test\image.png"),
        label: "image.png".into(),
        image: Some(Arc::new(assets::Pixels { width: 1, height: 1, data: vec![0; 4] })),
        details: ItemDetails {
            modified_time: Some(std::time::UNIX_EPOCH),
            size: Some(4),
            kind: "image".into(),
            ..Default::default()
        },
    }
}

#[test]
fn viewport_keeps_only_requested_pixels_and_reuses_them_from_the_shared_budget() {
    let root = tempfile::tempdir().unwrap();
    let mut app = super::super::tests::test_state();
    let ids = [PanelId::new(1), PanelId::new(2)];
    for id in ids {
        app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
        ensure(&mut app, id).unwrap();
    }
    assert!(Arc::ptr_eq(&app.folders[&ids[0]].cache, &app.folders[&ids[1]].cache));
    // Finish both initial scans before adding synthetic entries for this directory.
    for id in ids {
        app.folders[&id].updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    }

    let source = app.folders.get_mut(&ids[0]).unwrap();
    let mut first = patch_item();
    let mut second = patch_item();
    first.identity = ShellIdentity::from_path(root.path().join("first.png"));
    second.identity = ShellIdentity::from_path(root.path().join("second.png"));
    let first_pixels = Arc::downgrade(first.image.as_ref().unwrap());
    source.cache.lock().unwrap().insert(&first, 128);
    source.cache.lock().unwrap().insert(&second, 128);
    first.image = None;
    second.image = None;
    source.apply_scan(Ok(vec![first, second]));

    let view = |item: &Item, index| Some((128, HashMap::from([(item.identity.clone(), index)])));
    assert_eq!(source.set_viewport(view(&source.items[0], 0)), [0]);
    assert!(source.items[0].image.is_some() && source.items[1].image.is_none());
    assert_eq!(source.set_viewport(view(&source.items[1], 1)), [0, 1]);
    assert!(source.items[0].image.is_none() && source.items[1].image.is_some());
    assert_eq!(source.set_viewport(view(&source.items[0], 0)), [0, 1]);
    assert!(Arc::ptr_eq(source.items[0].image.as_ref().unwrap(), &first_pixels.upgrade().unwrap()));
    assert_eq!(source.set_viewport(None), [0]);
    assert!(source.items.iter().all(|item| item.image.is_none()));
    let state = Rc::new(RefCell::new(app));
    handle(&state, ids[0], Event::ClosePane).unwrap();
    assert!(first_pixels.upgrade().is_some(), "the other panel still shares this cache");
    handle(&state, ids[1], Event::ClosePane).unwrap();
    assert!(first_pixels.upgrade().is_none());
    let report = cache_report(&state.borrow());
    assert!(report.contains("files=0 variants=0 bytes=0") && report.contains("released=2"), "{report}");
}

#[test]
fn stationary_paints_skip_viewport_posts_and_same_count_reorders_post() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let mut initial = super::super::tests::test_model("Folder viewport posts");
    initial.folder = Some(PathBuf::from(r"C:\test"));
    initial.list_view = true;
    let mut second = patch_item();
    second.identity = ShellIdentity::from_path(r"C:\test\second.png");
    initial.replace_items(vec![patch_item(), second]);
    let model = Rc::new(RefCell::new(initial));
    let posts = Rc::new(Cell::new(0));
    let count = Rc::clone(&posts);
    let window = window::create(RectDip::from_bounds(40.0, 40.0, 400.0, 350.0), Rc::clone(&model), move |event| {
        if matches!(event, Event::FolderViewport) { count.set(count.get() + 1); }
        false
    }).unwrap();
    let hwnd = window.hwnd().cast();
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
    let paint = || unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        let mut msg = MSG::default();
        while PeekMessageW(&raw mut msg, hwnd, window::RUN_POSTED_ACTION, window::RUN_POSTED_ACTION, PM_REMOVE) != 0 {
            DispatchMessageW(&raw const msg);
        }
    };
    paint();
    paint();
    let initial_posts = posts.get();
    assert!(initial_posts > 0);
    model.borrow_mut().hovered_item = Some(0);
    for _ in 0..8 { paint(); }
    assert_eq!(posts.get(), initial_posts);

    let mut items = model.borrow().items.clone();
    items.reverse();
    model.borrow_mut().replace_items(items);
    paint();
    assert_eq!(posts.get(), initial_posts + 1);
    model.borrow_mut().scroll = 1;
    paint();
    assert_eq!(posts.get(), initial_posts + 2);
    model.borrow_mut().collapsed = true;
    paint();
    assert_eq!(posts.get(), initial_posts + 3);
}

#[test]
fn coalesced_viewport_post_syncs_again_when_scroll_returns_to_queued_key() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let mut initial = super::super::tests::test_model("Coalesced folder viewport");
    initial.folder = Some(PathBuf::from(r"C:\test"));
    initial.list_view = true;
    initial.replace_items((0..20).map(|row| Item {
        identity: ShellIdentity::from_path(format!(r"C:\test\{row}.png")),
        label: format!("Row {row}"),
        image: None,
        details: ItemDetails::default(),
    }).collect());
    let model = Rc::new(RefCell::new(initial));
    let dispatches = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&dispatches);
    let live_model = Rc::clone(&model);
    let window = window::create(RectDip::from_bounds(40.0, 40.0, 400.0, 350.0), Rc::clone(&model), move |event| {
        if matches!(event, Event::FolderViewport) {
            seen.borrow_mut().push(live_model.borrow().scroll);
        }
        false
    }).unwrap();
    let hwnd = window.hwnd().cast();
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
    let dispatch = || unsafe {
        let mut message = MSG::default();
        while PeekMessageW(&raw mut message, hwnd, window::RUN_POSTED_ACTION, window::RUN_POSTED_ACTION, PM_REMOVE) != 0 {
            DispatchMessageW(&raw const message);
        }
    };
    let paint = |scroll| {
        model.borrow_mut().scroll = scroll;
        unsafe { SendMessageW(hwnd, WM_PAINT, 0, 0); }
    };
    paint(0);
    dispatch();
    paint(0);
    dispatch();
    dispatches.borrow_mut().clear();

    paint(1);
    paint(2);
    assert!(dispatches.borrow().is_empty());
    dispatch();
    assert_eq!(*dispatches.borrow(), [2], "the coalesced callback must see K2");

    paint(1);
    dispatch();
    assert_eq!(*dispatches.borrow(), [2, 1], "returning to K1 must post a new sync");
}

#[test]
fn viewport_pixel_changes_invalidate_the_render_cache_once() {
    use windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP;
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    let mut source = Source::start(root.path().into(), Default::default()).unwrap();
    source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let first = patch_item();
    let mut second = patch_item();
    second.identity = ShellIdentity::from_path(root.path().join("second.png"));
    let items = vec![first, second];
    let demand = Some((128, items.iter().enumerate().map(|(i, item)| (item.identity.clone(), i)).collect()));
    source.apply_scan(Ok(items.clone()));
    source.viewport = demand.clone();

    let mut model = super::super::tests::test_model("Viewport image revision");
    model.folder = Some(root.path().into());
    model.replace_items(items.clone());
    let items_revision = model.items_revision;
    let image_revision = model.image_revision;
    let id = model.active_tab;
    let window = windows_window::Window::new("Viewport image revision")
        .size(400, 350).style(WS_POPUP).create().unwrap();
    let view = View { id, target: Rc::new(Cell::new(id)), window, model: Rc::new(RefCell::new(model)) };

    view.model.borrow_mut().merge_occluded = true;
    sync_viewport(&mut source, &view);
    {
        let model = view.model.borrow();
        assert!(model.items.iter().all(|item| item.image.is_none()));
        assert_eq!(model.items_revision, items_revision);
        assert_eq!(model.image_revision, image_revision + 1);
    }

    // The source can still have pixels to release after the view has cleared its own.
    source.items = items;
    source.viewport = demand;
    sync_viewport(&mut source, &view);
    assert!(source.items.iter().all(|item| item.image.is_none()));
    assert_eq!(view.model.borrow().image_revision, image_revision + 1);
}

#[test]
fn header_only_client_does_not_prefetch_first_row() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let root = tempfile::tempdir().unwrap();
    let mut source = Source::start(root.path().into(), Default::default()).unwrap();
    source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let item = patch_item();
    source.apply_scan(Ok(vec![item.clone()]));
    let mut model = super::super::tests::test_model("Header-only viewport");
    model.folder = Some(root.path().into());
    model.list_view = true;
    model.replace_items(vec![item]);
    let id = model.active_tab;
    let window = windows_window::Window::new("Header-only viewport")
        .size(400, super::super::layout::HEADER as i32)
        .style(WS_POPUP).ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).create().unwrap();
    unsafe { ShowWindow(window.hwnd().cast(), SW_SHOWNOACTIVATE); }
    let view = View { id, target: Rc::new(Cell::new(id)), window, model: Rc::new(RefCell::new(model)) };
    sync_viewport(&mut source, &view);
    assert!(source.viewport.is_none());
    assert!(!source.request.images_pending.load(std::sync::atomic::Ordering::Acquire));
}

#[test]
fn grid_loads_file_types_only_when_requested() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("example.txt"), b"fixture").unwrap();
    let mut app = super::super::tests::test_state();
    let id = PanelId::new(1);
    let panel = app.workspace.panel_mut(id).unwrap();
    panel.set_folder(Some(root.path().into()));
    panel.set_list_view(false);
    ensure(&mut app, id).unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while app.folders[&id].loading {
        poll(&mut app);
        assert!(Instant::now() < deadline, "folder snapshot did not arrive");
        std::thread::sleep(Duration::from_millis(5));
    }
    let source = &app.folders[&id];
    assert!(source.items[0].details.kind.is_empty());
    assert!(!source.types_requested.get());
    assert!(matches!(source.images.recv_timeout(Duration::from_millis(100)), Err(mpsc::RecvTimeoutError::Timeout)));

    app.workspace.panel_mut(id).unwrap().set_list_view(true);
    let revision = app.folders[&id].content_revision;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        poll(&mut app);
        let source = &app.folders[&id];
        if !source.items[0].details.kind.is_empty() {
            assert_ne!(source.content_revision, revision);
            assert!(source.items[0].image.is_none());
            break;
        }
        assert!(Instant::now() < deadline, "list view did not request types");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn reordered_types_do_not_replace_another_panes_items_or_hover() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let ids = [PanelId::new(1), PanelId::new(2)];
    let mut senders = Vec::new();
    for id in ids {
        state.borrow_mut().workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
        create_view(&state, id).unwrap();
        let mut state = state.borrow_mut();
        let source = state.folders.get_mut(&id).unwrap();
        source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        let (sender, receiver) = mpsc::channel();
        source.images = receiver;
        senders.push(sender);
    }
    let mut state = state.borrow_mut();
    let mut first = patch_item();
    first.details.kind = "A".into();
    let mut second = patch_item();
    second.identity = ShellIdentity::from_path(root.path().join("second.bmp"));
    second.details.kind = "B".into();
    let a = state.folders.get_mut(&ids[0]).unwrap();
    a.sort = (1, false);
    a.apply_scan(Ok(vec![first.clone(), second.clone()]));
    let b = state.folders.get_mut(&ids[1]).unwrap();
    b.apply_scan(Ok(vec![second.clone()]));
    b.viewport = Some((128, HashMap::from([(second.identity.clone(), 0)])));
    let generation = b.request.image_generation.load(std::sync::atomic::Ordering::Acquire);
    let revision = b.content_revision;
    for view in &state.views {
        refresh_view(&state, view, false);
        let mut model = view.model.borrow_mut();
        model.hovered_item = Some(0);
        model.select_item(0, false, false);
    }
    let model = state.views[1].model.clone();
    let items_revision = model.borrow().items_revision;

    first.details.kind = "Z".into();
    senders[0].send(Patch::Types(state.folders[&ids[0]].scan_generation,
        vec![(TypeKey::of(&first.identity), first.details.kind.clone())])).unwrap();
    second.details.kind = "Updated".into();
    second.image = Some(Arc::new(assets::Pixels { width: 1, height: 1, data: vec![255; 4] }));
    senders[1].send(Patch::Types(state.folders[&ids[1]].scan_generation,
        vec![(TypeKey::of(&second.identity), second.details.kind.clone())])).unwrap();
    senders[1].send(Patch::Images(generation, vec![second])).unwrap();
    poll(&mut state);

    assert_eq!(state.views[0].model.borrow().items[1].identity, first.identity);
    assert_eq!(state.views[0].model.borrow().selected, Some(1));
    let check_sibling = || {
        let model = model.borrow();
        assert_eq!(model.items_revision, items_revision);
        assert_eq!(model.hovered_item, Some(0));
        assert_eq!(model.selected, Some(0));
        assert_eq!(model.items[0].details.kind.as_ref(), "Updated");
        assert_eq!(model.items[0].image.as_ref().unwrap().data, [255; 4]);
    };
    check_sibling();
    assert_ne!(state.folders[&ids[1]].content_revision, revision);
    sort(&mut state, ids[0], 0).unwrap();
    check_sibling();
    let child = root.path().join("child");
    std::fs::create_dir(&child).unwrap();
    navigate(&mut state, ids[0], Navigation::Open(child)).unwrap();
    assert_eq!(state.views[0].model.borrow().folder_navigation, [true, true]);
    navigate(&mut state, ids[0], Navigation::Home).unwrap();
    assert_eq!(state.views[0].model.borrow().folder_navigation, [false, false]);
    refresh_view(&state, &state.views[1], true);
    check_sibling();

    // A thumbnail received alongside a no-op scan still reaches the model.
    let sibling = state.folders.get_mut(&ids[1]).unwrap();
    let (tx, rx) = mpsc::channel();
    sibling.updates = rx;
    let mut row = sibling.items[0].clone();
    row.details.kind = Arc::default();
    row.image = None;
    tx.send(Ok(Scan { items: vec![row.clone()], sort: sibling.sort })).unwrap();
    row.image = Some(Arc::new(assets::Pixels { width: 1, height: 1, data: vec![127; 4] }));
    senders[1].send(Patch::Images(generation, vec![row])).unwrap();
    poll(&mut state);
    let model = model.borrow();
    assert_eq!(model.items_revision, items_revision);
    assert_eq!(model.hovered_item, Some(0));
    assert_eq!(model.items[0].image.as_ref().unwrap().data, [127; 4]);
}

#[test]
fn offscreen_file_types_complete_type_sort_without_loading_pixels() {
    let root = tempfile::tempdir().unwrap();
    for name in ["z.txt", "b.bmp", "a.txt"] {
        std::fs::write(root.path().join(name), b"fixture").unwrap();
    }
    let mut app = super::super::tests::test_state();
    let id = PanelId::new(1);
    app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
    app.store.save_workspace(&app.workspace).unwrap();
    ensure(&mut app, id).unwrap();
    set_sort(&mut app, id, (1, false)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        poll(&mut app);
        let items = &app.folders[&id].items;
        if items.len() == 3 && items.iter().all(|item| !item.details.kind.is_empty()) {
            assert!(items.iter().all(|item| item.image.is_none()));
            assert_eq!(app.folders[&id].sort, (1, false));
            let mut expected = items.clone();
            sort_items(&mut expected, (1, false));
            assert!(items.iter().zip(expected).all(|(actual, expected)| actual.identity == expected.identity));
            break;
        }
        assert!(Instant::now() < deadline, "offscreen types did not arrive");
        std::thread::sleep(Duration::from_millis(5));
    }
    let source = app.folders.get_mut(&id).unwrap();
    let revision = source.content_revision;
    source.refresh();
    while !source.poll_scan() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(source.content_revision, revision);
    assert!(source.types_requested.get());
    std::fs::write(root.path().join("more.TXT"), b"fixture").unwrap();
    while source.items.len() != 4 {
        source.poll_scan();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(source.items.iter().all(|item| !item.details.kind.is_empty()));
    assert!(!sort_items(&mut source.items, source.sort));
}

#[test]
fn image_patch_preserves_allocation_and_skips_unchanged_pixels() {
    let mut item = patch_item();
    let original = item.image.clone().unwrap();
    assert!(!replace_image(&mut item, patch_item().image.unwrap()));
    assert!(Arc::ptr_eq(&original, item.image.as_ref().unwrap()));
    let mut changed = patch_item();
    changed.image = Some(Arc::new(assets::Pixels { width: 1, height: 1, data: vec![255; 4] }));
    assert!(replace_image(&mut item, changed.image.unwrap()));
    assert_eq!(item.image.as_ref().unwrap().data, vec![255; 4]);
    assert_eq!(item.details.kind.as_ref(), "image");
}

#[test]
fn image_patch_rejects_renamed_modified_replaced_and_changed_metadata() {
    for case in 0..5 {
        let mut item = patch_item();
        let original = item.image.clone().unwrap();
        let mut delayed = patch_item();
        delayed.details.kind = "stale".into();
        match case {
            0 => item.identity = ShellIdentity::from_path(r"C:\test\renamed.png"),
            1 => item.details.modified_time = Some(std::time::UNIX_EPOCH + Duration::from_secs(1)),
            2 => item.details.size = Some(8),
            3 => item.details.folder = true,
            _ => delayed.details.modified_time = None,
        }
        assert!(!same_revision(&item, &delayed), "case {case}");
        assert!(Arc::ptr_eq(&original, item.image.as_ref().unwrap()));
        assert_eq!(item.details.kind.as_ref(), "image");
    }
}

#[test]
fn stale_thumbnail_request_cannot_replace_pixels_for_a_new_viewport() {
    use std::sync::atomic::Ordering;

    let mut app = super::super::tests::test_state();
    let id = PanelId::new(1);
    let root = tempfile::tempdir().unwrap();
    app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
    ensure(&mut app, id).unwrap();
    let source = app.folders.get_mut(&id).unwrap();
    source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    source.apply_scan(Ok(vec![patch_item()]));
    let old = source.request.image_generation.load(Ordering::Acquire);
    source.viewport = Some((128, HashMap::from([(source.items[0].identity.clone(), 0)])));
    source.request.replace_images(128, Vec::new());
    let current = source.request.image_generation.load(Ordering::Acquire);

    let (sender, receiver) = mpsc::channel();
    source.images = receiver;
    let mut update = patch_item();
    update.image = Some(Arc::new(assets::Pixels { width: 1, height: 1, data: vec![255; 4] }));
    sender.send(Patch::Images(old, vec![update.clone()])).unwrap();
    poll(&mut app);
    assert_eq!(app.folders[&id].items[0].image.as_ref().unwrap().data, [0; 4]);
    sender.send(Patch::Images(current, vec![update])).unwrap();
    poll(&mut app);
    assert_eq!(app.folders[&id].items[0].image.as_ref().unwrap().data, [255; 4]);
}

#[test]
fn viewport_hints_survive_reordering_and_ignore_obsolete_type_results() {
    use std::sync::atomic::Ordering;
    let mut app = super::super::tests::test_state();
    let id = PanelId::new(1);
    let root = tempfile::tempdir().unwrap();
    app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
    ensure(&mut app, id).unwrap();
    let source = app.folders.get_mut(&id).unwrap();
    source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let requested = patch_item();
    let mut other = patch_item();
    other.identity = ShellIdentity::from_path(r"C:\test\other.png");
    other.label = "other.png".into();
    other.image = None;
    let mut empty = requested.clone();
    empty.image = None;
    source.apply_scan(Ok(vec![empty, other]));
    source.viewport = Some((128, HashMap::from([(requested.identity.clone(), 0)])));
    source.items.swap(0, 1);
    let generation = source.request.image_generation.load(Ordering::Acquire);
    let (sender, receiver) = mpsc::channel();
    source.images = receiver;
    sender.send(Patch::Types(source.scan_generation.wrapping_sub(1),
        vec![(TypeKey::of(&requested.identity), "stale".into())])).unwrap();
    sender.send(Patch::Images(generation, vec![requested])).unwrap();
    poll(&mut app);
    let source = app.folders.get_mut(&id).unwrap();
    assert!(source.items[0].image.is_none());
    assert!(source.items[1].image.is_some());
    assert!(source.items.iter().all(|row| row.details.kind.as_ref() == "image"));
    assert_eq!(source.set_viewport(None), [1]);
    assert!(source.items.iter().all(|row| row.image.is_none()));
    assert!(source.loaded_resolutions.is_empty());
}

#[test]
fn type_jobs_group_extensions_without_merging_folders_or_lossy_paths() {
    use std::os::windows::ffi::OsStringExt;
    let mut rows: Vec<_> = ["a.txt", "b.TXT", "no-extension", "trailing.", "folder.zip"]
        .into_iter()
        .map(|path| {
            let mut row = patch_item();
            row.identity = ShellIdentity::from_path(path);
            row.details.kind = Arc::default();
            row
        }).collect();
    rows[4].details.folder = true;
    for ch in [0xd800, 0xd801] {
        let mut row = rows[0].clone();
        row.identity = ShellIdentity::from_path(std::ffi::OsString::from_wide(&[97, 46, ch]));
        rows.push(row);
    }
    let mut jobs = TypeJobs::default();
    jobs.enqueue(&rows, false);
    assert_eq!(jobs.items.len(), 5);
    let types = HashMap::from([
        (TypeKey::of(&rows[0].identity), Arc::from("Text")),
        (TypeKey::of(&rows[4].identity), Arc::from("Archive")),
    ]);
    for (i, row) in rows.iter_mut().enumerate() {
        assert_eq!(apply_type(row, &types), i < 2);
    }
    assert!(Arc::ptr_eq(&rows[0].details.kind, &rows[1].details.kind));
    assert!(rows[4].details.kind.is_empty());
}

#[test]
fn rescan_discards_type_jobs_before_the_ui_applies_the_snapshot() {
    use std::sync::atomic::Ordering;
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("example.txt"), b"fixture").unwrap();
    let mut source = Source::start(root.path().into(), Default::default()).unwrap();
    let wait = |done: &mut dyn FnMut() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "folder scan did not progress");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&mut || source.poll_scan());
    let previous = source.scan_generation;
    let cache = Arc::clone(&source.cache);
    let held_cache = cache.lock().unwrap();
    source.refresh();
    // Hold the worker inside the scan while we queue a job for the old snapshot.
    wait(&mut || !source.request.rescan.load(Ordering::Acquire));
    source.request_types();
    assert_eq!(source.request.type_jobs.lock().unwrap().items.len(), 1);
    drop(held_cache);

    wait(&mut || source.request.type_jobs.lock().unwrap().scan_generation != previous);
    assert!(source.request.type_jobs.lock().unwrap().items.is_empty());
    source.query_types();
    assert!(source.types_queried.get());
    assert!(source.request.type_jobs.lock().unwrap().items.is_empty());
    assert!(matches!(source.images.recv_timeout(Duration::from_millis(100)), Err(mpsc::RecvTimeoutError::Timeout)));

    wait(&mut || source.poll_scan());
    source.request_types();
    assert!(!source.types_queried.get());
    let patch = source.images.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(patch, Patch::Types(scan, items) if scan == source.scan_generation && items.len() == 1));
}

#[test]
fn deactivation_discards_type_jobs_and_defers_new_requests() {
    let root = tempfile::tempdir().unwrap();
    let cache: images::SharedCache = Arc::default();
    let _hold_first_scan = cache.lock().unwrap();
    let mut source = Source::start_with(root.path().into(), Default::default(), Arc::clone(&cache), (0, false)).unwrap();
    source.loading = false;
    let mut item = patch_item();
    item.details.kind = Arc::default();
    source.items.push(item);
    source.request_types();
    assert_eq!(source.request.type_jobs.lock().unwrap().items.len(), 1);

    source.set_active(false);
    assert!(source.request.type_jobs.lock().unwrap().items.is_empty());
    source.query_types();
    assert!(source.request.type_jobs.lock().unwrap().items.is_empty());
    assert!(!source.types_requested.get());
    assert!(source.types_queried.get());
}

#[test]
fn type_sort_yields_for_thumbnails_but_publishes_one_complete_patch() {
    let commands = Commands::with_sort((columns::index(FolderColumn::Type), false)).unwrap();
    let total = TYPE_CHUNK_SIZE + 2;
    commands.type_jobs.lock().unwrap().items = (0..total)
        .map(|i| ShellIdentity::from_path(format!("file.ext{i}"))).collect();
    let mut completed = Vec::new();
    let mut reads = 0;
    let progress = commands.read_type_chunk(&mut completed, |_| {
        reads += 1;
        if reads == 1 {
            commands.replace_images(32, vec![patch_item()]);
        }
        "File".into()
    });
    assert!(matches!(progress, TypeProgress::Continue));
    assert_eq!(reads, TYPE_CHUNK_SIZE);
    let thumbnail = commands.image_request.lock().unwrap().take().unwrap();
    assert_eq!(thumbnail.items.len(), 1);
    commands.finish_images(thumbnail.generation);

    let progress = commands.read_type_chunk(&mut completed, |_| "File".into());
    assert!(matches!(progress, TypeProgress::Ready(Patch::Types(0, items)) if items.len() == total));
    assert!(completed.is_empty());
    assert_eq!(commands.type_jobs.lock().unwrap().items.capacity(), 0);
}

#[test]
fn stopping_mid_type_chunk_discards_results_and_skips_remaining_lookups() {
    use std::sync::atomic::Ordering;
    let commands = Commands::with_sort((columns::index(FolderColumn::Type), false)).unwrap();
    commands.type_jobs.lock().unwrap().items = (0..3)
        .map(|i| ShellIdentity::from_path(format!("file.ext{i}"))).collect();
    let mut completed = vec![(TypeKey::Namespace, "test".into())];
    let mut reads = 0;
    let progress = commands.read_type_chunk(&mut completed, |_| {
        reads += 1;
        commands.stop.store(true, Ordering::Release);
        "File".into()
    });
    assert!(matches!(progress, TypeProgress::Continue));
    assert_eq!(reads, 1);
    assert!(completed.is_empty());
    assert!(matches!(commands.read_type_chunk(&mut completed, |_| unreachable!()), TypeProgress::Idle));
}

#[test]
fn inactive_tab_waits_for_activation_before_rescanning() {
    let root = tempfile::tempdir().unwrap();
    let source = Source::start(root.path().to_path_buf(), Default::default()).unwrap();
    assert!(source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap().items.is_empty());
    source.set_active(false);
    std::fs::write(root.path().join("new.txt"), b"new").unwrap();
    assert!(matches!(source.updates.recv_timeout(Duration::from_millis(400)), Err(mpsc::RecvTimeoutError::Timeout)));
    source.set_active(true);
    let items = source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap().items;
    assert_eq!(items.len(), 1);
    assert_eq!(file_name(&items[0]), "new.txt");
}

#[test]
fn refresh_event_reads_an_unchanged_folder_again() {
    let root = std::env::temp_dir().join(format!("luciddesk-manual-refresh-{}-{}",
        std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let id = PanelId::new(1);
    state.borrow_mut().folders.insert(id, Source::start(root.clone(), Default::default()).unwrap());
    assert!(state.borrow().folders[&id].updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap().items.is_empty());
    for _ in 0..2 {
        // No file writes: only the explicit Refresh event can request a new snapshot.
        assert!(matches!(state.borrow().folders[&id].updates.recv_timeout(Duration::from_millis(100)), Err(mpsc::RecvTimeoutError::Timeout)));
        super::super::events::handle(&state, id, Event::Refresh).unwrap();
        assert!(state.borrow().folders[&id].updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap().items.is_empty());
    }
    drop(state);
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn sizes_format_and_sort_numerically_with_empty_values() {
    assert_eq!(size_text(Some(0), false), "0 B");
    assert_eq!(size_text(Some(1023), false), "1023 B");
    assert_eq!(size_text(Some(1536), false), "1.5 KB");
    assert_eq!(size_text(Some(1024 * 1024), false), "1.0 MB");
    assert_eq!(size_text(None, false), "—");
    assert_eq!(size_text(None, true), "");
    let make = |name: &str, size, folder| Item {
        identity: ShellIdentity::Namespace { parsing_name: name.into() },
        label: name.into(), image: None,
        details: ItemDetails { size, folder, ..Default::default() },
    };
    let mut items = vec![make("large", Some(1024 * 1024), false), make("unknown", None, false), make("small", Some(9), false), make("folder", None, true)];
    sort_items(&mut items, (3, false));
    assert_eq!(items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["folder", "small", "large", "unknown"]);
    sort_items(&mut items, (3, true));
    assert_eq!(items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["large", "small", "unknown", "folder"]);
}

#[test]
fn sorting_reuses_row_storage_and_preserves_identity_and_pixels_in_each_cycle() {
    let mut rows = Vec::with_capacity(32);
    for n in [3, 1, 2, 5, 4, 6, 10] {
        let mut row = patch_item();
        row.label = format!("photo{n}");
        row.identity = ShellIdentity::from_path(&row.label);
        Arc::make_mut(row.image.as_mut().unwrap()).data[0] = n;
        rows.push(row);
    }
    let allocation = (rows.as_ptr(), rows.capacity());
    assert!(sort_items(&mut rows, (columns::index(FolderColumn::Name), false)));
    assert!(!sort_items(&mut rows, (columns::index(FolderColumn::Name), false)));
    assert_eq!((rows.as_ptr(), rows.capacity()), allocation);
    for (row, n) in rows.iter().zip([1, 2, 3, 4, 5, 6, 10]) {
        assert_eq!(row.label, format!("photo{n}"));
        assert_eq!(row.identity, ShellIdentity::from_path(&row.label));
        assert_eq!(row.image.as_ref().unwrap().data[0], n);
    }
}

#[test]
fn name_type_and_size_match_explorer_view_order() {
    // Explorer's IFolderView2 keeps ties in name order even when sorting
    // by type or size in descending order.
    let make = |name: &str, kind: &str, size| Item {
        identity: ShellIdentity::Namespace { parsing_name: name.into() },
        label: name.into(), image: None,
        details: ItemDetails { kind: kind.into(), size, folder: size.is_none(), ..Default::default() },
    };
    let original = vec![
        make("dir10", "文件夹", None), make("dir2", "文件夹", None),
        make("file10.txt", "文本文档", Some(3)), make("file2.txt", "文本文档", Some(3)),
        make("a.zip", "ZIP 压缩文件", Some(3)), make("b.txt", "文本文档", Some(3)),
        make("c.txt", "文本文档", Some(3)), make("file1.bin", "BIN 文件", Some(3)),
        make("large.txt", "文本文档", Some(1024)),
    ];
    for (sort, expected) in [
        ((0, false), ["dir2", "dir10", "a.zip", "b.txt", "c.txt", "file1.bin", "file2.txt", "file10.txt", "large.txt"]),
        ((0, true), ["large.txt", "file10.txt", "file2.txt", "file1.bin", "c.txt", "b.txt", "a.zip", "dir10", "dir2"]),
        ((1, false), ["dir2", "dir10", "file1.bin", "a.zip", "b.txt", "c.txt", "file2.txt", "file10.txt", "large.txt"]),
        ((1, true), ["dir2", "dir10", "b.txt", "c.txt", "file2.txt", "file10.txt", "large.txt", "a.zip", "file1.bin"]),
        ((3, false), ["dir2", "dir10", "a.zip", "b.txt", "c.txt", "file1.bin", "file2.txt", "file10.txt", "large.txt"]),
        ((3, true), ["large.txt", "a.zip", "b.txt", "c.txt", "file1.bin", "file2.txt", "file10.txt", "dir2", "dir10"]),
    ] {
        let mut items = original.clone();
        sort_items(&mut items, sort);
        assert_eq!(items.iter().map(|item| item.label.as_str()).collect::<Vec<_>>(), expected, "sort={sort:?}");
    }
    let mut rows = original;
    let mut other = make("a.zip", "ZIP 压缩文件", Some(3));
    other.identity = ShellIdentity::from_path(r"C:\a.7z");
    rows.extend([other, make("item", "—", Some(0))]);
    sort_items(&mut rows, (0, false));
    for order in [(1, false), (1, true)] {
        let mut full = rows.clone();
        let mut grouped = rows.clone();
        sort_items(&mut full, order);
        sort_rows(&mut grouped, order, true);
        assert!(full.iter().zip(grouped).all(|(a, b)| a.identity == b.identity));
    }
}

#[test]
#[ignore = "Read-only thumbnail diagnostic; set LUCIDDESK_TEST_FOLDER"]
fn real_folder_images_survive_parent_child_navigation() {
    let root = PathBuf::from(std::env::var_os("LUCIDDESK_TEST_FOLDER").expect("test folder"));
    let cache: images::SharedCache = Arc::default();
    let started = Instant::now();
    let mut source = Source::start_with(root.clone(), Default::default(), Arc::clone(&cache), (2, true)).unwrap();
    let first = source.updates.recv_timeout(Duration::from_secs(30)).unwrap().unwrap().items;
    eprintln!("directory membership: {} entries in {:?}", first.len(), started.elapsed());
    let target = first.len().min(32);
    let edge = std::env::var("LUCIDDESK_TEST_ICON_EDGE")
        .map_or(128, |value| value.parse::<i32>().expect("test icon size"));
    assert!((1..=256).contains(&edge));
    let viewport = (edge, first.iter().take(target).enumerate().map(|(i, item)| (item.identity.clone(), i)).collect());
    let child = first.iter().find(|item| item.details.folder).and_then(|item| item.identity.file_system_path()).map(Path::to_path_buf);
    source.apply_scan(Ok(first));
    source.set_viewport(Some(viewport.clone()));
    let mut loaded = HashMap::new();
    let deadline = Instant::now() + Duration::from_secs(45);
    while loaded.len() < target {
        let Patch::Images(_, batch) = source.images.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("thumbnail batch") else { continue; };
        for item in batch {
            if let Some(image) = item.image { loaded.insert(item.identity.persistent_key(), image); }
        }
    }
    eprintln!("first {} real images at {edge}px: {:?}", loaded.len(), started.elapsed());
    assert!(loaded.values().all(|image| image.width.max(image.height) <= edge as u32));
    let logical_bytes: usize = loaded.values().map(|image| image.data.len()).sum();
    let unique: HashMap<_, _> = loaded.values().map(|image| (Arc::as_ptr(image), image.data.len())).collect();
    eprintln!("real image pixel storage: {logical_bytes} unshared bytes -> {} shared bytes ({} unique images)",
        unique.values().sum::<usize>(), unique.len());
    drop(source);
    if let Some(child) = child {
        let child = Source::start_with(child, Default::default(), Arc::clone(&cache), (2, true)).unwrap();
        child.updates.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
        drop(child);
    }
    let started = Instant::now();
    let mut returned = Source::start_with(root, Default::default(), cache, (2, true)).unwrap();
    let first = returned.updates.recv_timeout(Duration::from_secs(30)).unwrap().unwrap().items;
    returned.apply_scan(Ok(first));
    returned.set_viewport(Some(viewport));
    let reused = returned.items.iter().filter(|item| {
        item.image.as_ref().zip(loaded.get(&item.identity.persistent_key())).is_some_and(|(image, old)| Arc::ptr_eq(image, old))
    }).count();
    eprintln!("back navigation: {reused}/{} prior image allocations reused in first snapshot ({:?})", loaded.len(), started.elapsed());
    assert_eq!(reused, loaded.len());
}

#[test]
#[ignore = "Read-only diagnostic; set LUCIDDESK_TEST_FOLDER to an existing directory"]
fn real_folder_snapshot_matches_directory_and_sorts_newest_first() {
    let root = PathBuf::from(std::env::var_os("LUCIDDESK_TEST_FOLDER").expect("test folder"));
    let mut expected: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    expected.sort();
    let started = Instant::now();
    let source = Source::start(root, Default::default()).unwrap();
    let mut items = source
        .updates
        .recv_timeout(Duration::from_secs(30))
        .unwrap()
        .unwrap()
        .items;
    let mut actual: Vec<_> = items
        .iter()
        .map(|item| item.identity.file_system_path().unwrap().to_path_buf())
        .collect();
    actual.sort();
    assert_eq!(actual, expected);
    sort_items(&mut items, (2, true));
    assert!(
        items
            .windows(2)
            .all(|pair| pair[0].details.modified_time >= pair[1].details.modified_time)
    );
    eprintln!(
        "{} entries, first sorted snapshot in {:?}",
        items.len(),
        started.elapsed()
    );
    for item in items.iter().take(10) {
        eprintln!("{}  {}", item.details.modified, item.label);
    }
}

#[test]
fn first_snapshot_includes_all_visible_children_before_loading_images() {
    let root = std::env::temp_dir().join(format!(
        "luciddesk-complete-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    for index in 0..256 {
        std::fs::write(root.join(format!("file-{index}.txt")), b"").unwrap();
    }
    std::fs::create_dir(root.join("child")).unwrap();
    std::fs::write(root.join("child/nested.txt"), b"").unwrap();
    let source = Source::start(root.clone(), Default::default()).unwrap();
    let request = Arc::downgrade(&source.request);
    let started = Instant::now();
    let items = source
        .updates
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap()
        .items;
    eprintln!(
        "first folder snapshot: {} entries in {:?}",
        items.len(),
        started.elapsed()
    );
    assert_eq!(items.len(), 257);
    assert!(items.iter().all(|item| item.details.size == if item.details.folder { None } else { Some(0) }));
    assert!(items.iter().all(|item| !item.details.hidden));
    assert!(items.iter().all(|item| item.image.is_none()));
    assert!(
        items
            .iter()
            .all(|item| item.identity.file_system_path().unwrap().parent()
                == Some(root.as_path()))
    );
    drop(source);
    let deadline = Instant::now() + Duration::from_secs(10);
    while request.upgrade().is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(request.upgrade().is_none());
    // Only the uniquely created test directory is removed.
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn folder_scan_follows_visibility_settings_and_preserves_hidden_style() {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
    };
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("visible.txt"), b"text").unwrap();
    std::fs::write(root.path().join("system.txt"), b"text").unwrap();
    std::fs::write(root.path().join("protected.txt"), b"text").unwrap();
    std::fs::create_dir(root.path().join("hidden-dir")).unwrap();
    for (name, flags) in [
        ("system.txt", FILE_ATTRIBUTE_SYSTEM),
        ("protected.txt", FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM),
        ("hidden-dir", FILE_ATTRIBUTE_HIDDEN),
    ] {
        let path = root.path().join(name);
        let wide = windows_sys::wide(&path);
        assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(), flags) }, 0);
    }

    for (hidden, protected) in [(false, false), (true, false), (false, true), (true, true)] {
        let settings = visibility::Visibility { hidden, protected, ..Default::default() };
        let items = scan_folder(root.path(), settings, || false).unwrap();
        assert_eq!(items.len(), 2 + usize::from(hidden) + usize::from(protected));
        for item in &items {
            assert!(item.image.is_none());
            match file_name(item) {
                "hidden-dir" => assert!(hidden && item.details.hidden && item.details.folder),
                "protected.txt" => assert!(protected && item.details.hidden && !item.details.folder),
                "visible.txt" | "system.txt" => assert!(!item.details.hidden),
                other => panic!("Unexpected item {other}"),
            }
        }
    }
}

fn file_name(item: &Item) -> &str {
    item.identity.file_system_path().unwrap().file_name().unwrap().to_str().unwrap()
}

#[test]
fn shortcut_arrows_follow_file_identity_even_when_extensions_are_hidden() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    for name in ["app.LnK", "site.URL", "pinned.website", "notes.lnk.txt"] {
        std::fs::write(root.path().join(name), b"file").unwrap();
    }
    std::fs::create_dir(root.path().join("folder.lnk")).unwrap();
    let items = scan_folder(root.path(), visibility::Visibility::current(), || false).unwrap();
    assert_eq!(items.len(), 5);
    for item in items {
        let name = item.identity.file_system_path().unwrap().file_name().unwrap().to_str().unwrap();
        assert_eq!(item.details.shortcut, matches!(name, "app.LnK" | "site.URL" | "pinned.website"), "{name}");
    }
}

#[test]
fn folder_scan_matches_shell_file_names_and_keeps_directory_suffixes() {
    use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW};

    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    for name in ["report.final.txt", "shortcut.lnk", "keep.luciddesk-unregistered-8313", "LICENSE"] {
        std::fs::write(root.path().join(name), b"file").unwrap();
    }
    std::fs::create_dir(root.path().join("folder.txt")).unwrap();
    let items = scan_folder(root.path(), visibility::Visibility::current(), || false).unwrap();
    assert_eq!(items.len(), 5);
    for item in items {
        if item.details.folder {
            assert_eq!(item.label, "folder.txt");
            continue;
        }
        let path = item.identity.file_system_path().unwrap();
        let wide = windows_sys::wide(path);
        let mut info = SHFILEINFOW::default();
        assert_ne!(unsafe {
            SHGetFileInfoW(
                wide.as_ptr(),
                0,
                &raw mut info,
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_DISPLAYNAME,
            )
        }, 0);
        let end = info.szDisplayName.iter().position(|&c| c == 0).unwrap();
        assert_eq!(item.label, String::from_utf16_lossy(&info.szDisplayName[..end]), "{path:?}");
    }
}

#[test]
fn dropping_an_idle_source_wakes_worker_and_releases_handles() {
    let source = Source::start(
        std::env::temp_dir().join(format!(
            "luciddesk-missing-watch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )),
        Default::default(),
    )
    .unwrap();
    let request = Arc::downgrade(&source.request);
    assert!(
        source
            .updates
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .is_err()
    );
    drop(source);
    let deadline = Instant::now() + Duration::from_secs(1);
    while request.upgrade().is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        request.upgrade().is_none(),
        "shutdown must interrupt the directory retry wait"
    );
}

#[test]
fn sorting_uses_snapshot_metadata_without_accessing_paths() {
    let make = |label: &str, folder, seconds: Option<u64>| Item {
        identity: ShellIdentity::Namespace {
            parsing_name: format!("test:{label}"),
        },
        label: label.into(),
        image: None,
        details: ItemDetails {
            folder,
            modified_time: seconds.map(|s| std::time::UNIX_EPOCH + Duration::from_secs(s)),
            ..Default::default()
        },
    };
    let mut items = vec![
        make("z-folder", true, None),
        make("a-new", false, Some(20)),
        make("z-old", false, Some(10)),
    ];
    sort_items(&mut items, (2, false));
    assert_eq!(
        items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        ["z-old", "a-new", "z-folder"]
    );
    sort_items(&mut items, (2, true));
    assert_eq!(
        items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        ["a-new", "z-old", "z-folder"]
    );
    sort_items(&mut items, (0, false));
    assert_eq!(
        items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        ["z-folder", "a-new", "z-old"]
    );
}

#[test]
fn metadata_sort_keeps_unknowns_last_and_ties_natural() {
    let make = |name: &str, kind: &str, seconds: Option<u64>| Item {
        identity: ShellIdentity::from_path(name), label: name.into(), image: None,
        details: ItemDetails { kind: kind.into(), modified_time: seconds.map(|s| std::time::UNIX_EPOCH + Duration::from_secs(s)), ..Default::default() },
    };
    let original = vec![make("file10", "Text", Some(10)), make("file2", "Text", Some(10)),
        make("unknown", "—", None), make("pending", "", None)];
    for column in [1, 2] {
        for descending in [false, true] {
            let mut items = original.clone();
            sort_items(&mut items, (column, descending));
            assert_eq!(items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["file2", "file10", "pending", "unknown"]);
        }
    }
}

#[test]
fn reselecting_mapped_root_leaves_child_and_persists_title() {
    let root = tempfile::tempdir().unwrap();
    let child = root.path().join("child");
    std::fs::create_dir(&child).unwrap();
    let mut state = super::super::tests::test_state();
    let id = PanelId::new(2);
    state.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().to_path_buf()));
    ensure(&mut state, id).unwrap();
    navigate(&mut state, id, Navigation::Open(child)).unwrap();
    let state = Rc::new(RefCell::new(state));
    super::super::events::handle(&state, id, Event::SetFolder(root.path().to_path_buf())).unwrap();
    let state = state.borrow();
    assert_eq!(state.folders[&id].path, root.path());
    assert_eq!(state.folders[&id].navigation(), [false, false]);
    let saved = state.store.load_workspace().unwrap();
    assert_eq!(saved.panel(id).unwrap().title(), root.path().file_name().unwrap().to_string_lossy());
}

#[test]
fn navigation_and_sort_keep_the_mapping_and_back_history() {
    let root = std::env::temp_dir().join(format!(
        "luciddesk-navigation-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(root.join("child")).unwrap();
    std::fs::write(root.join("z.txt"), b"z").unwrap();
    std::fs::write(root.join("a.txt"), b"aaa").unwrap();
    let mut state = super::super::tests::test_state();
    let id = PanelId::new(2);
    state
        .workspace
        .panel_mut(id)
        .unwrap()
        .set_folder(Some(root.clone()));
    state.store.save_workspace(&state.workspace).unwrap();
    ensure(&mut state, id).unwrap();
    let items = state.folders[&id]
        .updates
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap()
        .items;
    state.folders.get_mut(&id).unwrap().items = items;
    sort(&mut state, id, 2).unwrap();
    assert_eq!(state.folders[&id].sort, (2, true));
    sort(&mut state, id, 2).unwrap();
    assert_eq!(state.folders[&id].sort, (2, false));
    sort(&mut state, id, 0).unwrap();
    sort(&mut state, id, 0).unwrap();
    assert_eq!(
        state.folders[&id]
            .items
            .iter()
            .map(|i| i
                .identity
                .file_system_path()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned())
            .collect::<Vec<_>>(),
        ["z.txt", "a.txt", "child"]
    );
    sort(&mut state, id, 0).unwrap();
    assert_eq!(
        state.folders[&id]
            .items
            .iter()
            .map(|i| i
                .identity
                .file_system_path()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned())
            .collect::<Vec<_>>(),
        ["child", "a.txt", "z.txt"]
    );
    for expected in [["a.txt", "z.txt", "child"], ["child", "z.txt", "a.txt"]] {
        sort(&mut state, id, 3).unwrap();
        assert_eq!(state.folders[&id].items.iter().map(file_name).collect::<Vec<_>>(), expected);
    }
    navigate(&mut state, id, Navigation::Open(root.join("child"))).unwrap();
    ensure(&mut state, id).unwrap();
    assert_eq!(state.folders[&id].path, root.join("child"));
    assert_eq!(state.folders[&id].navigation(), [true, true]);
    assert_eq!(
        state
            .store
            .load_workspace()
            .unwrap()
            .panel(id)
            .unwrap()
            .folder(),
        Some(root.as_path())
    );
    navigate(&mut state, id, Navigation::Back).unwrap();
    assert_eq!(state.folders[&id].path, root);
    navigate(&mut state, id, Navigation::Open(root.join("child"))).unwrap();
    navigate(&mut state, id, Navigation::Home).unwrap();
    assert_eq!(state.folders[&id].path, root);
    assert!(state.folders[&id].history.is_empty());
    assert_eq!(state.folders[&id].navigation(), [false, false]);
    navigate(&mut state, id, Navigation::Back).unwrap();
    assert_eq!(state.folders[&id].path, root);
    state.folders.remove(&id);
    ensure(&mut state, id).unwrap();
    assert_eq!(state.folders[&id].sort, (3, false));
    state.folders.clear();
    std::fs::remove_file(root.join("a.txt")).unwrap();
    std::fs::remove_file(root.join("z.txt")).unwrap();
    std::fs::remove_dir(root.join("child")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn folder_watch_tracks_children_and_recovers_after_missing_directory() {
    let root = std::env::temp_dir().join(format!(
        "luciddesk-folder-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let mut source = Source::start(root.clone(), Default::default()).unwrap();
    let wait = |source: &mut Source, predicate: &dyn Fn(&Result<Vec<Item>, String>) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // A folder may publish offscreen type names between watch events.
            while source.images.try_recv().is_ok() {}
            assert!(Instant::now() < deadline, "folder update timed out");
            let result = match source.updates.recv_timeout(Duration::from_millis(25)) {
                Ok(result) => result.map(|scan| scan.items),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(error) => panic!("folder worker disconnected: {error}"),
            };
            if predicate(&result) {
                return result;
            }
        }
    };
    assert!(
        wait(&mut source, &|result| result
            .as_ref()
            .is_ok_and(Vec::is_empty))
        .is_ok()
    );
    std::fs::write(root.join("first.txt"), b"original").unwrap();
    std::fs::create_dir(root.join("child")).unwrap();
    std::fs::write(root.join("child/nested.txt"), b"nested").unwrap();
    let items = wait(&mut source, &|result| {
        result.as_ref().is_ok_and(|items| items.len() == 2)
    })
    .unwrap();
    assert!(
        items
            .iter()
            .all(|item| item.identity.file_system_path().unwrap().parent()
                == Some(root.as_path()))
    );
    let first = items
        .iter()
        .find(|item| item.identity.file_system_path() == Some(root.join("first.txt").as_path()))
        .unwrap();
    assert!(first.image.is_none(), "watch snapshots carry metadata even without a viewport");
    assert_eq!(first.details.modified.len(), 16);
    std::fs::rename(root.join("first.txt"), root.join("renamed.txt")).unwrap();
    wait(&mut source, &|result| {
        result.as_ref().is_ok_and(|items| {
            items.iter().any(|item| {
                item.identity.file_system_path() == Some(root.join("renamed.txt").as_path())
            })
        })
    })
    .unwrap();
    std::fs::remove_file(root.join("renamed.txt")).unwrap();
    wait(&mut source, &|result| {
        result.as_ref().is_ok_and(|items| items.len() == 1)
    })
    .unwrap();
    std::fs::remove_file(root.join("child/nested.txt")).unwrap();
    std::fs::remove_dir(root.join("child")).unwrap();
    std::fs::remove_dir(&root).unwrap();
    source.refresh();
    assert!(wait(&mut source, &Result::is_err).is_err());
    std::fs::create_dir(&root).unwrap();
    wait(&mut source, &|result| {
        result.as_ref().is_ok_and(Vec::is_empty)
    })
    .unwrap();
    drop(source);
    std::fs::remove_dir(&root).unwrap();
}

#[test]
fn folder_copy_rejects_self_recursive_and_virtual_sources() {
    let destination = Path::new(r"C:\Data\Folder");
    assert!(accepts_copy(
        &[ShellIdentity::from_path(r"C:\Other\file.txt")],
        destination
    ));
    for path in [r"C:\Data", r"C:\Data\Folder", r"C:\Data\Folder\file.txt"] {
        assert!(!accepts_copy(&[ShellIdentity::from_path(path)], destination));
    }
    assert!(!accepts_copy(
        &[ShellIdentity::Namespace {
            parsing_name: "recycle".into()
        }],
        destination
    ));
}

#[test]
fn menu_sort_uses_loaded_and_externally_updated_folder_rule() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    let mut app = super::super::tests::test_state();
    let id = PanelId::new(2);
    app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().to_path_buf()));
    app.store.save_workspace(&app.workspace).unwrap();
    app.store.save_preference("panel_folder_sort:2", "0:asc").unwrap();
    ensure(&mut app, id).unwrap();
    let state = Rc::new(RefCell::new(app));
    let model = RefCell::new(super::super::create_model(&state.borrow(), id).unwrap());
    super::super::tests::dispatch_sort_menu(&model, None, 0, |event| {
        assert!(model.try_borrow_mut().is_ok());
        super::super::handle(&state, id, event).unwrap();
    });
    assert_eq!(state.borrow().folders[&id].sort, (0, true));
    {
        let mut s = state.borrow_mut();
        s.store.save_preference("panel_folder_sort:2", "2:desc").unwrap();
        apply_saved_preferences(&mut s, id).unwrap();
    }
    super::super::tests::dispatch_sort_menu(&model, None, 2, |event| {
        super::super::handle(&state, id, event).unwrap();
    });
    assert_eq!(state.borrow().folders[&id].sort, (2, false));
}

#[test]
fn transient_scan_error_keeps_last_snapshot_until_success() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("kept.txt"), b"data").unwrap();
    let mut source = Source::start(root.path().to_path_buf(), Default::default()).unwrap();
    let first = source.updates.recv_timeout(Duration::from_secs(5)).unwrap().map(|scan| scan.items);
    source.apply_scan(first);
    assert_eq!(source.items.len(), 1);
    source.apply_scan(Err("temporary network error".into()));
    assert_eq!(file_name(&source.items[0]), "kept.txt");
    assert!(source.status.is_some());
    source.apply_scan(Ok(Vec::new()));
    assert!(source.items.is_empty());
    assert!(source.status.is_none());
}

#[test]
fn streaming_scan_reuses_minute_text_and_honors_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let base = std::time::UNIX_EPOCH + Duration::from_mins(28_333_334);
    for i in 0..4 {
        let file = std::fs::File::create(root.path().join(format!("file{i}.txt"))).unwrap();
        file.set_modified(base + Duration::from_secs(i)).unwrap();
    }
    let settings = visibility::Visibility::default();
    let rows = scan_folder(root.path(), settings, || false).unwrap();
    assert_eq!(rows.len(), 4);
    for row in &rows {
        assert_eq!(row.details.modified.as_ref(), modified_text(row.details.modified_time));
        assert!(Arc::ptr_eq(&row.details.modified, &rows[0].details.modified));
    }
    assert_ne!(rows[0].details.modified_time, rows[1].details.modified_time);
    let visited = Cell::new(0);
    let partial = scan_folder(root.path(), settings, || {
        visited.set(visited.get() + 1);
        visited.get() > 1
    }).unwrap();
    assert_eq!(partial.len(), 1);
    assert_eq!(visited.get(), 2);
}

#[test]
fn enumeration_preserves_native_type_hidden_and_size_attributes() {
    use windows_sys::Win32::Storage::FileSystem::*;
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("dir")).unwrap();
    let file = root.path().join("hidden.txt");
    std::fs::write(&file, b"data").unwrap();
    let wide = windows_sys::wide(&file);
    assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN) }, 0);
    let entries = luciddesk_shell::enumerate_folder(root.path()).unwrap();
    let hidden = entries.iter().find(|e| e.display_name == "hidden.txt").unwrap();
    assert!(hidden.attributes.hidden);
    assert!(!hidden.attributes.folder);
    assert_eq!(hidden.attributes.filesystem_directory, Some(false));
    assert_eq!(hidden.size, Some(4));
    assert!(hidden.modified.is_some());
    let directory = entries.iter().find(|e| e.display_name == "dir").unwrap();
    assert!(directory.attributes.folder);
    assert_eq!(directory.attributes.filesystem_directory, Some(true));
    assert_eq!(entries.len(), 2);
    assert!(luciddesk_shell::enumerate_folder(&root.path().join("missing")).is_err());
}

#[test]
fn content_revision_tracks_same_count_scans_and_source_recreation() {
    let root = tempfile::tempdir().unwrap();
    let mut source = Source::start(root.path().into(), Default::default()).unwrap();
    let initial = source.content_revision;
    source.apply_scan(Ok(vec![patch_item()]));
    let first = source.content_revision;
    assert_ne!(initial, first);
    let mut renamed = patch_item();
    renamed.label = "renamed".into();
    source.apply_scan(Ok(vec![renamed]));
    assert_eq!(source.items.len(), 1);
    assert_ne!(source.content_revision, first);
    let revision = source.content_revision;
    drop(source);
    let replacement = Source::start(root.path().into(), Default::default()).unwrap();
    assert_ne!(replacement.content_revision, revision);
}

#[test]
fn folder_model_loads_saved_sort_immediately_and_worker_tracks_sort_updates() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("small.txt"), b"a").unwrap();
    std::fs::write(root.path().join("large.txt"), b"aaaaaa").unwrap();
    let mut app = super::super::tests::test_state();
    let id = PanelId::new(2);
    app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().to_path_buf()));
    app.store.save_workspace(&app.workspace).unwrap();
    app.store.save_preference("panel_folder_sort:2", "3:desc").unwrap();
    ensure(&mut app, id).unwrap();
    let model = super::super::create_model(&app, id).unwrap();
    assert_eq!(model.folder_sort, (3, true));
    let first = app.folders[&id].updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(first.sort, (3, true));
    assert_eq!(first.items.iter().map(file_name).collect::<Vec<_>>(), ["large.txt", "small.txt"]);

    set_sort(&mut app, id, (3, false)).unwrap();
    assert!(!app.sorting.orders.borrow().contains_key(&id));
    app.folders[&id].refresh();
    let rescanned = app.folders[&id].updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(rescanned.sort, (3, false));
    assert_eq!(rescanned.items.iter().map(file_name).collect::<Vec<_>>(), ["small.txt", "large.txt"]);
}

#[test]
fn unchanged_rescan_keeps_enriched_rows_and_visible_pixels() {
    let request = Arc::new(Commands::new().unwrap());
    let (scans, updates) = mpsc::channel();
    let (_images, patches) = mpsc::channel();
    let mut source = Source::with_receivers(
        PathBuf::from(r"C:\test"), request.clone(), Arc::default(), updates, patches,
    );
    let item = patch_item();
    let mut row = item.clone();
    row.image = None;
    row.details.kind = Arc::default();
    source.apply_scan(Ok(vec![item.clone()]));
    source.viewport = Some((128, HashMap::from([(item.identity.clone(), 0)])));
    source.loaded_resolutions.insert(item.identity.clone(), 128);
    let revision = source.content_revision;
    let generation = request.image_generation.load(std::sync::atomic::Ordering::Acquire);
    source.loading = true;
    scans.send(Ok(Scan { items: vec![row.clone()], sort: (0, false) })).unwrap();
    assert!(source.poll_scan());
    assert!(!source.loading && source.status.is_none());
    assert!(source.items[0].image.is_some());
    assert_eq!(source.items[0].details.kind, item.details.kind);
    assert_eq!(source.content_revision, revision);
    assert_eq!(request.image_generation.load(std::sync::atomic::Ordering::Acquire), generation);
    assert_eq!(source.loaded_resolutions.get(&item.identity), Some(&128));

    row.details.hidden = true;
    source.apply_scan(Ok(vec![row.clone()]));
    assert!(source.items[0].details.hidden);
    assert_ne!(source.content_revision, revision);
    row.details.size = Some(42);
    source.apply_scan(Ok(vec![row]));
    assert_eq!(source.items[0].details.size, Some(42));
    assert!(source.items[0].image.is_none());
}

fn folder_state(root: &Path) -> (Rc<RefCell<PaneApp>>, PanelId) {
    let id = PanelId::new(1);
    let mut app = super::super::tests::test_state();
    let panel = app.workspace.panel_mut(id).unwrap();
    panel.set_folder(Some(root.into()));
    panel.set_list_view(true);
    app.store.save_workspace(&app.workspace).unwrap();
    let state = Rc::new(RefCell::new(app));
    create_view(&state, id).unwrap();
    (state, id)
}

fn wait_for_folder(state: &RefCell<PaneApp>, id: PanelId, ready: impl Fn(&Source) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !ready(&state.borrow().folders[&id]) {
        assert!(Instant::now() < deadline, "folder snapshot did not arrive");
        poll(&mut state.borrow_mut());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_scan(state: &RefCell<PaneApp>, id: PanelId) {
    wait_for_folder(state, id, |s| !s.loading);
    assert!(state.borrow().folders[&id].status.is_none());
}

#[test]
fn hidden_type_column_waits_until_shown_or_requested() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("sample.txt"), b"test").unwrap();
    let (state, id) = folder_state(root.path());
    state.borrow().views[0].model.borrow_mut().folder_visible_columns = 1;
    wait_for_scan(&state, id);
    assert!(!state.borrow().folders[&id].types_requested.get());
    toggle_column(&state.borrow(), id, columns::index(FolderColumn::Type)).unwrap();
    assert!(state.borrow().folders[&id].types_requested.get());
    wait_for_folder(&state, id, |s| !s.items[0].details.kind.is_empty());
    let kind = state.borrow().folders[&id].items[0].details.kind.clone();
    assert_eq!(state.borrow().views[0].model.borrow().items[0].details.kind, kind);

    // An association change should refresh cached labels on demand, even
    // though no directory entry or timestamp changed.
    toggle_column(&state.borrow(), id, columns::index(FolderColumn::Type)).unwrap();
    state.borrow_mut().folders.get_mut(&id).unwrap().items[0].details.kind = "outdated".into();
    invalidate_types();
    poll(&mut state.borrow_mut());
    assert!(state.borrow().folders[&id].needs_types());
    toggle_column(&state.borrow(), id, columns::index(FolderColumn::Type)).unwrap();
    wait_for_folder(&state, id, |s| s.items[0].details.kind == kind);
}

#[test]
fn back_restores_the_child_by_identity_and_the_parent_scroll() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    for i in 0..40 {
        std::fs::create_dir(root.path().join(format!("item-{i:02}"))).unwrap();
    }
    let (state, id) = folder_state(root.path());
    wait_for_scan(&state, id);
    let model = state.borrow().views[0].model.clone();
    let child = model.borrow().items[18].identity.file_system_path().unwrap().to_owned();
    model.borrow_mut().scroll = 18;
    model.borrow_mut().select_item(18, false, false);
    navigate(&mut state.borrow_mut(), id, Navigation::Open(child.clone())).unwrap();
    wait_for_scan(&state, id);
    std::fs::create_dir(root.path().join("aaa")).unwrap();
    navigate(&mut state.borrow_mut(), id, Navigation::Back).unwrap();
    wait_for_scan(&state, id);
    let view = model.borrow();
    assert_eq!(view.scroll, 18);
    assert_eq!(view.selected, Some(19));
    assert_eq!(view.items[19].identity.file_system_path(), Some(child.as_path()));
    assert_eq!(view.selection.len(), 1);
}

#[test]
fn inline_navigation_uses_scanned_attributes_even_if_the_entry_has_disappeared() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    let child = root.path().join("child");
    std::fs::create_dir(&child).unwrap();
    let (state, id) = folder_state(root.path());
    wait_for_scan(&state, id);
    std::fs::remove_dir(&child).unwrap();
    assert_eq!(entry_mode::navigation_target(&state.borrow(), id, 0).unwrap(), Some(child.clone()));
    navigate(&mut state.borrow_mut(), id, Navigation::Open(child.clone())).unwrap();
    wait_for_folder(&state, id, |s| !s.loading);
    let model = state.borrow().views[0].model.clone();
    assert!(model.borrow().folder_status.is_some());
    assert_eq!(model.borrow().folder_navigation, [true, true]);
    let reopened = create_model(&state.borrow(), id).unwrap();
    assert_eq!(reopened.folder.as_deref(), Some(child.as_path()));
    assert!(!reopened.loading && reopened.folder_status.is_some());
    assert_eq!(reopened.folder_navigation, [true, true]);
    // A file with the same path must not inherit the deleted folder's focus.
    std::fs::write(child, b"replacement").unwrap();
    navigate(&mut state.borrow_mut(), id, Navigation::Back).unwrap();
    wait_for_scan(&state, id);
    let view = model.borrow();
    assert!(view.folder_status.is_none());
    assert_eq!(view.items.len(), 1);
    assert!(view.selected.is_none() && view.selection.is_empty());
}

#[test]
fn directory_changes_preempt_queued_type_lookups() {
    let root = tempfile::tempdir().unwrap();
    let cache = images::SharedCache::default();
    let guard = cache.lock().unwrap();
    let source = Source::start_with(root.path().into(), wake::Wake::default(), cache.clone(), (0, false)).unwrap();
    // Pause the worker after its first scan, before it can service any jobs.
    let images = source.request.image_request.lock().unwrap();
    drop(guard);
    let timeout = Duration::from_secs(8);
    assert!(source.updates.recv_timeout(timeout).unwrap().unwrap().items.is_empty());
    // Three batches would block on the two-slot patch channel if the watcher
    // were checked only after the entire queue had drained.
    let identity = ShellIdentity::from_path(root.path().join("sample.txt"));
    source.request.type_jobs.lock().unwrap().items = vec![identity; TYPE_CHUNK_SIZE * 3].into();
    std::fs::write(root.path().join("new.txt"), b"data").unwrap();
    drop(images);
    let snapshot = source.updates.recv_timeout(timeout).unwrap().unwrap();
    assert_eq!(snapshot.items.len(), 1);
    assert_eq!(file_name(&snapshot.items[0]), "new.txt");
    assert!(source.request.type_jobs.lock().unwrap().items.is_empty());
}

#[test]
fn rescan_retains_only_types_still_used_by_files() {
    let mut names = TypeNames::new();
    for index in 0..1024 {
        let id = ShellIdentity::from_path(format!("file.ext{index}"));
        names.insert(TypeKey::of(&id), ("temporary".into(), false));
    }
    let mut row = patch_item();
    names.insert(TypeKey::of(&row.identity), ("PNG".into(), false));
    reuse_types(std::slice::from_mut(&mut row), &mut names);
    assert_eq!(&*row.details.kind, "PNG");
    assert_eq!(names.len(), 1);
    assert!(names.capacity() < TYPE_CHUNK_SIZE);
    row.details.folder = true;
    reuse_types(std::slice::from_mut(&mut row), &mut names);
    assert!(names.is_empty());
}

#[test]
fn retired_snapshots_are_bounded_and_released_by_idle_worker() {
    let commands = Commands::new().unwrap();
    commands.retire(vec![patch_item(); 1024]);
    commands.retire(vec![patch_item(); 2048]);
    assert_eq!(commands.retired.lock().unwrap().len(), 1024);
    let root = tempfile::tempdir().unwrap();
    let source = Source::start(root.path().into(), wake::Wake::default()).unwrap();
    source.updates.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let rows = vec![patch_item(); 1024];
    let image = Arc::downgrade(rows[0].image.as_ref().unwrap());
    source.request.retire(rows);
    let deadline = Instant::now() + Duration::from_secs(5);
    while image.strong_count() != 0 {
        assert!(Instant::now() < deadline, "retired rows held by idle worker");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(source.request.retired.lock().unwrap().is_empty());
    assert!(source.updates.try_recv().is_err());
}

#[test]
fn long_folder_paths_are_watched_without_rewriting_child_identities() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("项目 空格".repeat(24)).join("子目录".repeat(60));
    std::fs::create_dir_all(&path).unwrap();
    let watcher = Watch::new(&path).expect("long path watch");
    let file = path.join("记录.txt");
    std::fs::write(&file, b"test").unwrap();
    let result = unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(watcher.0, 3000) };
    assert_eq!(result, windows_sys::Win32::Foundation::WAIT_OBJECT_0);
    let items = scan_folder(&path, visibility::Visibility::default(), || false).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].identity.file_system_path(), Some(file.as_path()));
    let kind = file_type(&ShellIdentity::from_path(r"C:\记录.txt"));
    assert_ne!(kind, "—");
    assert_eq!(file_type(&items[0].identity), kind);
    assert_eq!(file_type(&ShellIdentity::from_path(file.canonicalize().unwrap())), kind);
}
