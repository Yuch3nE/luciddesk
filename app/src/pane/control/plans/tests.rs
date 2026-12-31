use super::*;

#[test]
fn selecting_a_tab_does_not_reposition_an_unrelated_group_without_saved_bounds() {
    let mut state = super::super::super::tests::test_state();
    for id in [3, 4] {
        state.workspace.add_panel(Panel::new(PanelId::new(id), "Other", RectDip::default())).unwrap();
    }
    state.workspace.set_tab_groups([1, 3].map(|id| luciddesk_core::PaneTabs {
        members: vec![PanelId::new(id), PanelId::new(id + 1)],
        active: PanelId::new(id),
    }).into()).unwrap();
    let mut snapshot = Snapshot::new();
    let plan = preview(&mut snapshot, &mut state, json!([{"op":"tab.select","pane_id":"2"}]));
    let geometry = &plan.data.as_ref().unwrap()["diff"]["geometry"];
    assert!(geometry["2"].is_object());
    assert!(geometry.get("3").is_none() && geometry.get("4").is_none());
    let request = apply(&plan);
    let base = snapshot.plans.pending.back().unwrap().base.clone();
    let (response, effect) = snapshot.plans.apply(&mut state, &base,
        &request, request.token.as_deref().unwrap(), Instant::now());
    assert!(response.ok, "{response:?}");
    let Effect::Workspace(_, moves) = effect else { panic!("expected tab change") };
    assert!(!moves.contains(&PanelId::new(3)) && !moves.contains(&PanelId::new(4)));
}

#[test]
fn workspace_receipt_reports_original_batch_size_on_apply_and_replay() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let prepared = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.create","ref":"new","title":"New"},
        {"op":"pane.update","pane_id":"1","title":"Changed"}
    ]));
    let commit = apply(&prepared);
    for _ in 0..2 {
        let data = snapshot.respond(&mut state, &commit).data.unwrap();
        assert_eq!(data["refs"].as_object().unwrap().len(), 1);
        assert_eq!(data["operation_count"], 2);
    }
    let mut lookup = request("request.get");
    lookup.id = Some(commit.request_id);
    let receipt = snapshot.respond(&mut state, &lookup).data.unwrap();
    assert_eq!(receipt["result"]["data"]["operation_count"], 2);
}

#[test]
fn preview_that_only_fits_without_wire_fields_never_enters_the_cache() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let rename = json!([{"op":"pane.update","pane_id":"1","title":"New"}]);
    state.workspace.panel_mut(PanelId::new(1)).unwrap().set_title("x");
    let small = preview(&mut snapshot, &mut state, rename.clone());
    let retained = small.preview().unwrap().plan_token;
    // The original title occurs only in the before image. Leave a few bytes
    // for ID growth, but not enough for the negotiated connection_reuse field.
    let padding = luciddesk_api::MAX_FRAME - serde_json::to_vec(&small).unwrap().len() - 10;
    state.workspace.panel_mut(PanelId::new(1)).unwrap().set_title("x".repeat(padding));
    let oversized = preview(&mut snapshot, &mut state, rename);
    assert_eq!(oversized.error.unwrap().code, "RESULT_TOO_LARGE");
    assert_eq!(snapshot.plans.pending.len(), 1);
    assert_eq!(snapshot.plans.pending[0].token, retained);
}

#[test]
fn staged_previews_have_a_byte_budget_and_expire_without_another_request() {
    let mut plans = Plans::default();
    let now = Instant::now();
    let mut paths = Vec::<std::path::PathBuf>::new();
    for n in 1..=5 {
        if n == 4 {
            assert!(!paths[0].exists());
            assert!(paths[1].exists() && paths[2].exists());
            assert_eq!(plans.next_expiry(), Some(now + Duration::from_secs(2)));
        }
        if n == 5 {
            assert!(paths[..3].iter().all(|path| !path.exists()));
            assert!(paths[3].exists(), "an oversized preview must remain usable");
        }
        let temp = tempfile::tempdir().unwrap();
        paths.push(temp.path().to_owned());
        let op = Operation::BackupRestore { path: "fixture.db".into() };
        plans.retain_preview(Prepared {
            token: n.to_string(),
            base: Context { instance_id:"test".into(), state_version:"1".into(),
                inventory_version:"1".into(), topology_token:"1".into() },
            expires: now + Duration::from_secs(n),
            refs: HashMap::new(), diff: json!({}),
            action: PreparedAction::Runtime { operation: op, backup: Some(
                super::super::backups::Prepared::for_budget_test(temp, if n == 4 {
                    MAX_STAGED_BYTES + 1
                } else { MAX_STAGED_BYTES / 2 })
            ) },
        });
    }
    assert!(!paths[3].exists() && paths[4].exists());
    assert_eq!(plans.next_expiry(), Some(now + Duration::from_secs(5)));
    plans.expire(now + Duration::from_secs(5));
    assert!(plans.next_expiry().is_none());
    assert!(paths.iter().all(|path| !path.exists()));
}

#[test]
fn shortcut_overlay_follows_creation_and_removal_of_the_only_inheriting_panel() {
    let _sta = crate::pane::test_support::apartment();
    let mut app = crate::pane::tests::test_state();
    for id in [1, 2].map(PanelId::new) {
        let panel = app.workspace.panel_mut(id).unwrap();
        let mut options = panel.pane_options().unwrap_or_default();
        options.display.shortcut_arrows = Some(false);
        panel.set_pane_options(Some(options));
    }
    app.store.save_workspace(&app.workspace).unwrap();
    let _restore = interface_flags::shortcut_arrows_guard();
    interface_flags::SHORTCUT_ARROWS.save(&app.store, true).unwrap();
    shortcut::sync(&app);
    assert!(!shortcut::active_for_test());

    let state = Rc::new(RefCell::new(app));
    let mut snapshot = Snapshot::new();
    let mut commit = |ops| {
        let plan = preview(&mut snapshot, &mut state.borrow_mut(), ops);
        let reply = snapshot.respond_with_preview(&mut state.borrow_mut(), &apply(&plan), None);
        let response = snapshot.finish_effect(&state, reply);
        assert!(response.ok, "{response:?}");
        shortcut::poll(&state.borrow());
    };
    commit(json!([{"op":"pane.create","ref":"new","title":"New"}]));
    let new_id = state.borrow().views.iter()
        .find(|view| view.model.borrow().shortcut_arrows())
        .expect("the new panel must inherit shortcut arrows").id;
    assert!(shortcut::active_for_test());

    commit(json!([{"op":"pane.remove","pane_id":new_id.get().to_string()}]));
    assert!(state.borrow().workspace.panel(new_id).is_none());
    assert!(!shortcut::active_for_test());
}

#[test]
fn create_preview_copies_layout_defaults_and_explicit_updates_override_them() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    state.store.save_preference("desktop_panel_layout", layout_defaults::Mode::Free.name()).unwrap();
    snapshot.respond(&mut state, &request("workspace.get"));
    let original = state.workspace.clone();
    let writes = state.store.change_count();
    let response = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.create","ref":"new","title":"Free"}
    ]));
    assert!(response.ok, "{response:?}");
    assert!(snapshot.plans.pending.back().unwrap().workspace().next.panels().last().unwrap().free_layout());
    assert_eq!(state.workspace, original);
    assert_eq!(state.store.change_count(), writes);
    let next_id = (state.workspace.panels().iter().map(|p| p.id().get()).max().unwrap() + 1).to_string();
    let response = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.create","ref":"new","title":"Compact"},
        {"op":"pane.update","pane_id":next_id,"auto_compact":true}
    ]));
    assert!(response.ok, "{response:?}");
    let panel = snapshot.plans.pending.back().unwrap().workspace().next.panels().last().unwrap();
    assert!(!panel.fixed_grid());
    assert!(!panel.free_layout());
}
#[test]
fn arrangement_and_position_preview_preserve_others_and_reject_ambiguous_input() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    snapshot.respond(&mut state, &request("workspace.get"));
    let item = state.workspace.desktop_items()[0].identity().clone();
    let token = snapshot.item_ids[&item.persistent_key()].clone();
    let original = state.workspace.clone();
    let writes = state.store.change_count();
    let p = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.update","pane_id":"1","auto_compact":false},
        {"op":"item.position","pane_id":"1","item_id":token,"column":8,"row":7}
    ]));
    assert!(p.ok, "{p:?}");
    assert_eq!(state.workspace, original);
    assert_eq!(state.store.change_count(), writes);
    let next = snapshot.plans.pending.back().unwrap().workspace().next.clone();
    assert_eq!(next.desktop_item(&item).unwrap().placement(), &DesktopPlacement::Pane { pane_id: PanelId::new(1), position: GridPosition::new(8, 7) });
    state.workspace = next;
    state.store.save_workspace(&state.workspace).unwrap();
    let same = preview(&mut snapshot, &mut state, json!([{"op":"item.position","pane_id":"1","item_id":token,"column":8,"row":7}]));
    assert_eq!(same.data.as_ref().unwrap()["changed"], false);
    let writes = state.store.change_count();
    let commit = apply(&same);
    assert!(snapshot.respond(&mut state, &commit).ok);
    assert!(snapshot.respond(&mut state, &commit).ok);
    assert_eq!(state.store.change_count(), writes);
    let free = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.update","pane_id":"1","align_icons_to_grid":false},
        {"op":"item.position","pane_id":"1","item_id":token,"x":350.5,"y":90.25}
    ]));
    assert!(free.ok, "{free:?}");
    let next = &snapshot.plans.pending.back().unwrap().workspace().next;
    assert_eq!(next.desktop_item(&item).unwrap().pane_position(), Some(luciddesk_core::PointDip::new(350.5,90.25)));
    for invalid in [
        json!({"op":"pane.update","pane_id":"1","auto_compact":true,"align_icons_to_grid":false}),
        json!({"op":"item.position","pane_id":"1","item_id":token,"x":1,"y":2}),
        json!({"op":"item.position","pane_id":"1","item_id":token,"column":1,"row":0}),
        json!({"op":"item.position","pane_id":"2","item_id":token,"column":1,"row":0}),
        json!({"op":"item.position","pane_id":"1","item_id":token,"column":10001,"row":0}),
    ] { assert!(!preview(&mut snapshot, &mut state, json!([invalid])).ok); }
}

#[test]
fn assign_after_free_position_fills_the_vacated_cell() {
    let _sta = crate::pane::test_support::apartment();
    let mut state = crate::pane::tests::test_state();
    let mut snapshot = Snapshot::new();
    snapshot.respond(&mut state, &request("workspace.get"));
    let items = state.workspace.desktop_items();
    let [first, next] = [0, 1].map(|index| items[index].identity().clone());
    let moved = snapshot.item_ids[&first.persistent_key()].clone();
    let added = snapshot.item_ids[&next.persistent_key()].clone();
    let plan = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.update","pane_id":"1","align_icons_to_grid":false},
        {"op":"item.release","item_ids":[added]},
        {"op":"item.position","pane_id":"1","item_id":moved,"x":212.0,"y":130.0},
        {"op":"item.assign","pane_id":"1","item_ids":[added]}
    ]));
    assert!(plan.ok, "{plan:?}");
    let result = &snapshot.plans.pending.back().unwrap().workspace().next;
    assert_eq!(result.desktop_item(&next).unwrap().pane_position(), Some(luciddesk_core::PointDip::default()));
}

#[test]
fn metadata_sort_preview_uses_file_properties_without_writing() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    let mut state = super::super::super::tests::test_state();
    let mut items = Vec::new();
    for (index, (name, size)) in [("Large.lnk",100), ("Small.txt",2), ("Medium.txt",10)].into_iter().enumerate() {
        let path = root.path().join(name);
        std::fs::write(&path, vec![0; size]).unwrap();
        let mut item = luciddesk_core::DesktopItem::new(ShellIdentity::from_path(path), name);
        item.set_placement(DesktopPlacement::Pane { pane_id:PanelId::new(1), position:GridPosition::new(index as u32,0) });
        items.push(item);
    }
    state.workspace.reconcile_desktop_items(items);
    let mut snapshot = Snapshot::new();
    // Shortcuts read status before previewing, without an inventory query.
    let base = snapshot.respond(&mut state, &request("status")).context.unwrap();
    let mut req = request("plan.preview");
    req.plan = Some(serde_json::from_value(json!({"protocol_version":1,"base":base,"operations":[{"op":"pane.sort","pane_id":"1","sort_column":"size"}]})).unwrap());
    let writes = state.store.change_count();
    let original = state.workspace.clone();
    let deadline = Instant::now() + Duration::from_secs(5);
    let preview = loop {
        let response = snapshot.respond(&mut state, &req);
        if response.ok { break response.data.unwrap(); }
        assert_eq!(response.error.unwrap().code, "SORT_METADATA_PENDING");
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    };
    let next = &snapshot.plans.pending.back().unwrap().workspace().next;
    assert_eq!(ordered_desktop_items(next, PanelId::new(1)).iter().map(|i|i.display_name()).collect::<Vec<_>>(), ["Small.txt","Medium.txt","Large.lnk"]);
    assert_eq!(preview["changed"], true);
    assert_eq!(preview["diff"]["before"]["placements"].as_object().unwrap().len(), 3);
    let inventory = snapshot.respond(&mut state, &request("item.list")).data.unwrap();
    for item in inventory["items"].as_array().unwrap() {
        let id = item["id"].as_str().unwrap();
        let before = &preview["diff"]["before"]["placements"][id];
        let after = &preview["diff"]["after"]["placements"][id];
        assert_eq!(before["column"], item["placement"]["column"]);
        assert!(after["column"].is_u64());
        assert_ne!(before, after, "{item:?}");
    }
    assert_eq!(state.workspace, original);
    assert_eq!(state.store.change_count(), writes);
}

#[test]
fn all_metadata_columns_have_explicit_stable_directions() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let base = snapshot.respond(&mut state, &request("workspace.get")).context.unwrap();
    let metadata: HashMap<_, _> = state.workspace.desktop_items().iter().map(|item| {
        let rank = match item.display_name() { "A" => 3, "B" => 1, _ => 2 };
        (item.identity().persistent_key(), ItemDetails { kind: rank.to_string().into(), size: Some(rank),
            modified_time: Some(std::time::UNIX_EPOCH + Duration::from_secs(rank)), ..Default::default() })
    }).collect();
    for column in ["type", "size", "modified"] {
        for descending in [false, true] {
            let plan = serde_json::from_value(json!({"protocol_version":1,"base":base,
                "operations":[{"op":"pane.sort","pane_id":"1","sort_column":column,"descending":descending}]})).unwrap();
            let prepared = prepare(&state, &plan, &snapshot.item_ids, &luciddesk_window::enumerate_monitors(), Some(&metadata)).unwrap();
            let actual: Vec<_> = ordered_desktop_items(&prepared.workspace().next, PanelId::new(1)).iter().map(|i| i.display_name().to_owned()).collect();
            assert_eq!(actual, if descending { ["A","C","B"] } else { ["B","C","A"] }, "{column}, descending={descending}");
        }
    }
}
fn request(command: &str) -> Request {
    serde_json::from_value(
        json!({"protocol_version":1,"request_id":luciddesk_api::request_id(),"command":command}),
    )
    .unwrap()
}
fn preview(
    snapshot: &mut Snapshot,
    state: &mut PaneApp,
    operations: serde_json::Value,
) -> Response {
    let context = snapshot
        .respond(state, &request("workspace.get"))
        .context
        .unwrap();
    let mut req = request("plan.preview");
    req.plan = Some(
        serde_json::from_value(
            json!({"protocol_version":1,"base":context,"operations":operations}),
        )
        .unwrap(),
    );
    snapshot.respond(state, &req)
}
fn apply(response: &Response) -> Request {
    assert!(response.ok, "{response:?}");
    let mut req = request("plan.apply");
    req.token = Some(
        response.data.as_ref().unwrap()["plan_token"]
            .as_str()
            .unwrap()
            .into(),
    );
    req
}
#[test]
fn same_count_folder_rename_invalidates_prepared_fit() {
    let _sta = crate::pane::test_support::apartment();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("one.txt"), "fixture").unwrap();
    let id = PanelId::new(1);
    let mut app = super::super::super::tests::test_state();
    app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
    app.store.save_workspace(&app.workspace).unwrap();
    let state = Rc::new(RefCell::new(app));
    create_view(&state, id).unwrap();
    let wait_for = |name: &str| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            folder::poll(&mut state.borrow_mut());
            let ready = {
                let app = state.borrow();
                let source = &app.folders[&id];
                !source.loading && source.items.len() == 1 && source.items[0].label.starts_with(name)
            };
            if ready { break; }
            assert!(Instant::now() < deadline, "folder snapshot did not arrive: {name}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    wait_for("one");
    let mut snapshot = Snapshot::new();
    let p = preview(&mut snapshot, &mut state.borrow_mut(), json!([{"op":"folder.fit","pane_id":"1","max_rows":4}]));
    assert!(p.ok, "{p:?}");
    let revision = state.borrow().folders[&id].content_revision;
    let changes = state.borrow().store.change_count();
    std::fs::rename(root.path().join("one.txt"), root.path().join("renamed-longer-name.txt")).unwrap();
    // Simulate the background watcher: no CLI refresh/loading transition.
    state.borrow().folders[&id].refresh();
    wait_for("renamed");
    assert_ne!(state.borrow().folders[&id].content_revision, revision);
    assert_eq!(snapshot.respond(&mut state.borrow_mut(), &apply(&p)).error.unwrap().code, "CONFLICT");
    assert_eq!(state.borrow().store.change_count(), changes);
}
#[test]
fn folder_refresh_is_transient_and_invalidates_prepared_fit() {
    let _sta=crate::pane::test_support::apartment();
    let root=tempfile::tempdir().unwrap();std::fs::write(root.path().join("one.txt"),"fixture").unwrap();
    let mut app=super::super::super::tests::test_state();
    let config = tempfile::tempdir().unwrap();
    app.store = WorkspaceStore::open(&config.path().join("workspace.db")).unwrap();
    app.workspace.panel_mut(PanelId::new(1)).unwrap().set_folder(Some(root.path().into()));
    app.store.save_workspace(&app.workspace).unwrap();
    let state=Rc::new(RefCell::new(app));create_view(&state,PanelId::new(1)).unwrap();
    let deadline=Instant::now()+Duration::from_secs(5);
    while state.borrow().folders[&PanelId::new(1)].loading {
        assert!(Instant::now()<deadline);
        std::thread::sleep(Duration::from_millis(10));folder::poll(&mut state.borrow_mut());
    }
    let mut snapshot=Snapshot::new();
    let p=preview(&mut snapshot,&mut state.borrow_mut(),json!([{"op":"folder.fit","pane_id":"1","max_rows":4}]));
    assert!(p.ok,"{p:?}");
    let count=state.borrow().store.change_count();
    let settings = preview(&mut snapshot, &mut state.borrow_mut(),
        json!([{"op":"settings.update","values":{"diagnostics.level":"debug"}}]));
    assert!(settings.ok, "{settings:?}");
    let refreshed=super::super::transient::execute(&state,Operation::FolderRefresh{pane_id:"1".into()}).unwrap();
    assert_eq!(refreshed["loading"],true);
    assert_eq!(snapshot.respond(&mut state.borrow_mut(),&apply(&p)).error.unwrap().code,"CONFLICT");
    assert_eq!(state.borrow().store.change_count(),count);
    // A refresh invalidates measured folder geometry but not a config-only patch.
    let saved = snapshot.respond(&mut state.borrow_mut(), &apply(&settings));
    assert!(saved.ok, "{saved:?}");
    let stale = preview(&mut snapshot, &mut state.borrow_mut(),
        json!([{"op":"settings.update","values":{"diagnostics.level":"info"}}]));
    state.borrow_mut().workspace.panel_mut(PanelId::new(1)).unwrap().set_title("Changed");
    let rejected = snapshot.respond(&mut state.borrow_mut(), &apply(&stale));
    assert_eq!(rejected.error.unwrap().code, "CONFLICT");
}

#[test]
fn content_layout_preview_commits_once_and_repeated_fit_is_noop() {
    let mut state=super::super::super::tests::test_state();
    state.store.save_workspace(&state.workspace).unwrap();
    let mut snapshot=Snapshot::new();
    let count=state.store.change_count();
    let op=json!({"op":"pane.fit","pane_id":"1","icon_columns":1});
    let p=preview(&mut snapshot,&mut state,json!([op.clone()]));
    assert!(p.ok,"{p:?}");
    assert_eq!(state.store.change_count(),count);
    assert!(p.data.as_ref().unwrap()["diff"]["geometry"]["1"].is_object());
    assert!(snapshot.respond(&mut state,&apply(&p)).ok);
    assert_eq!(state.workspace.panel(PanelId::new(1)).unwrap().rect().width, 112.0);
    assert_eq!(state.store.load_workspace().unwrap().panel(PanelId::new(1)).unwrap().rect(), state.workspace.panel(PanelId::new(1)).unwrap().rect());
    let committed=state.store.change_count();assert!(committed>count);
    let repeated=preview(&mut snapshot,&mut state,json!([op.clone()]));
    assert_eq!(repeated.data.as_ref().unwrap()["changed"],false);
    assert!(snapshot.respond(&mut state,&apply(&repeated)).ok);
    assert_eq!(state.store.change_count(),committed);
    state.workspace.panel_mut(PanelId::new(1)).unwrap().set_locked(true);
    assert_eq!(preview(&mut snapshot,&mut state,json!([op])).error.unwrap().code,"PANE_LOCKED");
}

#[test]
fn snap_rejects_auto_hidden_windows_and_stale_native_preview() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::super::tests::test_state()));
    create_view(&state, PanelId::new(1)).unwrap();
    let model = state.borrow().views[0].model.clone();
    let mut snapshot = Snapshot::new();
    let geometry = json!({"op":"pane.fit","pane_id":"1","icon_columns":4});
    let p = preview(&mut snapshot, &mut state.borrow_mut(), json!([geometry]));
    assert!(p.ok, "{p:?}");
    let before = state.borrow().store.change_count();
    model.borrow_mut().collapsed = true;
    let response = snapshot.respond(&mut state.borrow_mut(), &apply(&p));
    assert_eq!(response.error.unwrap().code, "CONFLICT");
    assert_eq!(state.borrow().store.change_count(), before);
    let p = preview(&mut snapshot, &mut state.borrow_mut(), json!([{"op":"pane.snap","pane_id":"2","target_pane_id":"1","side":"right","align":"start"}]));
    assert!(!p.ok);
    assert!(p.error.unwrap().message.contains("reveal both panels"));
}

#[test]
fn status_context_can_preview_without_workspace_payload() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let status = snapshot.respond(&mut state, &request("status"));
    let workspace = snapshot.respond(&mut state, &request("workspace.get"));
    assert_eq!(status.context, workspace.context);
    assert!(status.data.as_ref().unwrap().get("panels").is_none());
    let before = state.store.change_count();
    let mut preview = request("plan.preview");
    preview.plan = Some(serde_json::from_value(json!({
        "protocol_version": 1, "base": status.context.unwrap(),
        "operations": [{"op":"pane.update","pane_id":"1","title":"status preview"}]
    })).unwrap());
    let result = snapshot.respond(&mut state, &preview);
    assert!(result.ok, "{result:?}");
    assert_eq!(state.store.change_count(), before);
}

#[test]
fn auto_hide_interactions_preserve_preview_context_and_do_not_write() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::super::tests::test_state()));
    let id = PanelId::new(1);
    create_view(&state, id).unwrap();
    handle(&state, id, Event::SetAutoHide(true)).unwrap();
    let mut snapshot = Snapshot::new();
    let p = preview(&mut snapshot, &mut state.borrow_mut(), json!([
        {"op":"pane.update","pane_id":"1","title":"after hovering"}
    ]));
    let count = state.borrow().store.change_count();
    let context = snapshot.respond(&mut state.borrow_mut(), &request("status")).context;
    for collapsed in [true, false, true, false] {
        handle(&state, id, Event::AutoHideCollapsed(collapsed)).unwrap();
        assert_eq!(state.borrow().views[0].model.borrow().collapsed, collapsed);
        assert_eq!(snapshot.respond(&mut state.borrow_mut(), &request("status")).context, context);
        assert_eq!(state.borrow().store.change_count(), count);
    }
    assert!(snapshot.respond(&mut state.borrow_mut(), &apply(&p)).ok);
    assert_eq!(state.borrow().workspace.panel(id).unwrap().title(), "after hovering");
}

#[test]
fn failed_storage_transaction_preserves_live_state_and_allows_exact_retry() {
    let mut state = super::super::super::tests::test_state();
    state.store.save_workspace(&state.workspace).unwrap();
    let original = state.workspace.clone();
    let count = state.store.change_count();
    let mut snapshot = Snapshot::new();
    let p = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.update","pane_id":"1","title":"committed only after recovery"}
    ]));
    let req = apply(&p);
    // Exercise the transaction coordinator with a fixed observed context;
    // topology changes are covered separately, not part of this fault case.
    let base = snapshot.plans.pending.back().unwrap().base.clone();
    let monitors = luciddesk_window::enumerate_monitors();
    // Inject a foreign-key failure after workspace rows have been updated inside
    // the real SQLite transaction. No production fault-injection API is needed.
    snapshot.plans.pending.back_mut().unwrap().workspace_mut().layout = Some((
        "fault-test".into(), vec![(PanelId::new(999), RectDip::default())],
    ));
    let luciddesk_api::Command::Plan(command) = luciddesk_api::Command::try_from(&req).unwrap()
        else { panic!("expected plan command") };
    let (failed, effect) = snapshot.plans.handle(&mut state, &base, &snapshot.item_ids, (&req, command), &monitors, None);
    assert!(matches!(effect, Effect::None));
    assert_eq!(failed.error.unwrap().code, "PERSISTENCE_ERROR");
    assert_eq!(state.workspace, original);
    assert_eq!(state.store.load_workspace().unwrap(), original);
    assert_eq!(state.store.change_count(), count);
    assert!(snapshot.plans.receipts.is_empty());
    assert!(!matches!(snapshot.plans.pending.back().unwrap().action, PreparedAction::Applied));
    snapshot.plans.pending.back_mut().unwrap().workspace_mut().layout = None;
    let (recovered, effect) = snapshot.plans.handle(&mut state, &base, &snapshot.item_ids, (&req, command), &monitors, None);
    assert!(recovered.ok, "{recovered:?}");
    assert!(matches!(effect, Effect::Workspace(before, _) if *before == original));
    assert_eq!(state.store.load_workspace().unwrap(), state.workspace);
    let committed = state.store.change_count();
    assert!(committed > count);
    let (replayed, effect) = snapshot.plans.handle(&mut state, &base, &snapshot.item_ids, (&req, command), &monitors, None);
    assert!(replayed.ok && matches!(effect, Effect::None));
    assert_eq!(state.store.change_count(), committed);
}

#[test]
fn restored_database_and_changed_inventory_invalidate_old_plans() {
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("restore-test.backup");
    let mut state = super::super::super::tests::test_state();
    state.store.save_workspace(&state.workspace).unwrap();
    state.store.export_backup(&backup).unwrap();
    let mut snapshot = Snapshot::new();
    let p = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.update","pane_id":"1","title":"stale before restore"}
    ]));
    state.store.restore_backup_tracked(&backup).unwrap();
    state.workspace = state.store.load_workspace().unwrap();
    let restored = state.store.change_count();
    assert_eq!(snapshot.respond(&mut state, &apply(&p)).error.unwrap().code, "CONFLICT");
    assert_eq!(state.store.change_count(), restored);
    let p = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.update","pane_id":"1","title":"stale before inventory change"}
    ]));
    let remaining = state.workspace.desktop_items()[1..].to_vec();
    state.workspace.reconcile_desktop_items(remaining);
    assert_eq!(snapshot.respond(&mut state, &apply(&p)).error.unwrap().code, "CONFLICT");
    assert_eq!(state.store.change_count(), restored);
}

#[test]
fn pending_receipts_survive_expiry_and_saturation_prevents_writes() {
    let mut state=super::super::super::tests::test_state();
    let mut snapshot=Snapshot::new();
    for index in 0..1024 {
        let id=format!("pending-{index}");
        snapshot.plans.receipts.push_back(Receipt {
            desktop_membership:None,signature:String::new(),
            response:Response::success(&id,json!({}),json!({"presentation_status":"pending"})),
            id,expires:Instant::now()-Duration::from_secs(1),
        });
    }
    let mut lookup=request("request.get");lookup.id=Some("pending-0".into());
    assert!(snapshot.respond(&mut state,&lookup).ok);
    assert_eq!(snapshot.plans.receipts.len(),1024);
    let plan=preview(&mut snapshot,&mut state,json!([{"op":"pane.update","pane_id":"1","title":"blocked at capacity"}]));
    let revision=state.store.change_count();
    let blocked=snapshot.respond(&mut state,&apply(&plan));
    assert_eq!(blocked.error.unwrap().code,"BUSY");
    assert_eq!(state.store.change_count(),revision);
    assert_ne!(state.workspace.panel(PanelId::new(1)).unwrap().title(),"blocked at capacity");
    snapshot.plans.receipts[0].response.data.as_mut().unwrap()["presentation_status"]=json!("applied");
    assert!(snapshot.respond(&mut state,&apply(&plan)).ok);
    assert_eq!(snapshot.plans.receipts.len(),1024);
    assert!(!snapshot.plans.receipts.iter().any(|r|r.id=="pending-0"));
}
#[test]
fn desktop_confirmation_reports_disconnect_or_superseded_without_undoing_commit() {
    let state=super::super::super::tests::test_state();
    let expected=hybrid::desired_membership(&state);
    for (membership,outcome) in [(expected,"failed"),(vec!["different desired membership".into()],"superseded")] {
        let mut plans=Plans::default();
        plans.receipts.push_back(Receipt {
            desktop_membership:Some(membership),id:"receipt".into(),signature:String::new(),
            response:Response::success("receipt",json!({}),json!({"commit_status":"committed","presentation_status":"pending"})),
            expires:Instant::now()+TTL,
        });
        plans.refresh_desktop(&state);
        let receipt=&plans.receipts[0];
        assert_eq!(receipt.response.data.as_ref().unwrap()["commit_status"],"committed");
        assert_eq!(receipt.response.data.as_ref().unwrap()["presentation_status"],outcome);
        assert!(receipt.desktop_membership.is_none());
    }
}
#[test]
fn startup_plans_retain_async_receipts_without_reexecuting() {
    let mut state=super::super::super::tests::test_state();
    let mut snapshot=Snapshot::new();
    let before=state.store.change_count();
    let invalid=preview(&mut snapshot,&mut state,json!([{"op":"startup.set","enabled":true,"expected_status":"other_location"}]));
    assert!(!invalid.ok);
    let mixed=preview(&mut snapshot,&mut state,json!([{"op":"startup.set","enabled":true,"expected_status":"off"},{"op":"pane.create","ref":"x","title":"no"}]));
    assert!(!mixed.ok);
    let plan=preview(&mut snapshot,&mut state,json!([{"op":"startup.set","enabled":true,"expected_status":"off"}]));
    let request=apply(&plan);
    let (response, effect) = snapshot.respond_with_preview(&mut state, &request, None);
    assert!(response.ok);
    assert!(matches!(effect, Effect::Runtime(Operation::StartupSet { enabled: true, .. })));
    let completed=json!({"scope":"system","operation_status":"completed","commit_status":"committed"});
    snapshot.plans.system_result(&request.request_id,completed.clone()).unwrap();
    let (repeated, effect) = snapshot.respond_with_preview(&mut state, &request, None);
    assert_eq!(repeated.data, Some(completed));
    assert!(matches!(effect, Effect::None));
    assert_eq!(state.store.change_count(),before);
}
#[test]
fn pinning_an_equal_value_changes_the_preview_once_and_survives_reloading() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let id = PanelId::new(3);
    let mut panel = Panel::new(id, "Folder", RectDip::default());
    panel.set_folder(Some(std::env::temp_dir()));
    state.workspace.add_panel(panel).unwrap();
    state.store.save_workspace(&state.workspace).unwrap();
    let columns = json!([{
        "op": "folder.update", "pane_id": "3", "visible_columns": ["name", "type", "modified", "size"]
    }]);
    let plan = preview(&mut snapshot, &mut state, columns.clone());
    let data = plan.data.as_ref().unwrap();
    assert_eq!(data["changed"], true);
    let delta = &data["diff"]["folder_preferences"];
    assert_eq!(delta["before"]["3"]["inherit_columns"], true);
    assert_eq!(delta["after"]["3"]["inherit_columns"], false);
    assert!(state.store.folder_preferences(id).unwrap().inherit_columns);
    assert!(snapshot.respond(&mut state, &apply(&plan)).ok);
    assert!(!state.store.folder_preferences(id).unwrap().inherit_columns);
    let repeat = preview(&mut snapshot, &mut state, columns);
    assert_eq!(repeat.data.unwrap()["changed"], false);

    let plan = preview(&mut snapshot, &mut state,
        json!([{"op": "pane.update", "pane_id": "1", "icon_size": "large", "auto_compact": true}]));
    let diff = &plan.data.as_ref().unwrap()["diff"];
    assert_eq!(diff["before"]["panes"][0]["view_inheritance"]["icon_size"], true);
    assert_eq!(diff["after"]["panes"][0]["view_inheritance"],
        json!({"mode": true, "icon_size": false, "arrangement": false}));
    let applied = snapshot.respond(&mut state, &apply(&plan));
    assert!(applied.ok, "{applied:?}");
    let loaded = state.store.load_workspace().unwrap();
    assert_eq!(loaded.panel(PanelId::new(1)).unwrap().view_inheritance(),
        luciddesk_core::ViewInheritance { mode: true, icon_size: false, arrangement: false });
}

#[test]
fn folder_plan_preview_is_pure_updates_are_atomic_and_removal_keeps_files() {
    let root=tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("keep.txt"),"keep").unwrap();
    let mut state=super::super::super::tests::test_state();
    state.store.save_workspace(&state.workspace).unwrap();
    let mut snapshot=Snapshot::new();
    let count=state.store.change_count();
    let plan=preview(&mut snapshot,&mut state,json!([{"op":"folder.create","ref":"mapped","title":"Files","path":root.path()}]));
    assert!(plan.ok,"{plan:?}");assert_eq!(state.store.change_count(),count);
    let applied=snapshot.respond(&mut state,&apply(&plan));assert!(applied.ok,"{applied:?}");
    let pane=applied.data.unwrap()["refs"]["mapped"].as_str().unwrap().to_owned();
    let widths = [0.5_f32, 0.125, 0.25, 0.125];
    let op=json!({"op":"folder.update","pane_id":pane,"sort_column":"modified","descending":true,"list_view":false,"visible_columns":["name","modified"],"column_widths":widths});
    let plan=preview(&mut snapshot,&mut state,json!([op.clone()]));
    assert!(snapshot.respond(&mut state,&apply(&plan)).ok);
    let count=state.store.change_count();
    let noop=preview(&mut snapshot,&mut state,json!([op]));
    assert!(!noop.data.as_ref().unwrap()["changed"].as_bool().unwrap());
    assert!(snapshot.respond(&mut state,&apply(&noop)).ok);assert_eq!(state.store.change_count(),count);
    let bad=preview(&mut snapshot,&mut state,json!([{"op":"pane.update","pane_id":pane,"title":"must rollback"},{"op":"folder.update","pane_id":pane,"visible_columns":["size"]}]));
    assert!(!bad.ok);assert_eq!(state.workspace.panel(id(&pane).unwrap()).unwrap().title(),"Files");
    let mut query=request("folder.get");query.id=Some(pane.clone());
    let result=snapshot.respond(&mut state,&query);assert!(result.ok);
    let data=result.data.unwrap();
    assert_eq!(data["preferences"]["sort_column"],"modified");
    assert_eq!(data["preferences"]["column_order"],json!(["name","type","modified","size"]));
    assert_eq!(data["preferences"]["column_widths"], json!(widths));
    assert_eq!(data["preferences"]["visible_columns"],json!(["name","modified"]));
    let pane_id = id(&pane).unwrap();
    assert_eq!(folder::saved_columns(&state.store, pane_id).unwrap(), Some(widths));
    assert_eq!(state.store.folder_preferences(pane_id).unwrap().visible_columns, 5);
    let tiny = [0.4_f32, 1e-8, 0.3, 0.3];
    let tiny_plan = preview(&mut snapshot, &mut state, json!([{
        "op":"folder.update","pane_id":pane,"column_widths":tiny
    }]));
    assert!(snapshot.respond(&mut state, &apply(&tiny_plan)).ok);
    assert_eq!(folder::saved_columns(&state.store, pane_id).unwrap(), Some(tiny));
    folder::save_columns(&state, pane_id, tiny).unwrap();
    assert_eq!(state.store.folder_preferences(pane_id).unwrap().column_widths, Some(tiny));
    // The f32 sum of the first case rounds inside the tolerance, but SQLite rejects it.
    for (last, valid) in [(0.429, false), (0.42901, true), (0.43099, true), (0.43101, false)] {
        let widths = [0.30_f32, 0.11, 0.16, last];
        let prefs = luciddesk_storage::FolderPreferences { column_widths: Some(widths), ..Default::default() };
        assert_eq!(prefs.validate().is_ok(), valid);
        assert_eq!(crate::pane::columns::valid(widths), valid);
        let plan = preview(&mut snapshot, &mut state, json!([{
            "op":"folder.update","pane_id":pane,"column_widths":widths
        }]));
        assert_eq!(plan.ok, valid, "{widths:?}");
        if valid {
            assert!(snapshot.respond(&mut state, &apply(&plan)).ok);
            assert_eq!(state.store.folder_preferences(pane_id).unwrap().column_widths, Some(widths));
        } else {
            assert_eq!(plan.error.unwrap().code, "INVALID_REQUEST");
        }
    }
    let removed=preview(&mut snapshot,&mut state,json!([{"op":"pane.remove","pane_id":pane}]));
    assert!(snapshot.respond(&mut state,&apply(&removed)).ok);
    assert_eq!(std::fs::read_to_string(root.path().join("keep.txt")).unwrap(),"keep");
}

#[test]
fn mixed_dpi_move_with_identical_dip_bounds_persists_and_presents_only_once() {
    let mut state = super::super::super::tests::test_state();
    let monitor = |name: &str, x, dpi| {
        let area = luciddesk_window::PixelRect { x, y: 0, width: 1920, height: 1080 };
        luciddesk_window::MonitorDescriptor {
            id: luciddesk_core::MonitorId::new(name), bounds: area, work_area: area,
            primary: x == 0, dpi,
        }
    };
    let monitors = [monitor("left", 0, 96), monitor("right", 1920, 144)];
    let panel = PanelId::new(1);
    let original = RectDip::new(1400.0, 40.0, 400.0, 240.0);
    state.workspace.panel_mut(panel).unwrap().set_rect(original);
    let key = display_layout::key(&monitors);
    state.store.save_workspace_with_folder_preferences(
        &state.workspace, Some((&key, &[(panel, original)])), &[],
    ).unwrap();
    let mut snapshot = Snapshot::new();
    for expected in [true, false] {
        let base = snapshot.versions.observe(&snapshot.instance, &state, &monitors);
        let plan: Plan = serde_json::from_value(json!({
            "protocol_version":1, "base":base,
            "operations":[{"op":"pane.geometry","pane_id":"1","monitor_id":"right",
                "x":120,"y":40,"width":400,"height":240}]
        })).unwrap();
        let preview = snapshot.plans.preview(&state, &base, &HashMap::new(), &request("plan.preview"),
            &plan, &monitors, None);
        assert_eq!(preview.data.as_ref().unwrap()["changed"], expected);
        let req = apply(&preview);
        let (reply, effect) = snapshot.plans.apply(&mut state, &base, &req,
            req.token.as_deref().unwrap(), Instant::now());
        assert_eq!(reply.data.unwrap()["changed"], expected);
        if expected {
            assert!(matches!(effect, Effect::Workspace(_, moves) if moves.contains(&panel)));
        } else {
            assert!(matches!(effect, Effect::None));
        }
        assert_eq!(state.workspace.panel(panel).unwrap().rect(), original);
        let positions: HashMap<_, _> = state.store.monitor_layout(&key).unwrap().into_iter().collect();
        assert_eq!(positions[&panel], RectDip::new(2100.0, 60.0, 600.0, 360.0));
    }
}

#[test]
fn geometry_plan_persists_layout_atomically_and_rejects_locked_or_unknown_monitors() {
    let mut state = super::super::super::tests::test_state();
    state.store.save_workspace(&state.workspace).unwrap();
    let mut snapshot = Snapshot::new();
    let monitors = luciddesk_window::enumerate_monitors();
    let monitor = monitors.first().expect("test desktop monitor");
    let op = json!({"op":"pane.geometry","pane_id":"1","monitor_id":monitor.id.as_str(),"x":30,"y":40,"width":400,"height":240});
    let count = state.store.change_count();
    let plan = preview(&mut snapshot,&mut state,json!([op.clone()]));
    assert!(plan.ok, "{plan:?}");
    assert_eq!(state.store.change_count(),count);
    let response=snapshot.respond(&mut state,&apply(&plan));
    assert!(response.ok, "{response:?}");
    let layout=state.store.monitor_layout(&display_layout::key(&monitors)).unwrap();
    let px=layout.iter().find(|(id,_)|*id==PanelId::new(1)).unwrap().1;
    let scale=monitor.dpi as f32/96.0;
    assert_eq!(px.x,monitor.work_area.x as f32+(30.0*scale).round());
    assert_eq!(state.store.load_workspace().unwrap().panel(PanelId::new(1)).unwrap().rect(),state.workspace.panel(PanelId::new(1)).unwrap().rect());
    let count=state.store.change_count();
    let noop=preview(&mut snapshot,&mut state,json!([op.clone()]));
    assert!(snapshot.respond(&mut state,&apply(&noop)).ok);
    assert_eq!(state.store.change_count(),count);
    let mut invalid=op.clone();invalid["monitor_id"]=json!("absent");
    assert!(!preview(&mut snapshot,&mut state,json!([invalid])).ok);
    state.workspace.panel_mut(PanelId::new(1)).unwrap().set_locked(true);
    let blocked=preview(&mut snapshot,&mut state,json!([op]));
    assert_eq!(blocked.error.unwrap().code,"PANE_LOCKED");
}

#[test]
fn batch_merge_and_select_persists_destination_geometry_from_earlier_operations() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let monitors = luciddesk_window::enumerate_monitors();
    let monitor = monitors.first().expect("test desktop monitor");
    let target = RectDip::new(40.0, 50.0, 400.0, 240.0);
    let (stored, physical) = super::super::geometry::convert(monitor, target).unwrap();
    let plan = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.geometry","pane_id":"1","monitor_id":monitor.id.as_str(),
            "x":target.x,"y":target.y,"width":target.width,"height":target.height},
        {"op":"pane.geometry","pane_id":"2","monitor_id":monitor.id.as_str(),
            "x":80,"y":90,"width":420,"height":260},
        {"op":"pane.update","pane_id":"1","locked":true},
        {"op":"tab.merge","pane_id":"2","into_pane_id":"1"},
        {"op":"tab.select","pane_id":"2"}
    ]));
    assert!(plan.ok, "{plan:?}");
    let result = snapshot.respond(&mut state, &apply(&plan));
    assert!(result.ok, "{result:?}");

    let workspace = state.store.load_workspace().unwrap();
    let positions: HashMap<_, _> = state.store.monitor_layout(&display_layout::key(&monitors))
        .unwrap().into_iter().collect();
    for id in [PanelId::new(1), PanelId::new(2)] {
        let panel = workspace.panel(id).unwrap();
        assert_eq!(panel.rect(), stored);
        assert!(panel.locked());
        assert_eq!(positions.get(&id), Some(&physical));
    }
    assert!(workspace.tab_visible(PanelId::new(2)));
}

#[test]
fn disabling_cli_marks_the_last_available_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = super::super::super::tests::test_state();
    state.store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    let mut snapshot = Snapshot::new();
    let plan = preview(&mut snapshot, &mut state, json!([
        {"op":"settings.update","values":{"cli.enabled":false}}
    ]));
    let req = apply(&plan);
    let (response, effect) = snapshot.respond_with_preview(&mut state, &req, None);
    assert!(matches!(effect, Effect::Settings));
    assert_eq!(response.data.unwrap()["cli_enabled"], false);
    let replay = snapshot.respond(&mut state, &req);
    assert_eq!(replay.result_for(&req).status,
        luciddesk_api::ResultStatus::Error("ACCESS_DENIED", luciddesk_api::ErrorOutcome::Unknown));
    let denied = snapshot.respond(&mut state, &request("settings.get"));
    assert_eq!(denied.error.unwrap().code, "ACCESS_DENIED");
}

#[test]
fn settings_plan_validates_before_writing_and_retains_presentation_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = super::super::super::tests::test_state();
    state.store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    let mut snapshot = Snapshot::new();
    let count = state.store.change_count();
    let invalid = preview(&mut snapshot, &mut state, json!([
        {"op":"settings.update","values":{"diagnostics.level":"trace","panel_defaults.grid_scale":0}}
    ]));
    assert!(!invalid.ok);
    let mixed = preview(&mut snapshot, &mut state, json!([
        {"op":"settings.update","values":{"diagnostics.level":"debug"}},
        {"op":"pane.create","ref":"x","title":"x"}
    ]));
    assert!(!mixed.ok);
    let plan = preview(&mut snapshot, &mut state, json!([
        {"op":"settings.update","values":{"diagnostics.level":"debug","panel_defaults.grid_scale":125}}
    ]));
    assert!(plan.ok);
    assert_eq!(state.store.change_count(), count);
    let req = apply(&plan);
    let mut response = snapshot.respond(&mut state, &req);
    assert!(response.ok);
    assert_eq!(state.store.change_count(), count + 1);
    assert_eq!(response.data.as_ref().unwrap()["presentation_status"], "pending");
    snapshot.plans.presentation_result(&mut response, Err("injected unavailable shortcut".into()));
    let retry = snapshot.respond(&mut state, &req);
    assert_eq!(serde_json::to_value(retry).unwrap(), serde_json::to_value(response).unwrap());
    assert_eq!(state.store.change_count(), count + 1);
    let noop = preview(&mut snapshot, &mut state, json!([
        {"op":"settings.update","values":{"diagnostics.level":"debug"}}
    ]));
    assert_eq!(noop.data.as_ref().unwrap()["changed"], false);
    let req = apply(&noop);
    let (response, effect) = snapshot.respond_with_preview(&mut state, &req, None);
    assert!(response.ok && matches!(effect, Effect::Settings));
    assert_eq!(response.data.unwrap()["commit_status"], "unchanged");
    let (_, replay) = snapshot.respond_with_preview(&mut state, &req, None);
    assert!(matches!(replay, Effect::None));
    assert_eq!(state.store.change_count(), count + 1);
}


#[test]
fn cli_reorder_uses_viewport_columns_for_scrolled_manual_grid() {
    let mut state = super::super::super::tests::test_state();
    let pane = PanelId::new(1);
    let g = free_layout::grid(&state.workspace, PanelId::new(1));
    let mut rect = state.workspace.panel(pane).unwrap().rect();
    rect.width = layout::PADDING * 2.0 + 2.0 * g.cell_width;
    state.workspace.panel_mut(pane).unwrap().set_rect(rect);
    state.workspace.panel_mut(pane).unwrap().set_fixed_grid(true);
    for (index, item) in state.workspace.desktop_items_mut().iter_mut().enumerate() {
        item.set_placement(DesktopPlacement::Pane { pane_id: pane, position: GridPosition::new(index as u32 * 4, 0) });
    }
    let keys = ordered(&state.workspace, pane);
    ItemIndex::new(&state.workspace, &HashMap::new()).order(&mut state.workspace, pane, &keys);
    for (index, item) in ordered_desktop_items(&state.workspace, pane).iter().enumerate() {
        assert_eq!(item.placement(), &DesktopPlacement::Pane { pane_id: pane, position: fixed_grid::position(index, 2) });
    }
}

#[test]
fn ordinary_panel_sort_is_natural_scoped_and_noop_aware() {
    let mut state = super::super::super::tests::test_state();
    for (index, item) in state.workspace.desktop_items_mut().iter_mut().enumerate() {
        item.set_display_name(["文件10", "文件2", "Other"][index]);
        item.set_placement(DesktopPlacement::Pane { pane_id: PanelId::new(if index == 2 { 2 } else { 1 }), position: GridPosition::new(index as u32, 0) });
    }
    let original = state.workspace.clone();
    let mut snapshot = Snapshot::new();
    let p = preview(&mut snapshot, &mut state, json!([{"op":"pane.sort","pane_id":"1"}]));
    assert!(p.ok, "{p:?}");
    assert_eq!(state.workspace, original);
    let sorted = snapshot.plans.pending.back().unwrap().workspace().next.clone();
    assert_eq!(ordered(&sorted, PanelId::new(1)), ordered(&original, PanelId::new(1)).into_iter().rev().collect::<Vec<_>>());
    assert_eq!(ordered(&sorted, PanelId::new(2)), ordered(&original, PanelId::new(2)));
    state.workspace = sorted;
    state.store.save_workspace(&state.workspace).unwrap();
    let count = state.store.change_count();
    let same = preview(&mut snapshot, &mut state, json!([{"op":"pane.sort","pane_id":"1"}]));
    assert_eq!(same.data.as_ref().unwrap()["changed"], false);
    assert!(snapshot.respond(&mut state, &apply(&same)).ok);
    assert_eq!(state.store.change_count(), count);
    let reversed = preview(&mut snapshot, &mut state, json!([{"op":"pane.sort","pane_id":"1","descending":true}]));
    assert!(reversed.ok);
    assert_eq!(ordered(&snapshot.plans.pending.back().unwrap().workspace().next, PanelId::new(1)), ordered(&original, PanelId::new(1)));
    state.workspace.panel_mut(PanelId::new(1)).unwrap().set_locked(true);
    assert!(preview(&mut snapshot, &mut state, json!([{"op":"pane.sort","pane_id":"1"}])).ok);
    state.workspace.panel_mut(PanelId::new(1)).unwrap().set_locked(false);
    state.workspace.panel_mut(PanelId::new(1)).unwrap().set_folder(Some(std::env::temp_dir()));
    assert!(!preview(&mut snapshot, &mut state, json!([{"op":"pane.sort","pane_id":"1"}])).ok);
}

#[test]
fn pure_sort_refreshes_the_pane_and_completes_without_explorer_sync() {
    let _sta = crate::pane::test_support::apartment();
    let mut app = super::super::super::tests::test_state();
    let pane = PanelId::new(1);
    for (column, item) in app.workspace.desktop_items_mut().iter_mut().enumerate() {
        item.set_placement(DesktopPlacement::Pane { pane_id: pane, position: GridPosition::new(column as u32, 0) });
    }
    app.store.save_workspace(&app.workspace).unwrap();
    let before = app.workspace.clone();
    let state = Rc::new(RefCell::new(app));
    create_view(&state, pane).unwrap();
    let mut snapshot = Snapshot::new();
    let mut response = {
        let mut app = state.borrow_mut();
        let plan = preview(&mut snapshot, &mut app, json!([{"op":"pane.sort","pane_id":"1","descending":true}]));
        snapshot.respond(&mut app, &apply(&plan))
    };
    assert!(response.ok, "{response:?}");
    let mut sync_calls = 0;
    snapshot.present_workspace(&state, &before, &HashSet::new(), &mut response, |_| {
        sync_calls += 1;
        Err("Explorer filter disconnected".into())
    });
    assert_eq!(sync_calls, 0);
    let data = response.data.as_ref().unwrap();
    assert_eq!(data["commit_status"], "committed");
    assert_eq!(data["presentation_status"], "applied");
    let mut lookup = request("request.get");
    lookup.id = Some(response.request_id.clone());
    let receipt = snapshot.respond(&mut state.borrow_mut(), &lookup);
    assert_eq!(receipt.data.unwrap()["result"]["data"]["presentation_status"], "applied");
    let app = state.borrow();
    let view = app.views.iter().find(|view| view.id == pane).unwrap();
    let model = view.model.borrow();
    assert_eq!(model.items.iter().map(|item| item.label.as_str()).collect::<Vec<_>>(), ["C", "B", "A"]);
}

#[test]
fn layer_failure_reports_failed_presentation_without_undoing_the_commit() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::super::tests::test_state()));
    let id = PanelId::new(1);
    create_view(&state, id).unwrap();
    let mut snapshot = Snapshot::new();
    let p = preview(&mut snapshot, &mut state.borrow_mut(),
        json!([{"op":"pane.update","pane_id":"1","always_on_top":true}]));
    let request = apply(&p);
    let mut response = snapshot.respond(&mut state.borrow_mut(), &request);
    let result = present_layer(&state, id, |hwnd, pinned| {
        assert_eq!(state.borrow_mut().views[0].window.hwnd().cast(), hwnd);
        assert!(pinned);
        false
    });
    snapshot.plans.presentation_result(&mut response, result);
    let data = response.data.unwrap();
    assert_eq!(data["commit_status"], "committed");
    assert_eq!(data["presentation_status"], "failed");
    assert!(data["presentation_error"].as_str().unwrap().contains("pane 1"));
    assert!(state.borrow().store.load_workspace().unwrap().panel(id).unwrap().always_on_top());
    assert_eq!(snapshot.respond(&mut state.borrow_mut(), &request).data.unwrap()["presentation_status"], "failed");
}

#[test]
fn workspace_presentation_reports_explorer_failure_for_membership_receipts() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::super::tests::test_state()));
    let before = state.borrow().workspace.clone();
    let mut snapshot = Snapshot::new();
    let mut response = Response::success("membership", json!({}), json!({
        "commit_status": "committed", "presentation_status": "pending",
    }));
    snapshot.plans.receipts.push_back(Receipt {
        desktop_membership: Some(hybrid::desired_membership(&state.borrow())),
        id: response.request_id.clone(),
        signature: String::new(),
        response: response.clone(),
        expires: Instant::now() + TTL,
    });
    snapshot.present_workspace(&state, &before, &HashSet::new(), &mut response, |_| Err("Explorer filter disconnected".into()));
    let data = response.data.unwrap();
    assert_eq!(data["commit_status"], "committed");
    assert_eq!(data["presentation_status"], "failed");
    assert_eq!(data["presentation_error"], "Explorer filter disconnected");
}

#[test]
fn preview_is_pure_commit_is_idempotent_and_receipt_is_queryable() {
    let mut state = super::super::super::tests::test_state();
    state.store.save_workspace(&state.workspace).unwrap();
    let before = state.workspace.clone();
    let count = state.store.change_count();
    let mut snapshot = Snapshot::new();
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.create","ref":"new","title":"整理"},{"op":"pane.update","pane_id":"1","title":"文档"}]),
    );
    assert_eq!(state.workspace, before);
    assert_eq!(state.store.change_count(), count);
    let mut req = apply(&p);
    let response = snapshot.respond(&mut state, &req);
    assert!(response.ok, "{response:?}");
    assert_eq!(state.workspace.panels().len(), 3);
    assert_eq!(
        state.workspace.panel(PanelId::new(1)).unwrap().title(),
        "文档"
    );
    let committed = state.store.change_count();
    assert!(committed > count);
    let retry = snapshot.respond(&mut state, &req);
    assert_eq!(
        serde_json::to_value(&retry).unwrap(),
        serde_json::to_value(&response).unwrap()
    );
    assert_eq!(state.store.change_count(), committed);
    let mut query = request("request.get");
    query.id = Some(req.request_id.clone());
    assert!(snapshot.respond(&mut state, &query).ok);
    // The same durable workspace with a fresh controller has lost both caches.
    // The original effect is visible even though the token is now expired.
    let mut restarted = Snapshot::new();
    let (expired, effect) = restarted.respond_with_preview(&mut state, &req, None);
    assert!(matches!(effect, Effect::None));
    assert_eq!(expired.error.as_ref().unwrap().code, "PLAN_EXPIRED");
    let view = expired.result_for(&req);
    assert_eq!(view.status, luciddesk_api::ResultStatus::Error("PLAN_EXPIRED", luciddesk_api::ErrorOutcome::Unknown));
    assert_eq!(view.recovery, Some(luciddesk_api::Recovery::InspectState));
    assert_eq!(state.store.load_workspace().unwrap().panels().len(), 3);
    req.token = Some("different".into());
    assert_eq!(
        snapshot.respond(&mut state, &req).error.unwrap().code,
        "REQUEST_ID_REUSED"
    );
    assert_eq!(state.store.change_count(), committed);
}
#[test]
fn committed_plans_release_workspace_and_preview_payload() {
    let mut state = super::super::super::tests::test_state();
    let inventory: Vec<_> = (0..512).map(|index| DesktopItem::new(
        ShellIdentity::Namespace { parsing_name: format!("memory-test:{index}") },
        format!("Item {index}"),
    )).collect();
    state.workspace.reconcile_desktop_items(inventory);
    let mut snapshot = Snapshot::new();
    for index in 0..32 {
        let preview = preview(
            &mut snapshot,
            &mut state,
            json!([{"op":"pane.update","pane_id":"1","title":format!("Group {index}")}]),
        );
        assert!(preview.data.as_ref().unwrap()["diff"].is_object());
        assert!(snapshot.plans.pending.back().unwrap().diff.is_null());
        let request = apply(&preview);
        let response = snapshot.respond(&mut state, &request);
        assert!(response.ok, "{response:?}");
        assert_eq!(
            serde_json::to_value(snapshot.respond(&mut state, &request)).unwrap(),
            serde_json::to_value(&response).unwrap(),
        );
        let second_commit = apply(&preview);
        assert_eq!(
            snapshot.respond(&mut state, &second_commit).error.unwrap().code,
            "PLAN_ALREADY_APPLIED",
        );
    }
    assert_eq!(snapshot.plans.pending.len(), 32);
    for plan in &snapshot.plans.pending {
        assert!(matches!(plan.action, PreparedAction::Applied));
        assert!(plan.refs.is_empty());
        assert!(plan.diff.is_null());
        // Applied has no payload: workspace, settings, layout and runtime data
        // cannot remain attached to a committed token.
    }
    assert_eq!(state.workspace.desktop_items().len(), 512);
    let saved = state.store.load_workspace().unwrap();
    assert_eq!(saved.panels(), state.workspace.panels());
    assert_eq!(saved.desktop_items().len(), state.workspace.desktop_items().len());
    for item in state.workspace.desktop_items() {
        assert!(saved.desktop_items().contains(item));
    }
}

#[test]
fn expired_plan_and_evicted_receipt_are_reported_without_writes() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.create","ref":"new","title":"new"}]),
    );
    let req = apply(&p);
    let count = state.store.change_count();
    snapshot.plans.pending[0].expires = Instant::now() - Duration::from_secs(1);
    assert_eq!(
        snapshot.respond(&mut state, &req).error.unwrap().code,
        "PLAN_EXPIRED"
    );
    let mut query = request("request.get");
    query.id = Some(req.request_id);
    assert_eq!(
        snapshot.respond(&mut state, &query).error.unwrap().code,
        "RESULT_UNKNOWN"
    );
    assert_eq!(state.store.change_count(), count);
}
#[test]
fn remove_requires_explicit_release_and_normalizes_only_affected_members() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    for (index, item) in state.workspace.desktop_items_mut().iter_mut().enumerate() {
        item.set_placement(DesktopPlacement::Pane {
            pane_id: PanelId::new(1),
            position: GridPosition::new(index as u32, 0),
        });
    }
    let before = state.workspace.clone();
    let count = state.store.change_count();
    let denied = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.remove","pane_id":"1"}]),
    );
    assert!(!denied.ok);
    let prepared = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.remove","pane_id":"1","release_items":true}]),
    );
    assert!(prepared.ok);
    let next = &snapshot.plans.pending.back().unwrap().workspace().next;
    assert!(next.panel(PanelId::new(1)).is_none());
    assert!(
        next.desktop_items()
            .iter()
            .all(|i| matches!(i.placement(), DesktopPlacement::FreeDesktop { .. }))
    );
    assert_eq!(state.workspace, before);
    assert_eq!(state.store.change_count(), count);
    assert_eq!(
        snapshot
            .respond(&mut state, &apply(&prepared))
            .error
            .unwrap()
            .code,
        "CAPABILITY_UNAVAILABLE"
    );
}
#[test]
fn folder_display_updates_and_invalid_batches_remain_atomic() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let id = PanelId::new(1);
    state.workspace.panel_mut(id).unwrap().set_folder(Some(std::env::temp_dir()));
    let before = state.workspace.clone();
    let changes = state.store.change_count();
    let invalid = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.update","pane_id":"1","icon_only":true},
        {"op":"pane.update","pane_id":"999","icon_size":"small"}
    ]));
    assert!(!invalid.ok);
    assert_eq!(state.workspace, before);
    assert_eq!(state.store.change_count(), changes);
    let p = preview(&mut snapshot, &mut state,
        json!([{"op":"pane.update","pane_id":"1","icon_only":true,"list_view":false}]));
    assert!(p.ok, "{p:?}");
    assert!(snapshot.respond(&mut state, &apply(&p)).ok);
    assert!(state.workspace.panel(id).unwrap().icon_display().icon_only);
    assert!(!state.workspace.panel(id).unwrap().list_view());
}
#[test]
fn icon_display_preview_is_independent_persistent_and_locked() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let id = PanelId::new(1);
    let other = state.workspace.panel(PanelId::new(2)).unwrap().icon_display();
    let before = state.workspace.panel(id).unwrap().icon_display();
    state.workspace.set_tab_groups(vec![luciddesk_core::PaneTabs {
        members: vec![id, PanelId::new(2)], active: PanelId::new(2),
    }]).unwrap();
    let p = preview(&mut snapshot, &mut state,
        json!([{"op":"pane.update","pane_id":"1","icon_only":true,"icon_size":"small","list_view":true}]));
    assert!(p.ok, "{p:?}");
    assert_eq!(state.workspace.panel(id).unwrap().icon_display(), before);
    assert!(snapshot.respond(&mut state, &apply(&p)).ok);
    let expected = luciddesk_core::IconDisplay { icon_only: true, size: luciddesk_core::IconSize::Small };
    assert_eq!(state.workspace.panel(id).unwrap().icon_display(), expected);
    assert!(state.workspace.panel(id).unwrap().list_view());
    assert!(!state.workspace.panel(PanelId::new(2)).unwrap().list_view());
    assert_eq!(state.workspace.panel(PanelId::new(2)).unwrap().icon_display(), other);
    assert_eq!(state.store.preference("panel_icon_display:1").unwrap().as_deref(), Some("true|small"));
    let restored = state.store.load_workspace().unwrap();
    assert_eq!(restored.panel(id).unwrap().icon_display(), expected);
    assert!(restored.panel(id).unwrap().list_view());
    let changes = state.store.change_count();
    let same = preview(&mut snapshot, &mut state,
        json!([{"op":"pane.update","pane_id":"1","icon_only":true,"icon_size":"small","list_view":true}]));
    let result = snapshot.respond(&mut state, &apply(&same));
    assert!(result.ok);
    assert_eq!(result.data.unwrap()["changed"], false);
    assert_eq!(state.store.change_count(), changes);
    let p = preview(&mut snapshot, &mut state,
        json!([{"op":"pane.update","pane_id":"1","icon_size":"medium"}]));
    assert!(snapshot.respond(&mut state, &apply(&p)).ok);
    assert!(state.workspace.panel(id).unwrap().icon_display().icon_only);
    state.workspace.panel_mut(id).unwrap().set_locked(true);
    let allowed = preview(&mut snapshot, &mut state,
        json!([{"op":"pane.update","pane_id":"1","icon_only":false}]));
    assert!(snapshot.respond(&mut state, &apply(&allowed)).ok);
    assert!(state.workspace.panel(id).unwrap().locked());
}
#[test]
fn options_require_explicit_unlock_and_preview_lists_shared_changes() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    state
        .workspace
        .set_tab_groups(vec![luciddesk_core::PaneTabs {
            members: vec![PanelId::new(1), PanelId::new(2)],
            active: PanelId::new(1),
        }])
        .unwrap();
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.update","pane_id":"2","locked":true,"auto_hide":true,"collapsed":true,"always_on_top":true}]),
    );
    assert!(snapshot.respond(&mut state, &apply(&p)).ok);
    for panel in state.workspace.panels() {
        assert!(
            panel.locked() && panel.auto_hide() && panel.collapsed() && panel.always_on_top()
        );
    }
    let denied = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.update","pane_id":"1","title":"blocked"}]),
    );
    assert_eq!(denied.error.unwrap().code, "PANE_LOCKED");
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.update","pane_id":"2","locked":false,"title":"unlocked"}]),
    );
    assert!(snapshot.respond(&mut state, &apply(&p)).ok);
    assert!(state.workspace.panels().iter().all(|p| !p.locked()));
}
#[test]
fn deleted_rule_target_cannot_be_reused_by_new_panes() {
    let mut state = super::super::super::tests::test_state();
    let directory = tempfile::tempdir().unwrap();
    state.store = WorkspaceStore::open(&directory.path().join("workspace.db")).unwrap();
    let reserved = next_panel_id(&state).unwrap().get();
    let rules = json!({"rules":[
        {"target_panel":reserved,"extensions":["pdf"]},
        {"target_panel":i64::MAX - 1,"extensions":["png"]}
    ]});
    state.store.save_settings(&[(hybrid::CLASSIFICATION_KEY.into(), luciddesk_storage::SettingValue::Text(
        rules.to_string()))].into_iter().collect()).unwrap();
    let mut snapshot = Snapshot::new();
    let p = preview(&mut snapshot, &mut state, json!([
        {"op":"pane.create","ref":"new","title":"New"},
        {"op":"pane.create","ref":"another","title":"Another"}
    ]));
    assert!(p.ok, "{p:?}");
    let refs = &p.data.unwrap()["provisional_refs"];
    assert_eq!(refs["new"], (reserved + 1).to_string());
    assert_eq!(refs["another"], (reserved + 2).to_string());
    assert_eq!(next_panel_id(&state).unwrap(), PanelId::new(reserved + 1));
}

#[test]
fn provisional_ids_are_not_reused_within_a_plan() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.create","ref":"discarded","title":"discarded"},{"op":"pane.remove","pane_id":"3"},{"op":"pane.create","ref":"kept","title":"kept"}]),
    );
    assert!(p.ok);
    let refs = &p.data.unwrap()["provisional_refs"];
    assert!(refs.get("discarded").is_none());
    assert_eq!(refs["kept"], "4");
}
#[test]
fn stale_plan_and_invalid_batch_never_write() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let count = state.store.change_count();
    let original = state.workspace.clone();
    let invalid = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.create","ref":"new","title":"test"},{"op":"pane.update","pane_id":"999","title":"missing"}]),
    );
    assert!(!invalid.ok);
    assert_eq!(state.workspace, original);
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.update","pane_id":"1","title":"CLI"}]),
    );
    state
        .workspace
        .panel_mut(PanelId::new(1))
        .unwrap()
        .set_title("GUI");
    assert_eq!(
        snapshot.respond(&mut state, &apply(&p)).error.unwrap().code,
        "CONFLICT"
    );
    assert_eq!(state.store.change_count(), count);
}
#[test]
fn no_op_and_disconnected_membership_do_not_write() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let count = state.store.change_count();
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.update","pane_id":"1","title":"Group 1"}]),
    );
    assert_eq!(
        snapshot.respond(&mut state, &apply(&p)).data.unwrap()["changed"],
        false
    );
    let items = snapshot
        .respond(&mut state, &request("workspace.get"))
        .data
        .unwrap()["items"]
        .clone();
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"item.assign","pane_id":"2","item_ids":[items[0]["id"]]}]),
    );
    assert_eq!(
        snapshot.respond(&mut state, &apply(&p)).error.unwrap().code,
        "CAPABILITY_UNAVAILABLE"
    );
    assert_eq!(state.store.change_count(), count);
}
#[test]
fn locked_panes_allow_content_changes_but_preserve_title_and_geometry() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    for id in [PanelId::new(1), PanelId::new(2)] {
        state.workspace.panel_mut(id).unwrap().set_locked(true);
    }
    let before = state.workspace.panels().to_vec();
    let data = snapshot.respond(&mut state, &request("workspace.get"));
    let item = data.data.as_ref().unwrap()["items"][0]["id"].clone();
    for op in [
        json!({"op":"item.assign","pane_id":"2","item_ids":[item.clone()]}),
        json!({"op":"item.release","item_ids":[item]}),
        json!({"op":"pane.sort","pane_id":"1"}),
        json!({"op":"pane.update","pane_id":"1","auto_compact":false}),
        json!({"op":"pane.update","pane_id":"1","align_icons_to_grid":false}),
        json!({"op":"pane.update","pane_id":"1","icon_only":true,"icon_size":"large"}),
    ] {
        let plan = preview(&mut snapshot, &mut state, json!([op]));
        assert!(plan.ok, "{plan:?}");
        state.workspace = snapshot.plans.pending.back().unwrap().workspace().next.clone();
        state.store.save_workspace(&state.workspace).unwrap();
    }
    for original in before {
        let panel = state.workspace.panel(original.id()).unwrap();
        assert!(panel.locked());
        assert_eq!(panel.title(), original.title());
        assert_eq!(panel.rect(), original.rect());
    }
    for op in [
        json!({"op":"pane.update","pane_id":"1","title":"blocked"}),
        json!({"op":"pane.fit","pane_id":"1","icon_columns":1}),
    ] {
        assert_eq!(preview(&mut snapshot, &mut state, json!([op])).error.unwrap().code, "PANE_LOCKED");
    }
}

#[test]
fn assignment_preserves_unrelated_locked_pane_and_reorder_checks_membership() {
    let mut state = super::super::super::tests::test_state();
    let mut snapshot = Snapshot::new();
    let pane = PanelId::new(2);
    state.workspace.desktop_items_mut()[2].set_placement(DesktopPlacement::Pane {
        pane_id: pane,
        position: GridPosition::new(9, 3),
    });
    state.workspace.panel_mut(pane).unwrap().set_locked(true);
    let original = state.workspace.clone();
    let data = snapshot.respond(&mut state, &request("workspace.get"));
    let items = &data.data.as_ref().unwrap()["items"];
    let plan:Plan=serde_json::from_value(json!({"protocol_version":1,"base":data.context,"operations":[{"op":"pane.create","ref":"new","title":"new"},{"op":"item.assign","pane_ref":"new","item_ids":[items[0]["id"]]}]})).unwrap();
    let prepared = prepare(&state, &plan, &snapshot.item_ids, &luciddesk_window::enumerate_monitors(), None).unwrap();
    assert_eq!(
        prepared.workspace().next.desktop_items()[2],
        original.desktop_items()[2]
    );
    assert_eq!(state.workspace, original);
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"item.reorder","pane_id":"1","item_ids":[items[0]["id"],items[0]["id"]]}]),
    );
    assert!(!p.ok);
    let p = preview(
        &mut snapshot,
        &mut state,
        json!([{"op":"pane.update","pane_id":"2","title":"locked"}]),
    );
    assert_eq!(p.error.unwrap().code, "PANE_LOCKED");
}
#[test]
fn cli_release_and_assignment_preserve_fixed_grid_holes() {
    let mut state = super::super::super::tests::test_state();
    let id = PanelId::new(1);
    fixed_grid::toggle(&mut state.workspace, id).unwrap();
    let entries: Vec<_> = super::super::super::ordered_desktop_items(&state.workspace,id).iter().map(|i| i.identity().persistent_key()).collect();
    fixed_grid::place(&mut state.workspace,id,&entries[..1],GridPosition::new(1,4));
    let mut snapshot = Snapshot::new();
    snapshot.respond(&mut state,&request("workspace.get"));
    let released = snapshot.item_ids[&entries[1]].clone();
    let p=preview(&mut snapshot,&mut state,json!([{"op":"item.release","item_ids":[released]}]));
    assert!(p.ok,"{p:?}");
    let next=snapshot.plans.pending.back().unwrap().workspace().next.clone();
    assert!(matches!(next.desktop_items().iter().find(|i|i.identity().persistent_key()==entries[0]).unwrap().placement(),DesktopPlacement::Pane{position,..} if *position==GridPosition::new(1,4)));
    state.workspace=next;
    let p=preview(&mut snapshot,&mut state,json!([{"op":"item.assign","pane_id":"1","item_ids":[released]}]));
    assert!(p.ok,"{p:?}");
    let next=&snapshot.plans.pending.back().unwrap().workspace().next;
    assert!(matches!(next.desktop_items().iter().find(|i|i.identity().persistent_key()==entries[0]).unwrap().placement(),DesktopPlacement::Pane{position,..} if *position==GridPosition::new(1,4)));
}

#[test]
fn explicit_free_reorder_materializes_coordinates() {
    let mut state=crate::pane::tests::test_state();let id=PanelId::new(1);
    fixed_grid::toggle(&mut state.workspace,id).unwrap();
    free_layout::toggle(&mut state.workspace,id).unwrap();
    let mut keys=ordered(&state.workspace,id);keys.reverse();
    ItemIndex::new(&state.workspace, &HashMap::new()).order(&mut state.workspace,id,&keys);
    let positions:Vec<_>=state.workspace.desktop_items().iter().map(|i|i.pane_position().unwrap()).collect();
    let mut g=free_layout::grid(&state.workspace, PanelId::new(1));g.cell_width*=1.5;g.cell_height*=1.5;
    for (i,p) in state.workspace.desktop_items().iter().zip(positions) { assert_eq!(free_layout::point(i,g),p); }
    state.store.save_workspace(&state.workspace).unwrap();
    assert_eq!(state.store.load_workspace().unwrap().desktop_items()[0].pane_position(),state.workspace.desktop_items()[0].pane_position());
}
