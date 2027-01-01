//! CLI backup jobs share the GUI busy gate and storage's validated restore.
use super::*;
use recovery::{Message, Status};
use luciddesk_api::Operation;
use std::path::PathBuf;

pub(super) struct Prepared {
    pub summary: serde_json::Value,
    destination: Option<PathBuf>,
    source: Option<tempfile::TempDir>,
    restored_cli_enabled: Option<bool>,
    pub(super) staged_bytes: u64,
}
#[cfg(test)]
impl Prepared {
    pub(super) fn for_budget_test(source: tempfile::TempDir, staged_bytes: u64) -> Self {
        Self { summary: json!({}), destination: None, source: Some(source), restored_cli_enabled: Some(true), staged_bytes }
    }
}

pub(super) fn supported(op: &Operation) -> bool {
    matches!(
        op,
        Operation::BackupCreate {}
            | Operation::BackupExport { .. }
            | Operation::BackupRestore { .. }
    )
}
#[derive(Debug)]
pub(super) enum PrepareError {
    WorkspaceSavePending,
    BackupTaskRunning,
    Invalid(String),
}
impl From<String> for PrepareError {
    fn from(message: String) -> Self { Self::Invalid(message) }
}
impl From<&str> for PrepareError {
    fn from(message: &str) -> Self { Self::Invalid(message.into()) }
}
impl PrepareError {
    pub(super) fn response(self, request_id: &str) -> Response {
        let (reason, message) = match self {
            Self::WorkspaceSavePending => ("workspace_save_pending", "wait for pending workspace saves before backing up or restoring"),
            Self::BackupTaskRunning => ("backup_task_running", "a backup task is running"),
            Self::Invalid(message) => return Response::failure(request_id, "INVALID_REQUEST", message),
        };
        let mut response = Response::failure(request_id, "BUSY", message);
        response.data = Some(json!({"busy":{"reason":reason,"phase":"preview","retry_after_ms":250},"operation_submitted":false}));
        response
    }
}
pub(super) fn check_ready(state: &PaneApp, op: &Operation) -> Result<(), PrepareError> {
    if recovery::view(state).busy {
        return Err(PrepareError::BackupTaskRunning);
    }
    recovery::directory(state).map_err(|error| error.render())?;
    if !matches!(op, Operation::BackupExport { source: Some(_), .. })
        && hybrid::workspace_save_pending(state)
    {
        return Err(PrepareError::WorkspaceSavePending);
    }
    Ok(())
}

#[cfg(test)]
fn prepare(state: &PaneApp, op: &Operation) -> Result<Prepared, PrepareError> {
    check_ready(state, op)?;
    prepare_files(recovery::backup_paths(state), op)
}

fn prepare_files(paths: recovery::BackupPaths, op: &Operation) -> Result<Prepared, PrepareError> {
    let mut prepared = Prepared {
        summary: json!({"operation":op,"includes":["settings","panel_layout"],"includes_user_files":false}),
        destination: None,
        source: None,
        restored_cli_enabled: None,
        staged_bytes: 0,
    };
    match op {
        Operation::BackupCreate {} => {}
        Operation::BackupExport { path, source } => {
            let path = PathBuf::from(path);
            recovery::validate_backup_path(&path).map_err(|error| recovery::Message::from(error).render())?;
            let parent = path
                .parent()
                .ok_or("invalid destination")?
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let path = parent.join(path.file_name().ok_or("invalid destination filename")?);
            if paths.reserved(&path) || path.try_exists().map_err(|e| e.to_string())? {
                return Err(
                    "destination is reserved or already exists; choose a new filename".into(),
                );
            }
            prepared.destination = Some(path);
            if let Some(source) = source {
                let source = paths.stage(Path::new(source)).map_err(|error| recovery::Message::from(error).render())?;
                WorkspaceStore::inspect_backup(&source.path().join(recovery::STAGED_BACKUP))
                    .map_err(|e| e.to_string())?;
                prepared.source = Some(source);
            }
        }
        Operation::BackupRestore { path } => {
            let source = paths.stage(Path::new(path)).map_err(|error| recovery::Message::from(error).render())?;
            let (count, preferences) = WorkspaceStore::inspect_backup_with_preferences(
                &source.path().join(recovery::STAGED_BACKUP),
            ).map_err(|e| e.to_string())?;
            prepared.restored_cli_enabled = Some(preferences.get("cli_enabled").is_none_or(|v| v != "false"));
            prepared.summary["panel_count"] = json!(count);
            prepared.summary["replaces_current_configuration"] = json!(true);
            prepared.summary["source_is_frozen"] = json!(true);
            prepared.summary["restored_cli_enabled"] = json!(prepared.restored_cli_enabled);
            prepared.source = Some(source);
        }
        _ => return Err("not a backup operation".into()),
    }
    if let Some(source) = &prepared.source {
        prepared.staged_bytes = source.path().join(recovery::STAGED_BACKUP)
            .metadata().map_err(|error| error.to_string())?.len();
    }
    Ok(prepared)
}

pub(super) fn file_operation(request: &Request) -> Option<&Operation> {
    let plan = request.plan.as_ref()?;
    if request.command != "plan.preview" || plan.protocol_version != luciddesk_api::VERSION { return None; }
    match plan.operations.as_slice() {
        [op @ (Operation::BackupExport { .. } | Operation::BackupRestore { .. })] => Some(op),
        _ => None,
    }
}

pub(super) type PreviewResult = Result<Prepared, PrepareError>;

/// Only one worker may hold a file open, even when its caller has timed out.
/// Keep the original request paired with its result until the UI revalidates it.
#[derive(Default)]
pub(super) struct PreviewWorker {
    job: Option<(Pending, mpsc::Receiver<PreviewResult>)>,
}

impl PreviewWorker {
    pub(super) fn busy(&self) -> bool { self.job.is_some() }

    pub(super) fn start(&mut self, pending: Pending, paths: recovery::BackupPaths, op: Operation) {
        if self.busy() {
            let _ = pending.reply.send(Response::failure(&pending.request.request_id, "BUSY", "backup preview is still running"));
            return;
        }
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new().name("cli-backup-preview".into()).spawn(move || {
            let _ = tx.send(prepare_files(paths, &op));
        }) {
            Ok(_) => self.job = Some((pending, rx)),
            Err(error) => {
                let _ = pending.reply.send(Response::failure(&pending.request.request_id, "BUSY", error.to_string()));
            }
        }
    }

    pub(super) fn poll(&mut self) -> Option<(Pending, PreviewResult)> {
        let (_, receiver) = self.job.as_ref()?;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("backup preview worker disconnected".into()),
        };
        let (pending, _) = self.job.take().unwrap();
        Some((pending, result))
    }
}

pub(super) fn finish_preview(state: &PaneApp, op: &Operation, staged: Option<PreviewResult>) -> PreviewResult {
    check_ready(state, op)?;
    if matches!(op, Operation::BackupCreate {}) {
        // Creating a new backup has no input file or destination to validate.
        return prepare_files(recovery::backup_paths(state), op);
    }
    staged.unwrap_or_else(|| Err("missing backup file validation".into()))
}
pub(super) fn query(state: &PaneApp) -> Result<serde_json::Value, String> {
    let directory = recovery::directory(state).map_err(|error| error.render())?;
    let records = recovery::records(&directory).map_err(|error| error.to_string())?;
    let backups = records.into_iter().map(|record| object([
        ("path", json!(record.path)),
        ("date", record.date.into()),
        ("kind", recovery::kind_label(record.kind).into()),
        ("bytes", record.bytes.into()),
    ])).collect();
    Ok(object([
        ("directory", json!(directory)),
        ("busy", recovery::view(state).busy.into()),
        ("backups", Value::Array(backups)),
    ]))
}
struct PendingJob {
    id: String,
    revision: u64,
    workspace: Workspace,
    receiver: mpsc::Receiver<Result<CompletedJob, String>>,
}
struct CompletedJob {
    path: PathBuf,
    source: Option<tempfile::TempDir>,
}
#[derive(Default)]
pub(super) struct Control {
    pending: Option<PendingJob>,
}
fn result(id: &str, status: &str, commit: &str, error: Option<String>) -> serde_json::Value {
    json!({"scope":"backup","operation_id":id,"operation_status":status,"commit_status":commit,
        "presentation_status":if status=="pending"{"pending"}else if error.is_some(){"failed"}else{"applied"},"error":error})
}

fn failed_restore(id: &str, path: &Path, failure: recovery::RestoreFailure) -> (serde_json::Value, Status) {
    use luciddesk_storage::RestoreStatus;
    let commit = match failure.status {
        RestoreStatus::NotCommitted => "not_committed",
        RestoreStatus::RolledBack => "rolled_back",
        RestoreStatus::Committed => "committed",
        RestoreStatus::Unknown => "unknown",
    };
    let mut data = result(id, "failed", commit, Some(failure.error.clone()));
    data["rollback_path"] = json!(path);
    if failure.rollback_error.is_some() || failure.status == RestoreStatus::RolledBack {
        data["rollback_error"] = json!(failure.rollback_error);
    }
    (data, Status::Failed(failure.message(path)))
}
impl Control {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn apply(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        id: &str,
        prepared: Prepared,
    ) -> serde_json::Value {
        let restore = prepared.restored_cli_enabled.is_some();
        let disables_control = prepared.restored_cli_enabled == Some(false);
        let launched = (|| -> Result<(), String> {
            let mut s = state.borrow_mut();
            if self.busy() || recovery::view(&s).busy {
                return Err("a backup task is running".into());
            }
            let needs_snapshot = restore || prepared.source.is_none();
            if needs_snapshot && hybrid::workspace_save_pending(&s) {
                return Err("workspace save is pending".into());
            }
            let directory = recovery::directory(&s).map_err(|error| error.render())?;
            let revision = s.store.change_count();
            let workspace = s.workspace.clone();
            let capture = needs_snapshot.then(|| s.store.capture_backup()).transpose().map_err(|e| e.to_string())?;
            let label = if restore {
                "ui-backing-up-current-state"
            } else if prepared.destination.is_some() {
                "ui-exporting"
            } else {
                "ui-creating-backup"
            };
            let (tx, receiver) = mpsc::channel();
            std::thread::Builder::new()
                .name("cli-backup".into())
                .spawn(move || {
                    let run = || -> Result<CompletedJob, String> {
                        let snapshot = capture.map(recovery::finish_snapshot).transpose().map_err(|e| e.to_string())?;
                        if restore {
                            std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
                            // Do not prune rollback snapshots as part of restoring.
                            let path = directory
                                .join(format!("before-restore-{}.db", luciddesk_api::request_id()));
                            snapshot.expect("restore requires a rollback snapshot")
                                .export_managed_backup(&path).map_err(|e| e.to_string())?;
                            return Ok(CompletedJob {
                                path,
                                source: prepared.source,
                            });
                        }
                        let source = if let Some(source) = &prepared.source {
                            WorkspaceStore::read_backup(&source.path().join(recovery::STAGED_BACKUP))
                                .map_err(|e| e.to_string())?
                        } else {
                            snapshot.expect("current workspace export requires a snapshot")
                        };
                        let path = if let Some(path) = prepared.destination {
                            path
                        } else {
                            std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
                            directory.join(format!("manual-{}.db", luciddesk_api::request_id()))
                        };
                        source.export_backup(&path).map_err(|e| e.to_string())?;
                        Ok(CompletedJob { path, source: None })
                    };
                    let _ = tx.send(run());
                })
                .map_err(|e| e.to_string())?;
            recovery::start_status(&mut s, label);
            self.pending = Some(PendingJob {
                id: id.into(),
                revision,
                workspace,
                receiver,
            });
            Ok(())
        })();
        match launched {
            Ok(()) => {
                let mut pending = result(id, "pending", "pending", None);
                if disables_control {
                    pending["restored_cli_enabled"] = json!(false);
                }
                pending
            }
            Err(error) => result(id, "failed", "not_committed", Some(error)),
        }
    }
    pub(super) fn poll(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
    ) -> Option<(String, serde_json::Value)> {
        self.poll_with(state, runtime::reload)
    }
    fn poll_with(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        reload: impl FnMut(&Rc<RefCell<PaneApp>>) -> Result<(), String>,
    ) -> Option<(String, serde_json::Value)> {
        let job = self.pending.as_ref()?;
        let completed = match job.receiver.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("backup worker disconnected; inspect destination before retrying".into())
            }
            Ok(value) => value,
        };
        let job = self.pending.take().unwrap();
        let (data, status) = match completed {
            Err(error) => (
                result(&job.id, "failed", "unknown", Some(error.clone())),
                Status::Failed(Message::format("backup-task-failed", [("error", error.into())])),
            ),
            Ok(done) => {
                let mut data = result(&job.id, "completed", "committed", None);
                data["path"] = json!(done.path);
                if let Some(source) = done.source {
                    let unchanged = {
                        let s = state.borrow();
                        s.store.change_count() == job.revision
                            && s.workspace == job.workspace
                            && !hybrid::workspace_save_pending(&s)
                    };
                    let restored = if unchanged {
                        recovery::restore_and_reload(state, &source.path().join(recovery::STAGED_BACKUP), &done.path, reload)
                    } else {
                        Err(recovery::RestoreFailure::not_committed(
                            "configuration changed while preparing restore; preview again".into()))
                    };
                    match restored {
                        Ok(()) => {
                            data["rollback_path"] = json!(done.path);
                            (data, Status::Info(Message::key("ui-restored-you-can-undo-this-restore")))
                        }
                        Err(failure) => failed_restore(&job.id, &done.path, failure),
                    }
                } else {
                    (data, Status::Info(Message::key("backup-cli-completed")))
                }
            }
        };
        recovery::finish_cli(state, status);
        Some((job.id, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state(root: &Path) -> Rc<RefCell<PaneApp>> {
        let mut app = crate::pane::tests::test_state();
        let path = root.join("workspace.db");
        app.store = WorkspaceStore::open(&path).unwrap();
        app.store.save_workspace(&app.workspace).unwrap();
        app.runtime = Some(runtime::State::new(path));
        Rc::new(RefCell::new(app))
    }
    fn reload(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
        let workspace = state
            .borrow()
            .store
            .load_workspace()
            .map_err(|e| e.to_string())?;
        state.borrow_mut().workspace = workspace;
        Ok(())
    }
    fn finish(
        control: &mut Control,
        state: &Rc<RefCell<PaneApp>>,
        mut load: impl FnMut(&Rc<RefCell<PaneApp>>) -> Result<(), String>,
    ) -> serde_json::Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some((_, data)) = control.poll_with(state, &mut load) {
                return data;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn backup(state: &Rc<RefCell<PaneApp>>, path: &Path) {
        state.borrow().store.export_backup(path).unwrap();
    }

    #[test]
    fn restore_accepts_a_frozen_source_larger_than_the_preview_cache_budget() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let path = root.path().join("large.db");
        let chunk = "x".repeat(1024 * 1024);
        {
            let fixture = tempfile::tempdir().unwrap();
            let store = WorkspaceStore::open(&fixture.path().join("workspace.db")).unwrap();
            for n in 1..=129 {
                store.save_preference(&format!("payload_{n}"), &chunk).unwrap();
            }
            store.export_backup(&path).unwrap();
        }
        let prepared = prepare(&state.borrow(), &Operation::BackupRestore {
            path: path.display().to_string(),
        }).unwrap();
        assert!(prepared.staged_bytes > 128 * 1024 * 1024);
        std::fs::remove_file(&path).unwrap();
        let mut control = Control::default();
        let pending = control.apply(&state, "large-restore", prepared);
        assert_eq!(pending["operation_status"], "pending");
        let done = finish(&mut control, &state, reload);
        assert_eq!(done["commit_status"], "committed", "{done}");
        assert_eq!(state.borrow().store.preference("payload_129").unwrap().unwrap(), chunk);
    }
    #[test]
    fn deferred_restore_rechecks_state_and_drops_stale_files() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let source = root.path().join("fixture.db");
        backup(&state, &source);
        let mut snapshot = Snapshot::new();
        let status: Request = serde_json::from_value(json!({
            "protocol_version":1,"command":"status","request_id":"context"
        })).unwrap();
        let base = snapshot.respond(&mut state.borrow_mut(), &status).context.unwrap();
        let request: Request = serde_json::from_value(json!({
            "protocol_version":1,"command":"plan.preview","request_id":"restore",
            "plan":{"protocol_version":1,"base":base,"operations":[{"op":"backup.restore","path":source}]}
        })).unwrap();
        let op = file_operation(&request).unwrap().clone();
        let mut worker = PreviewWorker::default();
        let expires = Instant::now() + Duration::from_secs(5);
        let pending = Pending { request, expires, reply: mpsc::sync_channel(1).0 };
        worker.start(pending, recovery::backup_paths(&state.borrow()), op);
        assert!(worker.busy());
        state.borrow_mut().workspace.panel_mut(PanelId::new(1)).unwrap().set_title("Changed");
        let (pending, result) = loop {
            if let Some(done) = worker.poll() { break done; }
            assert!(Instant::now() < expires);
            std::thread::sleep(Duration::from_millis(5));
        };
        let frozen = result.as_ref().unwrap().source.as_ref().unwrap().path().to_owned();
        assert!(frozen.exists());
        let (result, _) = snapshot.respond_with_preview(&mut state.borrow_mut(), &pending.request, Some(result));
        assert_eq!(result.error.unwrap().code, "CONFLICT");
        assert!(!frozen.exists());
        assert!(!worker.busy());
    }

    #[test]
    fn pending_save_response_is_retryable_without_a_token_or_submission() {
        let response = PrepareError::WorkspaceSavePending.response("preview-id");
        assert_eq!(response.request_id, "preview-id");
        assert_eq!(response.exit_code(), 6);
        assert_eq!(response.error.as_ref().unwrap().code, "BUSY");
        assert!(response.error.unwrap().retryable);
        let data = response.data.unwrap();
        assert_eq!(data["busy"]["reason"], "workspace_save_pending");
        assert_eq!(data["busy"]["phase"], "preview");
        assert_eq!(data["operation_submitted"], false);
        assert!(data.get("plan_token").is_none());
        assert_eq!(PrepareError::Invalid("invalid path".into()).response("bad").exit_code(), 2);
    }
    #[test]
    fn preview_rejects_corrupt_live_and_existing_files_and_freezes_source() {
        let root = tempfile::tempdir().unwrap();
        let s = state(root.path());
        let path = root.path().join("saved.db");
        backup(&s, &path);
        let count = s.borrow().store.change_count();
        let prepared = prepare(
            &s.borrow(),
            &Operation::BackupRestore {
                path: path.display().to_string(),
            },
        )
        .unwrap();
        assert_eq!(s.borrow().store.change_count(), count);
        std::fs::write(&path, b"corrupt").unwrap();
        assert_eq!(
            WorkspaceStore::inspect_backup(&prepared.source.unwrap().path().join("restore.db"))
                .unwrap(),
            2
        );
        assert!(
            prepare(
                &s.borrow(),
                &Operation::BackupRestore {
                    path: path.display().to_string()
                }
            )
            .is_err()
        );
        assert!(
            prepare(
                &s.borrow(),
                &Operation::BackupRestore {
                    path: root.path().join("workspace.db").display().to_string()
                }
            )
            .is_err()
        );
        for path in [
            path,
            root.path().join("WORKSPACE.DB-WAL"),
            root.path().join("config.toml"),
        ] {
            assert!(
                prepare(
                    &s.borrow(),
                    &Operation::BackupExport {
                        path: path.display().to_string(),
                        source: None
                    }
                )
                .is_err()
            );
        }
    }
    #[test]
    fn create_export_and_destination_race_never_overwrite() {
        let root = tempfile::tempdir().unwrap();
        let s = state(root.path());
        let mut c = Control::default();
        let prepared = prepare(&s.borrow(), &Operation::BackupCreate {}).unwrap();
        assert_eq!(
            c.apply(&s, "create", prepared)["operation_status"],
            "pending"
        );
        assert!(recovery::view(&s.borrow()).busy);
        let blocked = prepare(&s.borrow(), &Operation::BackupCreate {}).err().unwrap().response("blocked");
        assert_eq!(blocked.exit_code(), 6);
        assert_eq!(blocked.data.unwrap()["busy"]["reason"], "backup_task_running");
        let mut snapshot = Snapshot::new();
        let query: Request = serde_json::from_value(json!({"protocol_version":1,"request_id":"context","command":"status"})).unwrap();
        let base = snapshot.respond(&mut s.borrow_mut(), &query).context.unwrap();
        let preview: Request = serde_json::from_value(json!({"protocol_version":1,"request_id":"busy-preview","command":"plan.preview",
            "plan":{"protocol_version":1,"base":base,"operations":[{"op":"backup.create"}]}})).unwrap();
        let before = s.borrow().store.change_count();
        let blocked = snapshot.respond(&mut s.borrow_mut(), &preview);
        assert_eq!(blocked.error.unwrap().code, "BUSY");
        assert_eq!(blocked.data.as_ref().unwrap()["operation_submitted"], false);
        assert!(blocked.data.as_ref().unwrap().get("plan_token").is_none());
        assert_eq!(s.borrow().store.change_count(), before);
        let done = finish(&mut c, &s, reload);
        assert_eq!(done["operation_status"], "completed");
        let source = done["path"].as_str().unwrap();
        assert_eq!(recovery::view(&s.borrow()).status, Status::Info(Message::key("backup-cli-completed")));
        let deadline = Instant::now() + Duration::from_secs(5);
        while recovery::view(&s.borrow()).records.is_empty() {
            assert!(Instant::now() < deadline, "CLI history refresh timed out");
            recovery::maintain(&s);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(recovery::view(&s.borrow()).records[0].path, Path::new(source));
        assert_eq!(WorkspaceStore::read_backup(Path::new(source)).unwrap()
            .preference("backup_manifest_version").unwrap().as_deref(), Some(env!("CARGO_PKG_VERSION")));
        let dest = root.path().join("export.db");
        let op = Operation::BackupExport {
            path: dest.display().to_string(),
            source: Some(source.into()),
        };
        let prepared = prepare(&s.borrow(), &op).unwrap();
        c.apply(&s, "export", prepared);
        assert_eq!(finish(&mut c, &s, reload)["operation_status"], "completed");
        let original = WorkspaceStore::read_backup(Path::new(source)).unwrap();
        let exported = WorkspaceStore::read_backup(&dest).unwrap();
        assert!(original.same_backup_content(&exported).unwrap());
        let live = root.path().join("current-workspace.db");
        let prepared = prepare(&s.borrow(), &Operation::BackupExport {
            path: live.display().to_string(), source: None,
        }).unwrap();
        c.apply(&s, "export-current", prepared);
        assert_eq!(finish(&mut c, &s, reload)["operation_status"], "completed");
        assert_eq!(WorkspaceStore::read_backup(&live).unwrap()
            .preference("backup_manifest_version").unwrap().as_deref(), Some(env!("CARGO_PKG_VERSION")));
        let dest = root.path().join("race.db");
        let prepared = prepare(
            &s.borrow(),
            &Operation::BackupExport {
                path: dest.display().to_string(),
                source: None,
            },
        )
        .unwrap();
        std::fs::write(&dest, b"do not replace").unwrap();
        c.apply(&s, "race", prepared);
        assert_eq!(finish(&mut c, &s, reload)["operation_status"], "failed");
        assert!(matches!(recovery::view(&s.borrow()).status, Status::Failed(_)));
        assert_eq!(std::fs::read(dest).unwrap(), b"do not replace");
    }
    #[test]
    fn cleanup_failure_keeps_commit_and_rollback_evidence() {
        use luciddesk_storage::RestoreStatus;
        for (status, expected) in [
            (RestoreStatus::Committed, luciddesk_api::ReceiptOutcome::Partial),
            (RestoreStatus::Unknown, luciddesk_api::ReceiptOutcome::CommitUnknown),
        ] {
            let (data, ui) = failed_restore("restore", Path::new("previous.db"), recovery::RestoreFailure {
                status, error: "cleanup failed".into(), rollback_error: None,
            });
            assert_eq!(data["rollback_path"], "previous.db");
            assert_eq!(luciddesk_api::ApplyReceipt::from_data(Some(&data)).outcome(), expected);
            assert!(matches!(ui, Status::Failed(_)));
        }
    }

    #[test]
    fn restore_warns_before_receipt_access_is_lost() {
        let root = tempfile::tempdir().unwrap();
        let s = state(root.path());
        let mut control = Control::default();
        let path = root.path().join("disabled.db");
        s.borrow().store.save_preference("cli_enabled", "false").unwrap();
        backup(&s, &path);
        s.borrow().store.save_preference("cli_enabled", "true").unwrap();
        let prepared = prepare(&s.borrow(), &Operation::BackupRestore {
            path: path.display().to_string(),
        }).unwrap();
        assert_eq!(prepared.summary["restored_cli_enabled"], false);
        let pending = control.apply(&s, "restore", prepared);
        assert_eq!(pending["restored_cli_enabled"], false);
        assert!(enabled(&s.borrow().store));
        let done = finish(&mut control, &s, reload);
        assert_eq!(done["commit_status"], "committed");
        assert!(!enabled(&s.borrow().store));
    }

    #[test]
    fn restore_rechecks_concurrent_changes_and_preserves_rollback() {
        let root = tempfile::tempdir().unwrap();
        let s = state(root.path());
        let mut c = Control::default();
        let path = root.path().join("saved.db");
        backup(&s, &path);
        let op = Operation::BackupRestore {
            path: path.display().to_string(),
        };
        let prepared = prepare(&s.borrow(), &op).unwrap();
        c.apply(&s, "restore", prepared);
        s.borrow()
            .store
            .save_preference("sentinel", "newer")
            .unwrap();
        let done = finish(&mut c, &s, |_| panic!("must not reload after conflict"));
        assert_eq!(done["commit_status"], "not_committed");
        assert!(Path::new(done["rollback_path"].as_str().unwrap()).exists());
        assert_eq!(
            s.borrow().store.preference("sentinel").unwrap().as_deref(),
            Some("newer")
        );
        let prepared = prepare(&s.borrow(), &op).unwrap();
        c.apply(&s, "restore2", prepared);
        let done = finish(&mut c, &s, reload);
        assert_eq!(done["operation_status"], "completed");
        assert_eq!(s.borrow().store.preference("sentinel").unwrap(), None);
        let rollback = Path::new(done["rollback_path"].as_str().unwrap());
        assert!(WorkspaceStore::is_managed_backup(rollback).unwrap());
        assert_eq!(
            WorkspaceStore::read_backup(rollback)
                .unwrap()
                .preference("sentinel")
                .unwrap()
                .as_deref(),
            Some("newer")
        );
        let copy = rollback.with_file_name("before-restore-20261212-010204-123.db");
        let prepared = prepare(&s.borrow(), &Operation::BackupExport {
            path: copy.display().to_string(), source: Some(rollback.display().to_string()),
        }).unwrap();
        c.apply(&s, "export-rollback", prepared);
        assert_eq!(finish(&mut c, &s, reload)["operation_status"], "completed");
        assert!(!WorkspaceStore::is_managed_backup(&copy).unwrap());
        assert!(WorkspaceStore::is_managed_backup(rollback).unwrap());
    }
    #[test]
    fn reload_failure_rolls_back_and_reports_double_failure() {
        let root = tempfile::tempdir().unwrap();
        let s = state(root.path());
        let mut c = Control::default();
        let path = root.path().join("saved.db");
        backup(&s, &path);
        s.borrow()
            .store
            .save_preference("sentinel", "current")
            .unwrap();
        for fail_twice in [false, true] {
            let prepared = prepare(
                &s.borrow(),
                &Operation::BackupRestore {
                    path: path.display().to_string(),
                },
            )
            .unwrap();
            c.apply(&s, "restore", prepared);
            let mut calls = 0;
            let done = finish(&mut c, &s, |state| {
                calls += 1;
                if calls == 1 || fail_twice {
                    Err("injected reload failure".into())
                } else {
                    reload(state)
                }
            });
            assert_eq!(calls, 2);
            assert_eq!(
                done["commit_status"],
                if fail_twice { "unknown" } else { "rolled_back" }
            );
            assert_eq!(
                s.borrow().store.preference("sentinel").unwrap().as_deref(),
                Some("current")
            );
            assert!(Path::new(done["rollback_path"].as_str().unwrap()).exists());
        }
    }
    #[test]
    fn backup_plan_retains_one_job_and_replays_final_receipt() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let mut snapshot = Snapshot::new();
        let request = |command: &str, id: &str, fields: serde_json::Value| {
            let mut v = json!({"protocol_version":1,"request_id":id,"command":command});
            v.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            serde_json::from_value::<Request>(v).unwrap()
        };
        let context = snapshot
            .respond(
                &mut state.borrow_mut(),
                &request("workspace.get", "context", json!({})),
            )
            .context
            .unwrap();
        let preview = snapshot.respond(&mut state.borrow_mut(),&request("plan.preview","preview",json!({"plan":{"protocol_version":1,"base":context,"operations":[{"op":"backup.create"}]}})));
        assert!(preview.ok, "{preview:?}");
        let apply = request(
            "plan.apply",
            "apply",
            json!({"token":preview.data.unwrap()["plan_token"]}),
        );
        let reply = snapshot.respond_with_preview(&mut state.borrow_mut(), &apply, None);
        assert!(matches!(reply.1, crate::pane::control::plans::Effect::Backup(_)));
        let initial = snapshot.finish_effect(&state, reply);
        assert!(initial.ok);
        let (repeated, effect) = snapshot.respond_with_preview(&mut state.borrow_mut(), &apply, None);
        assert!(matches!(effect, crate::pane::control::plans::Effect::None));
        assert_eq!(initial.data, repeated.data);
        let done = finish(&mut snapshot.backups, &state, reload);
        snapshot.plans.system_result("apply", done.clone());
        assert_eq!(
            snapshot
                .respond(&mut state.borrow_mut(), &apply)
                .data
                .unwrap(),
            done
        );
        assert_eq!(
            query(&state.borrow()).unwrap()["backups"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}
