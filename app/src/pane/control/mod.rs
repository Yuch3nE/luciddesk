//! CLI dispatcher. Requests use a dedicated message, not the maintenance wake.
mod plans;
mod backups;
#[cfg(test)]
mod scenarios;
mod sort_metadata;
mod settings;
mod geometry;
mod content_layout;
mod tab_plan;
mod folders;
mod organize;
mod transient;
mod font_catalog;
mod startup;
mod versions;
use super::*;
use luciddesk_api::{Request, Response};
use serde_json::{Value, json};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
fn panel_id(raw: &str) -> Result<PanelId, String> {
    luciddesk_api::panel_id(raw)
        .map(PanelId::new)
        .ok_or_else(|| "invalid panel ID".into())
}

// Move already constructed subtrees into the reply without serializing them again.
fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in fields {
        map.insert(key.to_owned(), value);
    }
    Value::Object(map)
}

pub(super) fn enabled(store: &WorkspaceStore) -> bool {
    // Preferences are cached in memory; requests do not read configuration files.
    store.preference("cli_enabled").is_ok_and(|value| value.as_deref() != Some("false"))
}

const READY: u32 = WM_APP + 0x4c3;

// Count encoded bytes including a separator, reusing one buffer for the page.
pub(super) fn bounded_page(values: impl Iterator<Item = Value>, budget: usize) -> Vec<Value> {
    let mut buffer = Vec::new();
    let mut bytes = 0;
    values.take_while(|value| {
        buffer.clear();
        serde_json::to_writer(&mut buffer, value).expect("JSON value serializes to bytes");
        bytes += buffer.len() + 1;
        bytes <= budget
    }).collect()
}

struct Pending {
    request: Request,
    reply: mpsc::SyncSender<Response>,
    expires: Instant,
}
struct Admission<'a> {
    base: luciddesk_api::Context,
    monitors: Vec<luciddesk_window::MonitorDescriptor>,
    command: luciddesk_api::Command<'a>,
}

struct Snapshot {
    instance: String,
    item_ids: HashMap<String, String>,
    next_item: u64,
    versions: versions::Versions,
    plans: plans::Plans,
    fonts: font_catalog::Catalog,
    startup: startup::Control,
    backups: backups::Control,
}
impl Snapshot {
    fn new() -> Self {
        Self {
            instance: luciddesk_api::request_id(),
            item_ids: HashMap::new(),
            next_item: 0,
            versions: versions::Versions::default(),
            plans: plans::Plans::default(),
            fonts: font_catalog::Catalog::default(),
            startup: startup::Control::default(),
            backups: backups::Control::default(),
        }
    }

    fn present_workspace(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        before: &Workspace,
        physical_moves: &std::collections::HashSet<PanelId>,
        response: &mut Response,
        sync_desktop: impl FnOnce(&mut PaneApp) -> Result<(), String>,
    ) {
        let view_result = present(state, before);
        let desktop_result = if self.plans.awaits_desktop(&response.request_id) {
            sync_desktop(&mut state.borrow_mut())
        } else {
            Ok(())
        };
        let geometry_result = geometry::present(state, before, physical_moves);
        self.plans.presentation_result(response, view_result.and(desktop_result).and(geometry_result));
    }

    fn poll_startup(&mut self, state: &PaneApp) {
        if !self.startup.needs_poll() {
            return;
        }
        if let Some((id, data)) = self.startup.poll() {
            self.plans.system_result(&id, data);
        }
        // The worker published the OS state before completing. Redraw from
        // that snapshot without issuing a second query or stealing focus.
        if !self.startup.needs_poll() && let Some(settings) = &state.settings {
            super::window::common::invalidate(settings.hwnd().cast());
        }
    }

    fn admit<'a>(&mut self, state: &PaneApp, request: &'a Request)
        -> Result<Admission<'a>, Response>
    {
        let fail = |code, message| Err(Response::failure(&request.request_id, code, message));
        if !enabled(&state.store) {
            return fail("ACCESS_DENIED", "CLI control is disabled. Open Settings > General > Automation and turn on Allow CLI and Agent control.");
        }
        if request.protocol_version != luciddesk_api::VERSION {
            return fail("PROTOCOL_MISMATCH", "supported protocol version is 1");
        }
        let command = match luciddesk_api::Command::try_from(request) {
            Ok(command) => command,
            Err(error) => return fail("INVALID_REQUEST", error),
        };
        let directory = state.runtime.as_ref().and_then(|r| r.path.parent());
        if let Some(expected) = &request.data_dir {
            let actual = directory.and_then(|p| std::fs::canonicalize(p).ok());
            let expected = std::fs::canonicalize(expected).ok();
            if actual.is_none() || expected.is_none() || actual != expected {
                return fail(
                    "DATA_DIR_MISMATCH",
                    "connected GUI uses a different data directory",
                );
            }
        }
        self.plans.refresh_desktop(state);
        self.poll_startup(state);
        let monitors = luciddesk_window::enumerate_monitors();
        let base = self.versions.observe(&self.instance, state, &monitors);
        Ok(Admission { base, monitors, command })
    }

    #[cfg(test)]
    fn respond(&mut self, state: &mut PaneApp, request: &Request) -> Response {
        self.respond_with_preview(state, request, None).0
    }

    fn respond_with_preview(&mut self, state: &mut PaneApp, request: &Request,
        staged: Option<backups::PreviewResult>) -> plans::Reply {
        let fail = |code, message: &str| (Response::failure(&request.request_id, code, message), plans::Effect::None);
        use luciddesk_api::{Command, ItemFilter, PlanCommand};
        let Admission { base, monitors, command } = match self.admit(state, request) {
            Ok(verified) => verified,
            Err(error) => return (error, plans::Effect::None),
        };
        let directory = state.runtime.as_ref().and_then(|r| r.path.parent());
        let data = match command {
            Command::Plan(action) => {
                if matches!(action, PlanCommand::Preview(_)) {
                    self.visit_items_with_ids(&state.workspace, |_, _| {});
                }
                return self.plans.handle(state, &base, &self.item_ids, (request, action), &monitors, staged);
            }
            Command::BackupList => match backups::query(state) { Ok(value)=>value, Err(error)=>return fail("CAPABILITY_UNAVAILABLE", &error) },
            Command::StartupGet => self.startup.query(),
            Command::FontList => self.fonts.query(),
            Command::MonitorList => geometry::monitors(&monitors),
            Command::SearchGet(id, page) => {
                match transient::search_snapshot(state, PanelId::new(id), page) {
                    Ok(value) => value,
                    Err((code, error)) => return fail(code, &error),
                }
            }

            Command::FolderGet(id, page) => {
                let id = PanelId::new(id);
                let result = match page {
                    Some(page) => folders::query_page(state, id, &self.instance, page),
                    None => folders::query(state, id).map_err(|error| ("NOT_FOUND", error)),
                };
                match result {
                    Ok(value) => value,
                    Err((code, error)) => return fail(code, &error),
                }
            }
            Command::OrganizePreview => match organize::preview(state) {
                Ok(value) => value,
                Err(error) => return fail("CAPABILITY_UNAVAILABLE", &error),
            },

            Command::SettingsGet => {
                let values = match state.store.settings() {
                    Ok(values) => values,
                    Err(error) => return fail("CAPABILITY_UNAVAILABLE", &error.to_string()),
                };
                let values = settings::values(values);
                let workspace_values = match settings::workspace_values(&state.store) {
                    Ok(values) => values,
                    Err(error) => return fail("CAPABILITY_UNAVAILABLE", &error),
                };
                object([
                    ("scope", "application_config".into()),
                    ("values", Value::Object(values)),
                    ("workspace_values", Value::Object(workspace_values)),
                    ("runtime", settings::runtime(state)),
                ])
            }
            Command::Status => {
                json!({"application_version":env!("CARGO_PKG_VERSION"), "data_dir":directory, "desktop_connected":state.session.as_ref().is_some_and(hybrid::is_alive), "desktop_sync_status":hybrid::membership_status(state), "workspace_save_pending":hybrid::workspace_save_pending(state), "desktop_diagnostic":luciddesk_explorer::filter::desktop_filter_diagnostics(), "read_only":false})
            }
            Command::Capabilities => {
                json!({
                    "commands": luciddesk_api::COMMANDS,
                    "plan_operations": luciddesk_api::OPERATIONS,
                    "command_metadata": luciddesk_api::discovery::online_catalog(),
                    "protocol_version": luciddesk_api::VERSION,
                    "max_frame_bytes": luciddesk_api::MAX_FRAME,
                    "writes": true, "plans": true, "concurrency_tokens": true,
                    "backup": {
                        "operations": ["create", "export", "restore"], "overwrite": false,
                        "max_source_bytes": null, "restore_source": "frozen_at_preview"
                    },
                    "pane_geometry": true, "pane_sort_columns": columns::ORDER,
                    "pane_arrangement": true, "item_position": true,
                    "pane_display": {
                        "kinds": ["desktop", "folder"], "fields": ["list_view", "icon_only", "icon_size"],
                        "icon_sizes": ["small", "medium", "large"], "scope": "pane"
                    },
                    "content_layout": {
                        "kinds": ["desktop", "folder"], "arrange_anchor": "top_right",
                        "gap_px": snap::gap_px(), "icon_columns_min": 1, "icon_columns_max": 64
                    },
                    "folder_pagination": {"max_limit": luciddesk_api::MAX_FOLDER_PAGE_LIMIT},
                    "search_pagination": {"max_limit": luciddesk_api::MAX_PAGE_LIMIT, "status_limit": 0},
                    "item_ids": "opaque-instance-scoped", "schema_version": 1
                })
            }
            Command::PaneGet(id) => {
                let Some(panel) = state.workspace.panel(PanelId::new(id)) else {
                    return fail("NOT_FOUND", "panel does not exist");
                };
                pane_value(state, panel, &monitors)
            }
            Command::PaneList => object([("panes", Value::Array(pane_values(state, &monitors)))]),
            Command::ItemList(filter) => {
                let pane = match filter {
                    ItemFilter::Pane(id) => {
                        let Some(panel) = state.workspace.panel(PanelId::new(id)) else {
                            return fail("NOT_FOUND", "panel does not exist");
                        };
                        Some(panel.id())
                    }
                    ItemFilter::All | ItemFilter::Unassigned => None,
                };
                object([
                    ("items", Value::Array(self.item_values(&state.workspace, pane, matches!(filter, ItemFilter::Unassigned)))),
                    ("inventory_source", "current_app_snapshot".into()),
                ])
            }
            Command::WorkspaceGet => object([
                ("panes", Value::Array(pane_values(state, &monitors))),
                ("tabs", Value::Array(tab_values(&state.workspace))),
                ("items", Value::Array(self.item_values(&state.workspace, None, false))),
                ("inventory_source", "current_app_snapshot".into()),
            ]),
        };
        (Response::success(&request.request_id, json!(base), data), plans::Effect::None)
    }

    fn finish_effect(&mut self, state: &Rc<RefCell<PaneApp>>, (mut response, effect): plans::Reply) -> Response {
        use plans::Effect;
        match effect {
            Effect::None => {}
            Effect::Workspace(before, moves) => {
                self.present_workspace(state, &before, &moves, &mut response, hybrid::sync);
            }
            Effect::Settings => self.plans.presentation_result(&mut response, settings::present(state)),
            Effect::Backup(prepared) => {
                let data = self.backups.apply(state, &response.request_id, *prepared);
                response = self.plans.system_result(&response.request_id, data).unwrap();
            }
            Effect::Runtime(luciddesk_api::Operation::StartupSet { enabled, expected_status }) => {
                let data = self.startup.apply(&response.request_id, enabled, &expected_status);
                response = self.plans.system_result(&response.request_id, data).unwrap();
            }
            Effect::Runtime(action) => {
                let prior = transient::fingerprint(&state.borrow());
                let result = transient::execute(state, action);
                let data = response.data.as_mut().unwrap();
                data["changed"] = json!(prior != transient::fingerprint(&state.borrow()));
                let result = result.map(|value| data["runtime_result"] = value);
                self.plans.presentation_result(&mut response, result);
            }
        }
        response
    }

    fn visit_items_with_ids(
        &mut self,
        workspace: &Workspace,
        mut visit: impl FnMut(&DesktopItem, &str),
    ) {
        let mut live = std::collections::HashSet::with_capacity(workspace.desktop_items().len());
        for item in workspace.desktop_items() {
            let key = item.identity().persistent_key();
            live.insert(key.clone());
            let id = self.item_ids.entry(key).or_insert_with(|| {
                self.next_item += 1;
                format!("{}-item-{}", self.instance, self.next_item)
            });
            visit(item, id);
        }
        self.item_ids.retain(|key, _| live.contains(key));
    }

    fn item_values(
        &mut self,
        workspace: &Workspace,
        pane: Option<PanelId>,
        unassigned: bool,
    ) -> Vec<serde_json::Value> {
        use luciddesk_core::DesktopPlacement;

        let mut values = Vec::new();
        self.visit_items_with_ids(workspace, |item, id| {
            let placement = match item.placement() {
                DesktopPlacement::Pane { pane_id, position } if !unassigned && pane.is_none_or(|requested| requested == *pane_id) => {
                    let mut fields = placement_fields(*pane_id, *position, item.pane_position());
                    fields["kind"] = "pane".into();
                    fields
                }
                DesktopPlacement::FreeDesktop { .. } if pane.is_none() => json!({"kind": "desktop"}),
                _ => return,
            };
            values.push(object([
                ("id", id.into()),
                ("display_name", item.display_name().into()),
                ("path", json!(item.identity().file_system_path())),
                ("placement", placement),
            ]));
        });
        values
    }
}


fn placement_fields(id: PanelId, position: GridPosition, point: Option<luciddesk_core::PointDip>) -> Value {
    object([
        ("pane_id", id.get().to_string().into()),
        ("column", position.column.into()),
        ("row", position.row.into()),
        ("position_dip", point.map_or(Value::Null, |p| json!({"x": p.x, "y": p.y}))),
    ])
}

fn tab_values(workspace: &Workspace) -> Vec<Value> {
    workspace.tab_groups().iter().map(|group| object([
        ("active", group.active.get().to_string().into()),
        ("members", Value::Array(group.members.iter().map(|id| id.get().to_string().into()).collect())),
    ])).collect()
}

// Plan previews contain only persisted fields, never live window state.
fn pane_fields(panel: &Panel) -> serde_json::Value {
    json!({
        "id": panel.id().get().to_string(), "title": panel.title(), "folder_path": panel.folder(),
        "locked": panel.locked(), "auto_hide": panel.auto_hide(),
        "manual_collapsed": panel.collapsed(), "always_on_top": panel.always_on_top(),
        "list_view": panel.list_view(), "icon_only": panel.icon_display().icon_only,
        "icon_size": panel.icon_display().size.name(),
        "view_inheritance": panel.view_inheritance(),
        "auto_compact": !panel.fixed_grid(), "align_icons_to_grid": !panel.free_layout(),
    })
}

fn pane_values(state: &PaneApp, monitors: &[luciddesk_window::MonitorDescriptor]) -> Vec<serde_json::Value> {
    state.workspace.panels().iter()
        .map(|panel| pane_value(state, panel, monitors))
        .collect()
}

fn pane_value(state: &PaneApp, panel: &Panel, monitors: &[luciddesk_window::MonitorDescriptor]) -> serde_json::Value {
    let id = panel.id();
    let collapsed = |id| {
        state.views.iter().find(|view| view.id == id).map(|view| view.model.borrow().collapsed)
    };
    let effective = collapsed(id)
        .or_else(|| state.workspace.tab_group(id).and_then(|group| collapsed(group.active)));
    let kind = if panel.is_monitor() {
        "monitor"
    } else if panel.is_search() {
        "search"
    } else if panel.folder().is_some() {
        "folder"
    } else {
        "desktop"
    };
    let mut value = pane_fields(panel);
    value["kind"] = json!(kind);
    value["content_layout"] = content_layout::live_query(state, id, true);
    value["geometry"] = geometry::query(state, panel, monitors);
    value["window_bounds_px"] = geometry::window_bounds(state, id);
    value["effective_collapsed"] = json!(effective);
    value["fixed_icon_positions"] = json!(panel.fixed_grid());
    value
}

pub(super) fn start(state: &Rc<RefCell<PaneApp>>) -> Result<windows_window::Window, String> {
    start_at(
        state,
        &luciddesk_api::transport::endpoint().map_err(|e| e.to_string())?,
    )
}
fn start_at(
    state: &Rc<RefCell<PaneApp>>,
    pipe_name: &str,
) -> Result<windows_window::Window, String> {
    let (send, receive) = mpsc::sync_channel::<Pending>(16);
    let endpoint = Arc::new(Mutex::new(0isize));
    let stopped = Arc::new(AtomicBool::new(false));
    let peer = endpoint.clone();
    let stopping = stopped.clone();
    let server = luciddesk_api::transport::Server::start_at(pipe_name, move |request| {
        let id = request.request_id.clone();
        let (reply, result) = mpsc::sync_channel(1);
        let expires = Instant::now() + Duration::from_secs(5);
        if send
            .try_send(Pending {
                request,
                reply,
                expires,
            })
            .is_err()
        {
            return Response::failure(&id, "BUSY", "control queue is full");
        }
        {
            let hwnd = peer.lock().unwrap();
            if *hwnd == 0 {
                return Response::failure(&id, "BUSY", "control window is not ready");
            }
            unsafe {
                PostMessageW(*hwnd as _, READY, 0, 0);
            }
        }
        while Instant::now() < expires && !stopping.load(Ordering::Acquire) {
            match result.recv_timeout(Duration::from_millis(50)) {
                Ok(response) => return response,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => (),
            }
        }
        Response::failure(
            &id,
            "TIMEOUT",
            "UI did not answer within the server deadline",
        )
    })
    .map_err(|e| e.to_string())?;
    let mut server = Some(server);
    let owner = endpoint.clone();
    let weak = Rc::downgrade(state);
    let mut snapshot = Snapshot::new();
    snapshot.startup = startup::Control::new(state.borrow().startup.clone());
    let mut preview_worker = backups::PreviewWorker::default();
    let window = windows_window::Window::new("LucidDesk Control")
        .quit_on_close(false)
        .size(1, 1)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |raw, msg, _, lp| {
            if unsafe { crate::window_visibility::defer_show(msg, lp, false) } {
                return Some(0);
            }
            if msg == WM_DESTROY {
                *owner.lock().unwrap() = 0;
                stopped.store(true, Ordering::Release);
                server.take();
                return Some(0);
            }
            if msg != READY && msg != WM_TIMER {
                return None;
            }
            unsafe {
                KillTimer(raw.cast(), 1);
            }
            if let Some(state) = weak.upgrade() {
                if state.try_borrow_mut().is_ok() {
                    snapshot.poll_startup(&state.borrow());
                    let startup_pending = snapshot.startup.needs_poll();
                    if let Some((id,data)) = snapshot.backups.poll(&state) { snapshot.plans.system_result(&id,data); }
                    snapshot.plans.expire(Instant::now());
                    let completed = preview_worker.poll().map(|(pending, result)| (pending, Some(result)));
                    for (pending, staged) in completed.into_iter().chain(receive.try_iter().map(|p| (p, None))) {
                        if Instant::now() < pending.expires {
                            if staged.is_none() && let Some(op) = backups::file_operation(&pending.request) {
                                // Never touch caller-supplied paths before permission, workspace
                                // and version checks. Repeat them after the worker completes.
                                let paths = snapshot.admit(&state.borrow(), &pending.request).and_then(|Admission { base, command, .. }| {
                                    let luciddesk_api::Command::Plan(luciddesk_api::PlanCommand::Preview(plan)) = command
                                        else { unreachable!("file_operation only accepts previews") };
                                    let id = &pending.request.request_id;
                                    if plan.base != base {
                                        return Err(Response::failure(id, "CONFLICT", "workspace changed; query and preview again"));
                                    }
                                    backups::check_ready(&state.borrow(), op).map_err(|error| error.response(id))?;
                                    Ok(recovery::BackupPaths::new(&state.borrow()))
                                });
                                match paths {
                                    Ok(paths) => {
                                        let operation = op.clone();
                                        preview_worker.start(pending, paths, operation);
                                    }
                                    Err(error) => { let _ = pending.reply.send(error); }
                                }
                                continue;
                            }
                            let reply = snapshot.respond_with_preview(
                                &mut state.borrow_mut(), &pending.request, staged,
                            );
                            let response = snapshot.finish_effect(&state, reply);
                            if let Some(error) = &response.error {
                                use luciddesk_diagnostics::{Level, log};
                                let level = match error.code.as_str() {
                                    "INVALID_REQUEST" | "ACCESS_DENIED" | "PROTOCOL_MISMATCH"
                                    | "DATA_DIR_MISMATCH" | "CONFLICT" | "NOT_FOUND" | "BUSY"
                                    | "PLAN_EXPIRED" | "RESULT_UNKNOWN" | "SORT_METADATA_PENDING" => Level::Warn,
                                    _ => Level::Error,
                                };
                                log(level, "cli.request", &format!("command={} request={} code={} cause={}",
                                    pending.request.command, response.request_id, error.code, error.message));
                            }
                            let _ = pending.reply.send(response);
                        }
                    }
                    if !startup_pending && snapshot.startup.needs_poll() && let Some(settings) = &state.borrow().settings {
                        super::window::common::invalidate(settings.hwnd().cast());
                    }
                    if preview_worker.busy() || snapshot.backups.busy() || snapshot.startup.needs_poll() {
                        unsafe { SetTimer(raw.cast(), 1, 25, None); }
                    } else if let Some(expiry) = snapshot.plans.next_expiry() {
                        let delay = expiry.saturating_duration_since(Instant::now()).as_millis().clamp(10, u32::MAX as u128);
                        unsafe { SetTimer(raw.cast(), 1, delay as u32, None); }
                    }
                } else {
                    unsafe {
                        SetTimer(raw.cast(), 1, 25, None);
                    }
                }
            }
            Some(0)
        })
        .create()
        .map_err(|e| e.to_string())?;
    super::wake::protect_message_dispatch(window.hwnd() as isize, READY)?;
    *endpoint.lock().unwrap() = window.hwnd() as isize;
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presenting_external_edits_refreshes_and_closes_the_target_settings_window() {
        use windows_sys::Win32::Graphics::Gdi::{GetUpdateRect, ValidateRect};
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        app.workspace.remove_panel(PanelId::new(2));
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        crate::pane::settings::show_panel(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let before = state.borrow().workspace.clone();
        state.borrow_mut().workspace.panel_mut(id).unwrap().set_locked(true);
        unsafe { ValidateRect(hwnd, std::ptr::null()); }
        present(&state, &before).unwrap();
        assert_ne!(unsafe { GetUpdateRect(hwnd, std::ptr::null_mut(), 0) }, 0);
        let before = state.borrow().workspace.clone();
        state.borrow_mut().workspace.remove_panel(id);
        present(&state, &before).unwrap();
        unsafe {
            let mut message = MSG::default();
            assert_ne!(PeekMessageW(&raw mut message, hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE), 0);
            DispatchMessageW(&raw const message);
        }
        assert!(state.borrow().panel_settings.is_none());
    }

    #[test]
    fn page_budget_counts_escaped_utf8_and_stops_at_first_overflow() {
        let value = json!("界\n");
        let bytes = value.to_string().len() + 1;
        let values = [value.clone(), value.clone(), json!(0)];
        assert_eq!(bounded_page(values.into_iter(), 2 * bytes - 1), [value.clone()]);
        assert_eq!(bounded_page(std::iter::once(value.clone()), bytes), [value]);
    }

    #[test]
    fn projected_queries_keep_pane_fields_and_item_ids() {
        use luciddesk_core::DesktopPlacement;

        let mut state = super::super::tests::test_state();
        let mut snapshot = Snapshot::new();
        let items = state.workspace.desktop_items_mut();
        for (index, item) in items.iter_mut().enumerate() {
            item.set_placement(match index {
                0 | 1 => DesktopPlacement::Pane {
                    pane_id: PanelId::new(index as u64 + 1),
                    position: GridPosition::new(0, 0),
                },
                _ => DesktopPlacement::default(),
            });
        }
        let mut query = |command, id, pane, unassigned| {
            let request = serde_json::from_value(json!({
                "protocol_version": 1, "request_id": "projected-query", "command": command,
                "id": id, "pane": pane, "unassigned": unassigned,
            })).unwrap();
            snapshot.respond(&mut state, &request)
        };
        let filtered = query("item.list", None, Some("2"), false).data.unwrap();
        let workspace = query("workspace.get", None, None, false).data.unwrap();
        let items = workspace["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(filtered["items"], json!([items[1]]));
        assert_eq!(items[1]["placement"]["pane_id"], "2");
        assert!(items[1]["id"].as_str().unwrap().ends_with("-item-2"));
        let unassigned = query("item.list", None, None, true).data.unwrap();
        assert_eq!(unassigned["items"], json!([items[2]]));
        let panes = query("pane.list", None, None, false).data.unwrap();
        assert_eq!(panes["panes"], workspace["panes"]);
        let panel = query("pane.get", Some("2"), None, false).data.unwrap();
        assert_eq!(panel, panes["panes"][1]);
        for (id, expected) in [("02", "INVALID_REQUEST"), ("+2", "INVALID_REQUEST"), ("99", "NOT_FOUND")] {
            assert_eq!(query("pane.get", Some(id), None, false).error.unwrap().code, expected);
            assert_eq!(query("item.list", None, Some(id), false).error.unwrap().code, expected);
        }
    }

    #[test]
    #[ignore = "manual control timing with isolated workspace"]
    fn control_timing_probe() {
        fn measure(label: &str, repeats: usize, mut action: impl FnMut()) {
            for _ in 0..20 { action(); }
            let mut samples = Vec::new();
            for _ in 0..repeats {
                let start = Instant::now(); action(); samples.push(start.elapsed().as_nanos());
            }
            samples.sort_unstable();
            println!("{label}: median={}ns p95={}ns", samples[repeats / 2], samples[repeats * 95 / 100]);
        }
        let mut state = super::super::tests::test_state();
        let mut snapshot = Snapshot::new();
        let request: Request = serde_json::from_value(json!({
            "protocol_version":1, "request_id":"timing", "command":"status"
        })).unwrap();
        measure("enumerate_monitors", 500, || { std::hint::black_box(luciddesk_window::enumerate_monitors()); });
        measure("runtime_fingerprint", 500, || { std::hint::black_box(transient::fingerprint(&state)); });
        measure("status_handler", 500, || { assert!(snapshot.respond(&mut state, &request).ok); });

        let dir = tempfile::tempdir().unwrap();
        for number in 3..=6 {
            let id = PanelId::new(number);
            let mut pane = Panel::new(id, format!("Folder {number}"), RectDip::default());
            pane.set_folder(Some(dir.path().to_path_buf()));
            pane.set_list_view(true);
            state.workspace.add_panel(pane).unwrap();
            folder::ensure(&mut state, id).unwrap();
            let source = state.folders.get_mut(&id).unwrap();
            source.loading = false;
            source.items = (0..2500).map(|index| {
                let label = format!("An example document {index:04}.txt");
                Item {
                    identity: ShellIdentity::FileSystem { path: dir.path().join(&label), volume_id: None, file_id: None },
                    label,
                    details: Default::default(),
                    image: None,
                }
            }).collect();
        }
        state.workspace.reconcile_desktop_items((0..600).map(|index| DesktopItem::new(
            ShellIdentity::Namespace { parsing_name: format!("test:entry-{index}") }, format!("Item {index}"),
        )));
        for (index, item) in state.workspace.desktop_items_mut().iter_mut().enumerate() {
            if index % 10 == 0 {
                item.set_placement(luciddesk_core::DesktopPlacement::Pane {
                    pane_id: PanelId::new(2), position: GridPosition::new(0, index as u32),
                });
            }
        }
        state.store.save_workspace(&state.workspace).unwrap();
        for (label, command, id, pane, page) in [
            ("item_list_filtered", "item.list", None, Some("2"), None),
            ("pane_get_list", "pane.get", Some("3"), None, None),
            ("pane_list", "pane.list", None, None, None),
            ("workspace_get", "workspace.get", None, None, None),
            ("folder_get_page", "folder.get", Some("3"), None, Some(json!({"limit":100}))),
        ] {
            let request: Request = serde_json::from_value(json!({
                "protocol_version":1, "request_id":"timing", "command":command,
                "id":id, "pane":pane, "folder_page":page,
            })).unwrap();
            measure(label, 80, || { assert!(std::hint::black_box(snapshot.respond(&mut state, &request)).ok); });
        }
        state.workspace.panel_mut(PanelId::new(3)).unwrap().set_list_view(false);
        let request: Request = serde_json::from_value(json!({
            "protocol_version":1, "request_id":"timing", "command":"pane.get", "id":"3",
        })).unwrap();
        measure("pane_get_icons", 80, || { assert!(std::hint::black_box(snapshot.respond(&mut state, &request)).ok); });
    }
    #[test]
    fn disabled_cli_rejects_all_requests_without_reading_or_mutating_workspace() {
        let mut state = super::super::tests::test_state();
        let mut snapshot = Snapshot::new();
        assert!(enabled(&state.store));
        state.store.save_preference("cli_enabled", "false").unwrap();
        let changes = state.store.change_count();
        for command in luciddesk_api::COMMANDS {
            let request: Request = serde_json::from_value(json!({
                "protocol_version":1, "request_id":"disabled", "command":command
            })).unwrap();
            let response = snapshot.respond(&mut state, &request);
            assert_eq!(response.error.unwrap().code, "ACCESS_DENIED", "{command}");
        }
        assert_eq!(state.store.change_count(), changes);
        assert!(snapshot.versions.is_unobserved());
        state.store.save_preference("cli_enabled", "true").unwrap();
        let request: Request = serde_json::from_value(json!({
            "protocol_version":1, "request_id":"enabled", "command":"status"
        })).unwrap();
        assert!(snapshot.respond(&mut state, &request).ok);
    }

    #[test]
    fn queries_preserve_database_and_config_and_reject_invalid_requests() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.db");
        let mut state = super::super::tests::test_state();
        state.store = WorkspaceStore::open(&path).unwrap();
        state.store.save_workspace(&state.workspace).unwrap();
        state.runtime = Some(runtime::State::new(path.clone()));
        let db = std::fs::read(&path).unwrap();
        let config = std::fs::read(dir.path().join("config.toml")).unwrap();
        let changes = state.store.change_count();
        let mut snapshot = Snapshot::new();
        let mut request = Request {
            protocol_version: 1,
            request_id: "test".into(),
            command: "status".into(),
            id: None,
            pane: None,
            unassigned: false,
            data_dir: None,
            plan: None,
            token: None,
            folder_page: None,
            search_page: None,
        };
        for command in luciddesk_api::COMMANDS
            .iter()
            .filter(|c| !matches!(**c, "plan.preview" | "plan.apply" | "request.get" | "folder.get" | "search.get" | "organize.preview"))
        {
            request.command = (*command).into();
            request.id = (*command == "pane.get").then(|| "1".into());
            let response = snapshot.respond(&mut state, &request);
            assert!(response.ok, "{command}");
            if *command == "capabilities" {
                let data = response.data.unwrap();
                assert_eq!(data["commands"], json!(luciddesk_api::COMMANDS));
                assert_eq!(data["plan_operations"], json!(luciddesk_api::OPERATIONS));
                assert_eq!(data["command_metadata"], json!(luciddesk_api::discovery::online_catalog()));
                assert!(data["command_metadata"].get("skill.install").is_none());
            }
        }
        request.command = "organize.preview".into();
        request.id = None;
        let response = snapshot.respond(&mut state, &request);
        assert_eq!(response.error.unwrap().code, "CAPABILITY_UNAVAILABLE");
        request.command = "settings.get".into();
        request.id = None;
        let settings = snapshot.respond(&mut state, &request).data.unwrap();
        assert_eq!(settings["scope"], "application_config");
        assert_eq!(settings["values"]["diagnostics.level"], "error");
        assert!(settings["values"]["search.enabled"].is_boolean());
        assert!(settings["values"]["panel_defaults.grid_scale"].is_number());
        request.command = "status".into();
        request.protocol_version = 2;
        assert_eq!(snapshot.respond(&mut state, &request).exit_code(), 10);
        request.protocol_version = 1;
        request.data_dir = Some(dir.path().join("missing").to_string_lossy().into_owned());
        assert_eq!(snapshot.respond(&mut state, &request).exit_code(), 5);
        assert_eq!(state.store.change_count(), changes);
        assert_eq!(std::fs::read(path).unwrap(), db);
        assert_eq!(
            std::fs::read(dir.path().join("config.toml")).unwrap(),
            config
        );
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn enabling_auto_hide_from_control_arms_the_idle_window_without_mouse_input() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = super::super::tests::test_state();
        let id = PanelId::new(1);
        app.workspace.remove_panel(PanelId::new(2));
        let outside = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } as f32 - 2000.0;
        app.workspace.panel_mut(id).unwrap().set_rect(RectDip::new(outside, 0.0, 390.0, 280.0));
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        let hwnd = state.borrow().views[0].window.hwnd().cast();
        let set_auto_hide = |enabled| {
            let before = state.borrow().workspace.clone();
            state.borrow_mut().workspace.panel_mut(id).unwrap().set_auto_hide(enabled);
            present(&state, &before).unwrap();
        };
        set_auto_hide(true);
        let mut msg = MSG::default();
        unsafe {
            // Only dispatch pointer sync and timers. Other window events could
            // accidentally start a missing dwell and mask a broken update.
            let sync = window::SYNC_POINTER;
            assert_ne!(PeekMessageW(&mut msg, hwnd, sync, sync, PM_REMOVE), 0);
            DispatchMessageW(&msg);
            let deadline = Instant::now() + Duration::from_secs(3);
            while !state.borrow().views[0].model.borrow().collapsed {
                assert!(Instant::now() < deadline, "idle pane never collapsed");
                if PeekMessageW(&mut msg, hwnd, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        assert!(!state.borrow().workspace.panel(id).unwrap().collapsed());
        set_auto_hide(false);
        assert!(!state.borrow().views[0].model.borrow().collapsed);
    }

    #[test]
    fn layout_plan_uses_expanded_height_before_the_first_frame() {
        let _sta = crate::pane::test_support::apartment();
        let id = PanelId::new(1);
        let mut app = super::super::tests::test_state();
        let panel = app.workspace.panel_mut(id).unwrap();
        panel.set_rect(RectDip::new(50.0, 50.0, 380.0, 310.0));
        panel.set_collapsed(true);
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        handle(&state, id, Event::SetCollapsed(false)).unwrap();
        let app = state.borrow();
        let panel = app.workspace.panel(id).unwrap();
        let hwnd = app.views[0].window.hwnd().cast();
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd) }.max(96);
        let expected = (panel.rect().height * dpi as f32 / 96.0).round();
        let observed = geometry::observe_layout(&app);
        assert!(!observed.collapsed.contains(&id));
        assert_eq!(observed.expanded_bounds(panel).unwrap().height, expected);
    }

    #[test]
    fn display_changes_refresh_existing_window_without_recreating_it() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        let id = PanelId::new(1);
        create_view(&state, id).unwrap();
        let hwnd = state.borrow().views[0].window.hwnd();
        let before = state.borrow().workspace.clone();
        let display = luciddesk_core::IconDisplay { icon_only: true, size: luciddesk_core::IconSize::Small };
        {
            let mut app = state.borrow_mut();
            let panel = app.workspace.panel_mut(id).unwrap();
            panel.set_list_view(true);
            panel.set_icon_display(display);
            app.views[0].model.borrow_mut().scroll_x = 500.0;
        }
        present(&state, &before).unwrap();
        let app = state.borrow();
        assert_eq!(app.views[0].window.hwnd(), hwnd);
        let model = app.views[0].model.borrow();
        assert!(model.list_view);
        assert_eq!(model.icon_display, display);
        assert_eq!(model.scroll_x, 0.0);
    }
    #[test]
    fn committed_tab_selection_reuses_window_and_detach_restores_cached_content() {
        let _sta=crate::pane::test_support::apartment();
        let app=super::super::tests::test_state();
        let state=Rc::new(RefCell::new(app));
        create_view(&state,PanelId::new(1)).unwrap();
        create_view(&state,PanelId::new(2)).unwrap();
        let hwnd=state.borrow().views.iter().find(|v|v.id==PanelId::new(1)).unwrap().window.hwnd();
        let before=state.borrow().workspace.clone();
        tab_plan::apply(&mut state.borrow_mut().workspace,&luciddesk_api::Operation::TabMerge{pane_id:"2".into(),into_pane_id:"1".into()}).unwrap();
        present(&state,&before).unwrap();
        assert_eq!(state.borrow().views.len(),1);
        state.borrow().views[0].model.borrow_mut().collapsed=true;
        let before=state.borrow().workspace.clone();
        tab_plan::apply(&mut state.borrow_mut().workspace,&luciddesk_api::Operation::TabSelect{pane_id:"2".into()}).unwrap();
        let count=state.borrow().store.change_count();
        present(&state,&before).unwrap();
        assert_eq!(state.borrow().store.change_count(),count);
        assert_eq!(state.borrow().views[0].window.hwnd(),hwnd);
        assert_eq!(state.borrow().views[0].id,PanelId::new(2));
        assert!(state.borrow().views[0].model.borrow().collapsed);
        let before=state.borrow().workspace.clone();
        tab_plan::apply(&mut state.borrow_mut().workspace,&luciddesk_api::Operation::TabDetach{pane_id:"1".into()}).unwrap();
        present(&state,&before).unwrap();
        assert_eq!(state.borrow().views.len(),2);
        assert!(state.borrow().views.iter().all(|v|v.model.borrow().tabs.is_empty()));
        for view in &state.borrow().views {window::prepare_close(view.window.hwnd().cast());}
    }

    #[test]
    fn presentation_removes_windows_without_resetting_transient_collapse() {
        let _sta=crate::pane::test_support::apartment();
        let mut app=super::super::tests::test_state();
        app.workspace.panel_mut(PanelId::new(1)).unwrap().set_auto_hide(true);
        let state=Rc::new(RefCell::new(app));create_view(&state,PanelId::new(1)).unwrap();
        state.borrow().views[0].model.borrow_mut().collapsed=true;
        let before=state.borrow().workspace.clone();
        state.borrow_mut().workspace.panel_mut(PanelId::new(1)).unwrap().set_title("renamed");
        present(&state,&before).unwrap();
        assert!(state.borrow().views.iter().find(|v|v.id==PanelId::new(1)).unwrap().model.borrow().collapsed);
        let before=state.borrow().workspace.clone();
        let hwnd=state.borrow().views.iter().find(|v|v.id==PanelId::new(1)).unwrap().window.hwnd();
        state.borrow_mut().workspace.remove_panel(PanelId::new(1));
        present(&state,&before).unwrap();
        assert!(state.borrow().views.iter().all(|v|v.id!=PanelId::new(1)));
        assert_eq!(unsafe{IsWindow(hwnd.cast())},0);
    }

    #[test]
    fn pipe_query_runs_on_ui_thread_without_persistence() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = super::super::tests::test_state();
        app.store.save_workspace(&app.workspace).unwrap();
        let before = app.store.change_count();
        let state = Rc::new(RefCell::new(app));
        let name = format!(
            "{}-ui-{}",
            luciddesk_api::transport::endpoint().unwrap(),
            luciddesk_api::request_id()
        );
        let control = start_at(&state, &name).unwrap();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let request = Request {
                protocol_version: 1,
                request_id: "ui-integration".into(),
                command: "workspace.get".into(),
                id: None,
                pane: None,
                unassigned: false,
                data_dir: None,
                plan: None,
                token: None,
                folder_page: None,
                search_page: None,
            };
            let mut client = luciddesk_api::transport::Client::at(&name);
            for _ in 0..2 {
                assert!(client.call(&request, Duration::from_secs(3)).unwrap().ok);
            }
            tx.send(client.call(&request, Duration::from_secs(3))).unwrap();
        });
        let deadline = Instant::now() + Duration::from_secs(4);
        let response = loop {
            if let Ok(response) = rx.try_recv() {
                break response.unwrap();
            }
            assert!(Instant::now() < deadline, "CLI response timed out");
            unsafe {
                let mut msg = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(response.ok);
        assert_eq!(
            response.data.unwrap()["panes"].as_array().unwrap().len(),
            state.borrow().workspace.panels().len()
        );
        assert_eq!(state.borrow().store.change_count(), before);
        worker.join().unwrap();
        drop(control);
    }
}

/// Presentation follows durable state. Failures never turn a committed plan into a retryable write.
fn present(state: &Rc<RefCell<PaneApp>>, before: &Workspace) -> Result<(), String> {
    let mut errors = Vec::new();
    let switches: Vec<_> = {
        let s=state.borrow();
        s.workspace.tab_groups().iter().filter_map(|g| {
            if s.views.iter().any(|v|v.id==g.active) {return None;}
            s.views.iter().find(|v|g.members.contains(&v.id)).map(|v|(v.id,g.active))
        }).collect()
    };
    for (from,to) in switches {
        if let Err(error)=tabs::present_selection(state,from,to) {
            errors.push(error);
        }
    }

    // Destroy outside the RefCell borrow: native teardown may pump callbacks.
    let removed = {
        let mut s = state.borrow_mut();
        let mut removed = Vec::new();
        let mut at = 0;
        while at < s.views.len() {
            let id = s.views[at].id;
            if s.workspace.panel(id).is_none() || !s.workspace.tab_visible(id) {
                let view = s.views.remove(at);
                let hwnd = view.window.hwnd().cast();
                window::prepare_close(hwnd);
                hybrid::unregister_drop(&mut s, hwnd);
                if s.workspace.panel(id).is_some() {
                    s.tab_models.insert(id, view.model.borrow().clone());
                    if let Some(source)=s.folders.get(&id) {source.set_active(false);}
                } else {
                    s.tab_models.remove(&id);
                    s.folders.remove(&id);
                }
                removed.push(view);
            } else {
                at += 1;
            }
        }
        let live: std::collections::HashSet<_> = s.workspace.panels().iter().map(Panel::id).collect();
        s.tab_models.retain(|id,_| live.contains(id));
        s.folders.retain(|id,_| live.contains(id));
        folder::release_unused(&s);
        removed
    };
    drop(removed);
    let missing: Vec<_> = {
        let s = state.borrow();
        s.workspace
            .panels()
            .iter()
            .filter(|p| {
                !p.is_search()
                    && s.workspace.tab_visible(p.id())
                    && !s.views.iter().any(|v| v.id == p.id())
            })
            .map(Panel::id)
            .collect()
    };
    for id in missing {
        if let Err(error) = create_view(state, id) {
            errors.push(error);
        } else {
            tabs::restore_cached_model(&mut state.borrow_mut(),id);
        }
    }
    let mut s = state.borrow_mut();
    let folder_ids: Vec<_> = s.workspace.panels().iter().filter(|p|p.folder().is_some()).map(Panel::id).collect();
    for id in folder_ids {
        if let Err(error)=folder::apply_saved_preferences(&mut s,id) {errors.push(error);}
    }
    let mut layers = Vec::new();
    for view in &s.views {
        if let Some(panel) = s.workspace.panel(view.id) {
            {
                let mut model = view.model.borrow_mut();
                model.title = panel.title().to_owned();
                model.locked = panel.locked();
                if model.list_view != panel.list_view() || model.icon_display != panel.icon_display() {
                    model.list_view = panel.list_view();
                    model.icon_display = panel.icon_display();
                    model.scroll = 0;
                    model.scroll_x = 0.0;
                    model.hovered_item = None;
                    unsafe { PostMessageW(view.window.hwnd().cast(), window::SYNC_POINTER, 0, 0); }
                }
            }
            let old = before.panel(view.id);
            if let Some(change) = old.and_then(|old| events::FoldChange::between(old, panel)) {
                events::sync_fold(&s, view.id, change);
            }
            if old.is_none_or(|old| old.always_on_top() != panel.always_on_top()) {
                layers.push(view.id);
            }
            unsafe {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                    view.window.hwnd().cast(),
                    std::ptr::null(),
                    0,
                );
            }
        }
    }
    refresh_views(&mut s);
    // Control plans persist their own transaction instead of calling save_state.
    s.refresh_panel_settings();
    s.wake.notify();
    drop(s);
    // SetWindowPos can dispatch callbacks. Resolve each HWND immediately before use.
    for id in layers {
        if let Err(error) = present_layer(state, id, window::set_layer) { errors.push(error); }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

fn present_layer(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    set: impl FnOnce(windows_sys::Win32::Foundation::HWND, bool) -> bool,
) -> Result<(), String> {
    let failed = || format!("pane {}: {}", id.get(), crate::i18n::text("ui-panel-layer-failed"));
    let (hwnd, pinned) = {
        let s = state.borrow();
        let active = s.workspace.tab_group(id).map_or(id, |group| group.active);
        let view = s.views.iter().find(|v| v.id == active).ok_or_else(failed)?;
        let panel = s.workspace.panel(active).ok_or_else(failed)?;
        (view.window.hwnd().cast(), panel.always_on_top())
    };
    set(hwnd, pinned).then_some(()).ok_or_else(failed)
}
