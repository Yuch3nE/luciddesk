use super::*;
use luciddesk_api::{FolderColumn, FolderPage, MAX_FOLDER_PAGE_LIMIT, MAX_FRAME};
use luciddesk_storage::FolderPreferences;
use serde_json::Value;

pub(super) fn path(raw: &str) -> Result<std::path::PathBuf, String> {
    let path = Path::new(raw);
    if raw.contains(['\0', '\n', '\r']) || !path.is_absolute() {
        return Err("folder path must be absolute".into());
    }
    let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !path.is_dir() {
        return Err("folder path is not a directory".into());
    }
    Ok(path)
}
// Operation validation has checked membership and uniqueness. Only the UI
// layer knows the storage bit order.
pub(super) fn mask(visible: &[FolderColumn]) -> u8 {
    visible.iter().fold(0, |bits, &column| bits | columns::bit(column))
}
pub(super) fn preferences(p: &FolderPreferences) -> serde_json::Value {
    let sort = columns::ORDER[usize::from(p.sort_column)];
    let visible: Vec<_> = columns::ORDER.into_iter()
        .filter(|&column| p.visible_columns & columns::bit(column) != 0)
        .collect();
    json!({
        "sort_column": sort,
        "descending": p.descending,
        "column_widths": p.column_widths,
        "column_order": columns::ORDER,
        "visible_columns": visible,
        "inherit_columns": p.inherit_columns,
    })
}
fn snapshot(s: &PaneApp, id: PanelId, measure_height: bool) -> Result<(Value, Option<&folder::Source>), String> {
    let panel = s
        .workspace
        .panel(id)
        .filter(|p| p.folder().is_some())
        .ok_or("folder panel does not exist")?;
    let prefs = s.store.folder_preferences(id).map_err(|e| e.to_string())?;
    let source = s.folders.get(&id);
    let runtime = s.views.iter().find(|view| view.id == id).map(|view| {
        let model = view.model.borrow();
        json!({
            "list_view": model.list_view,
            "sort_column_index": model.folder_sort.0,
            "descending": model.folder_sort.1,
            "column_widths": model.folder_columns,
            "visible_columns_mask": model.folder_visible_columns,
            "inherit_columns": model.folder_columns_inherited,
        })
    });
    let mut data = json!({
        "pane_id": id.get().to_string(),
        "root_path": panel.folder(),
        "list_view": panel.list_view(),
        "content_revision": source.map(|source| source.content_revision.to_string()),
        "current_path": source.map(|source| &source.path),
        "loading": source.is_some_and(|source| source.loading),
        "available": source.is_some(),
        "error": source.and_then(|source| source.status.as_deref()),
        "can_navigate": source.map(|source| source.navigation()),
        "inventory_source": "current_app_snapshot",
    });
    data["content_layout"] = super::content_layout::live_query(s, id, measure_height);
    data["preferences"] = preferences(&prefs);
    data["runtime"] = runtime.unwrap_or(Value::Null);
    Ok((data, source))
}

fn item_value(item: &Item) -> Value {
    json!({
        "display_name": item.label,
        "path": item.identity.file_system_path(),
        "is_folder": item.details.folder,
        "kind": item.details.kind.as_ref(),
        "size": item.details.size,
    })
}

pub(super) fn status(s: &PaneApp, id: PanelId) -> Result<Value, String> {
    snapshot(s, id, false).map(|(data, _)| data)
}

pub(super) fn query(s: &PaneApp, id: PanelId) -> Result<Value, String> {
    let (mut data, source) = snapshot(s, id, true)?;
    if let Some(source) = source {
        source.query_types();
    }
    let items = source.map(|source| source.items.iter().map(item_value).collect()).unwrap_or_else(Vec::new);
    data["items"] = Value::Array(items);
    Ok(data)
}

type PageError = (&'static str, String);

pub(super) fn query_page(s: &PaneApp, id: PanelId, instance: &str, request: &FolderPage) -> Result<Value, PageError> {
    let (mut data, source) = snapshot(s, id, false).map_err(|error| ("NOT_FOUND", error))?;
    let ready = source.filter(|source| !source.loading && source.status.is_none());
    let snapshot = ready.map(|source| format!("{instance}:{}:{}", id.get(), source.content_revision));
    let items = ready.map(|source| source.items.as_slice()).unwrap_or_default();
    let (items, page) = page_values(items, snapshot.as_deref(), request)?;
    data["items"] = Value::Array(items);
    data["page"] = page;
    Ok(data)
}

fn page_values(items: &[Item], snapshot: Option<&str>, request: &FolderPage) -> Result<(Vec<Value>, Value), PageError> {
    let (offset, limit) = match request.cursor.as_deref() {
        Some(cursor) => {
            let (cursor_snapshot, offset, limit) = read_cursor(cursor)
                .ok_or_else(|| ("INVALID_REQUEST", "invalid folder page cursor".into()))?;
            if snapshot != Some(cursor_snapshot) || offset >= items.len() {
                return Err(("CONFLICT", "folder snapshot changed; start again without a cursor".into()));
            }
            (offset, request.limit.unwrap_or(limit))
        }
        None => (0, request.limit.expect("validated first page limit")),
    };

    // Leave room for the envelope, directory paths and pane metadata.
    let values = items[offset..].iter().take(usize::from(limit)).map(item_value);
    let page_items = bounded_page(values, MAX_FRAME / 2);
    if page_items.is_empty() && offset < items.len() {
        return Err(("RESULT_TOO_LARGE", "folder item exceeds the page byte limit".into()));
    }
    let next = offset + page_items.len();
    let next_cursor = snapshot.filter(|_| next < items.len()).map(|snapshot| format!("{snapshot}:{next}:{limit}"));
    let page = json!({"offset": offset, "limit": limit, "total": items.len(), "next_cursor": next_cursor});
    Ok((page_items, page))
}

fn read_cursor(cursor: &str) -> Option<(&str, usize, u16)> {
    let (position, limit) = cursor.rsplit_once(':')?;
    let (snapshot, offset) = position.rsplit_once(':')?;
    let (instance_and_panel, revision) = snapshot.rsplit_once(':')?;
    let (instance, panel) = instance_and_panel.split_once(':')?;
    if instance.is_empty() || panel.parse::<u64>().ok()? == 0 || revision.parse::<u64>().ok()? == 0 {
        return None;
    }
    let offset: usize = offset.parse().ok()?;
    let limit = limit.parse().ok()?;
    (offset > 0 && (1..=MAX_FOLDER_PAGE_LIMIT).contains(&limit)).then_some((snapshot, offset, limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_and_saved_folder_roots_produce_shell_parseable_children() {
        let _sta = crate::pane::test_support::apartment();
        let dir = tempfile::tempdir().unwrap();
        let long = dir.path().join("a".repeat(130)).join("b".repeat(130));
        std::fs::create_dir_all(&long).unwrap();
        for root in [dir.path(), long.as_path()] {
            check_saved_folder(root);
        }
    }

    fn check_saved_folder(root: &Path) {
        let child = root.join("示例 1.txt");
        std::fs::write(&child, "fixture").unwrap();
        let stored = root.canonicalize().unwrap();
        let live = path(root.to_str().unwrap()).unwrap();
        let id = PanelId::new(1);
        let mut app = crate::pane::tests::test_state();
        app.workspace.panel_mut(id).unwrap().set_folder(Some(stored.clone()));
        app.store.save_workspace(&app.workspace).unwrap();
        app.workspace = app.store.load_workspace().unwrap();
        let changes = app.store.change_count();
        folder::ensure(&mut app, id).unwrap();
        let current = &app.folders[&id].path;
        assert_eq!(current, &live);
        assert_eq!(app.workspace.panel(id).unwrap().folder(), Some(stored.as_path()));
        assert_eq!(app.store.change_count(), changes);

        let file = child.canonicalize().unwrap();
        let item = luciddesk_shell::enumerate_folder(current).unwrap().into_iter()
            .find(|entry| entry.identity.file_system_path() == Some(&file))
            .expect("the scanned entry must retain its full filesystem path");
        luciddesk_shell::shell_item(&item.identity).unwrap();
    }

    fn item(name: &str, path: std::path::PathBuf) -> Item {
        Item {
            identity: ShellIdentity::from_path(path),
            label: name.into(),
            details: Default::default(),
            image: None,
        }
    }

    #[test]
    fn refresh_status_stays_small_when_folder_listing_exceeds_the_wire_limit() {
        let root = tempfile::tempdir().unwrap();
        let id = PanelId::new(1);
        let mut app = crate::pane::tests::test_state();
        let panel = app.workspace.panel_mut(id).unwrap();
        panel.set_folder(Some(root.path().into()));
        panel.set_list_view(true);
        app.store.save_workspace(&app.workspace).unwrap();
        folder::ensure(&mut app, id).unwrap();
        let source = app.folders.get_mut(&id).unwrap();
        source.loading = false;
        let mut directory = root.path().to_path_buf();
        for _ in 0..4 {
            directory.push("界".repeat(240));
        }
        source.items = (0..1600).map(|index| {
            let name = format!("{index}.txt");
            item(&name, directory.join(&name))
        }).collect();
        let listing = query(&app, id).unwrap();
        assert!(serde_json::to_vec(&listing).unwrap().len() > MAX_FRAME);

        let state = Rc::new(RefCell::new(app));
        let result = super::super::transient::execute(
            &state,
            luciddesk_api::Operation::FolderRefresh { pane_id: "1".into() },
        ).unwrap();
        assert!(serde_json::to_vec(&result).unwrap().len() < MAX_FRAME / 2);
        assert_eq!(result["current_path"], json!(root.path()));
        assert_eq!(result["loading"], true);
        assert!(result["content_revision"].is_string());
        assert!(result.get("items").is_none());
    }

    #[test]
    fn long_paths_shorten_a_page_without_dropping_the_next_item() {
        let mut directory = std::path::PathBuf::from(r"C:\root");
        for _ in 0..104 {
            directory.push("界".repeat(240));
        }
        let items: Vec<_> = (0..38).map(|index| {
            let name = format!("{index}.txt");
            item(&name, directory.join(&name))
        }).collect();
        let snapshot = Some("app:1:2");
        let (first, page) = page_values(&items, snapshot, &FolderPage { limit: Some(500), cursor: None }).unwrap();
        assert!(!first.is_empty() && first.len() < items.len());
        assert!(serde_json::to_vec(&first).unwrap().len() <= MAX_FRAME / 2);
        let cursor = page["next_cursor"].as_str().unwrap().to_owned();
        let (rest, next) = page_values(&items, snapshot, &FolderPage { limit: None, cursor: Some(cursor) }).unwrap();
        assert_eq!(next["offset"], first.len());
        assert!(next["next_cursor"].is_null());
        let names: Vec<_> = first.iter().chain(&rest).map(|item| item["display_name"].as_str().unwrap()).collect();
        assert_eq!(names, items.iter().map(|item| item.label.as_str()).collect::<Vec<_>>());
    }

    #[test]
    fn cursors_are_scoped_to_a_pane_instance_and_ready_snapshot() {
        let items = [item("one", "one".into()), item("two", "two".into())];
        let request = FolderPage { limit: None, cursor: Some("app:1:2:1:1".into()) };
        let (last, page) = page_values(&items, Some("app:1:2"), &request).unwrap();
        assert_eq!(last[0]["display_name"], "two");
        assert!(page["next_cursor"].is_null());
        for stale in [None, Some("app:1:3"), Some("app:2:2"), Some("restart:1:2")] {
            assert_eq!(page_values(&items, stale, &request).unwrap_err().0, "CONFLICT");
        }
        let bad = FolderPage { limit: None, cursor: Some("app:1:2:no:1".into()) };
        assert_eq!(page_values(&items, Some("app:1:2"), &bad).unwrap_err().0, "INVALID_REQUEST");
    }

    #[test]
    fn folder_get_keeps_legacy_reads_and_rejects_cursors_after_sorting() {
        let root = tempfile::tempdir().unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(root.path().join(name), "fixture").unwrap();
        }
        let id = PanelId::new(1);
        let mut state = crate::pane::tests::test_state();
        let panel = state.workspace.panel_mut(id).unwrap();
        panel.set_folder(Some(root.path().into()));
        panel.set_list_view(false);
        state.store.save_workspace(&state.workspace).unwrap();
        folder::ensure(&mut state, id).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while state.folders[&id].loading {
            folder::poll(&mut state);
            assert!(Instant::now() < deadline, "folder did not load");
            std::thread::sleep(Duration::from_millis(10));
        }

        let changes = state.store.change_count();
        let mut server = Snapshot::new();
        let mut request: Request = serde_json::from_value(json!({
            "protocol_version":1, "request_id":"folder", "command":"folder.get", "id":"1"
        })).unwrap();
        let legacy = server.respond(&mut state, &request).data.unwrap();
        assert!(legacy.get("page").is_none());
        assert_eq!(legacy["items"].as_array().unwrap().len(), 3);
        assert!(legacy["content_layout"]["required_height_dip"].is_number());
        request.folder_page = Some(FolderPage { limit: Some(1), cursor: None });
        let first = server.respond(&mut state, &request).data.unwrap();
        assert_eq!(first["items"][0], legacy["items"][0]);
        assert_eq!(first["content_layout"]["ready"], true);
        assert!(first["content_layout"]["required_height_dip"].is_null());
        assert_eq!(first["page"]["total"], 3);
        let cursor = first["page"]["next_cursor"].as_str().unwrap().to_owned();
        request.folder_page = Some(FolderPage { limit: Some(2), cursor: Some(cursor) });
        let next = server.respond(&mut state, &request).data.unwrap();
        assert_eq!(next["page"]["offset"], 1);
        assert_eq!(next["items"].as_array().unwrap(), &legacy["items"].as_array().unwrap()[1..]);
        assert!(next["page"]["next_cursor"].is_null());
        assert_eq!(changes, state.store.change_count());

        folder::set_sort(&mut state, id, (0, true)).unwrap();
        let stale = server.respond(&mut state, &request);
        assert_eq!(stale.error.unwrap().code, "CONFLICT");
    }
}
