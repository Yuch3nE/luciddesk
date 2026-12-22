//! Configuration backup history and serialized background operations.
use super::*;
use luciddesk_storage::RestoreStatus;
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Policy {
    pub enabled: bool,
    pub minutes: u64,
    pub keep: usize,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: true,
            minutes: 5,
            keep: 10,
        }
    }
}
impl Policy {
    pub const KEY: &'static str = "backup_policy";

    pub fn load(store: &WorkspaceStore) -> Result<Self, String> {
        Self::decode(store.preference(Self::KEY).map_err(|e| e.to_string()))
    }
    fn decode(raw: Result<Option<String>, String>) -> Result<Self, String> {
        let raw = raw?;
        let Some(raw) = raw else { return Ok(Self::default()); };
        let parts: Vec<_> = raw.split(',').collect();
        if parts.len() != 3 || !matches!(parts[0], "0" | "1") {
            return Err("Invalid backup policy".into());
        }
        let minutes = parts[1].parse().ok().filter(|v| [5, 15, 30, 60].contains(v));
        let keep = parts[2].parse().ok().filter(|v| [10, 20, 50].contains(v));
        match (minutes, keep) {
            (Some(minutes), Some(keep)) => Ok(Self { enabled: parts[0] == "1", minutes, keep }),
            _ => Err("Invalid backup policy".into()),
        }
    }
    pub fn encode(self) -> String {
        format!("{},{},{}", u8::from(self.enabled), self.minutes, self.keep)
    }
    pub fn save(self, store: &WorkspaceStore) -> Result<(), String> {
        store
            .save_preference(Self::KEY, &self.encode())
            .map_err(|e| e.to_string())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BackupKind {
    Automatic,
    Manual,
    BeforeRestore,
}

impl BackupKind {
    fn key(self) -> &'static str {
        match self {
            Self::Automatic => "ui-automatic",
            Self::Manual => "ui-manual",
            Self::BeforeRestore => "ui-before-restore",
        }
    }

    pub(super) fn label(self) -> &'static str {
        crate::i18n::text(self.key())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Message {
    Text(String),
    Localized(&'static str, Vec<(&'static str, Message)>),
}

impl Message {
    pub(super) fn key(key: &'static str) -> Self {
        Self::Localized(key, Vec::new())
    }

    pub(super) fn format(key: &'static str, args: impl Into<Vec<(&'static str, Self)>>) -> Self {
        Self::Localized(key, args.into())
    }

    pub(super) fn render(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Localized(key, args) if args.is_empty() => crate::i18n::text(key).into(),
            Self::Localized(key, args) => {
                let args: Vec<_> = args.iter().map(|(name, value)| (*name, value.render())).collect();
                crate::i18n::format(key, &args)
            }
        }
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self { Self::Text(text) }
}

impl From<luciddesk_storage::StoreError> for Message {
    fn from(error: luciddesk_storage::StoreError) -> Self {
        match error {
            luciddesk_storage::StoreError::MissingBackupConfig => Self::key("backup-config-missing"),
            other => other.to_string().into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Status {
    #[default]
    Pending,
    Info(Message),
    Failed(Message),
}

impl Status {
    pub(super) fn render(&self) -> String {
        match self {
            Self::Pending => crate::i18n::text("backup-status-pending").into(),
            Self::Info(message) | Self::Failed(message) => message.render(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub path: PathBuf,
    pub date: String,
    pub kind: BackupKind,
    pub bytes: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct View {
    pub records: Arc<[Record]>,
    pub status: Status,
    pub busy: bool,
    pub undo: Option<PathBuf>,
}
struct Completed {
    result: Result<Outcome, Message>,
    records: Option<Arc<[Record]>>,
}
struct RestoreInput {
    original: PathBuf,
    temporary: tempfile::TempDir,
    count: usize,
    version: Option<String>,
    missing: Vec<String>,
}
impl RestoreInput {
    fn path(&self) -> PathBuf {
        self.temporary.path().join(STAGED_BACKUP)
    }
}
enum Outcome {
    Saved(Message),
    HistoryLoaded,
    BackupSaved(Message, u64),
    Unchanged(u64),
    Inspect(RestoreInput),
    ReadyRestore(RestoreInput, PathBuf, u64),
}
pub(super) struct Manager {
    pub view: View,
    receiver: Option<mpsc::Receiver<Completed>>,
    history: Option<mpsc::Receiver<Vec<Record>>>,
    history_again: bool,
    observed: u64,
    checked: Option<u64>,
    changed: Instant,
    attempted: Instant,
    initialized: bool,
}
impl Default for Manager {
    fn default() -> Self {
        Self {
            view: View::default(),
            receiver: None,
            history: None,
            history_again: false,
            observed: 0,
            checked: None,
            changed: Instant::now(),
            attempted: Instant::now() - Duration::from_secs(3600),
            initialized: false,
        }
    }
}
pub(super) fn directory(s: &PaneApp) -> Result<PathBuf, Message> {
    let runtime = s.runtime
        .as_ref()
        .ok_or_else(|| Message::key("backup-runtime-state-missing"))?;
    runtime.path.parent()
        .map(|p| p.join("backups"))
        .ok_or_else(|| Message::key("configuration-directory-path-unavailable"))
}

const MAX_BACKUP_BYTES: u64 = 64 * 1024 * 1024;
pub(super) const STAGED_BACKUP: &str = "restore.db";

pub(super) fn validate_backup_path(path: &Path) -> Result<(), Message> {
    if !path.is_absolute() || path.to_string_lossy().contains(['\0', '\r', '\n'])
        || path.components().any(|part| matches!(part, std::path::Component::Normal(name) if name.to_string_lossy().contains(':')))
    {
        return Err(Message::key("backup-source-path-invalid"));
    }
    Ok(())
}

pub(super) struct BackupPaths {
    workspace: Option<PathBuf>,
    config: Option<PathBuf>,
}

impl BackupPaths {
    pub(super) fn new(state: &PaneApp) -> Self {
        Self {
            workspace: state.runtime.as_ref().map(|runtime| runtime.path.clone()),
            config: state.store.config_path(),
        }
    }

    fn reserved_name(path: &Path) -> bool {
        let name = path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase());
        name.as_deref().is_some_and(|name| {
            matches!(name, "workspace.db" | "workspace.db-wal" | "workspace.db-shm" | "config.toml")
        })
    }

    fn live_path(&self, path: &Path, resolved: Option<&Path>) -> bool {
        [self.workspace.as_deref(), self.config.as_deref()].into_iter().flatten().any(|live| {
            live == path
                || resolved.is_some_and(|target| live.canonicalize().ok().as_deref() == Some(target))
        })
    }

    pub(super) fn reserved(&self, path: &Path) -> bool {
        if Self::reserved_name(path) {
            return true;
        }
        let resolved = path.canonicalize().ok();
        self.live_path(path, resolved.as_deref())
            || resolved.as_deref().is_some_and(Self::reserved_name)
    }

    pub(super) fn stage(&self, path: &Path) -> Result<tempfile::TempDir, Message> {
        self.stage_with_source(path).map(|(temporary, _)| temporary)
    }

    fn stage_with_source(&self, path: &Path) -> Result<(tempfile::TempDir, std::fs::File), Message> {
        use std::{io::Read, os::windows::fs::OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

        validate_backup_path(path)?;
        if Self::reserved_name(path) {
            return Err(Message::key("backup-source-path-reserved"));
        }
        let resolved = path.canonicalize().map_err(|error| error.to_string())?;
        if Self::reserved_name(&resolved) || self.live_path(path, Some(&resolved)) {
            return Err(Message::key("backup-source-path-reserved"));
        }
        // Hold a read-only share while copying the source. An open writer or a
        // replacement at this path must not race with the frozen snapshot.
        let mut input = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
            .open(&resolved).map_err(|error| error.to_string())?;
        let metadata = input.metadata().map_err(|error| error.to_string())?;
        let mut wal = resolved.into_os_string();
        wal.push("-wal");
        if !metadata.is_file() || Path::new(&wal).try_exists().map_err(|error| error.to_string())? {
            return Err(Message::key("backup-source-not-standalone"));
        }
        if metadata.len() > MAX_BACKUP_BYTES {
            return Err(Message::key("backup-source-size-limit"));
        }
        let temporary = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut output = std::fs::File::create(temporary.path().join(STAGED_BACKUP))
            .map_err(|error| error.to_string())?;
        let copied = std::io::copy(&mut (&mut input).take(MAX_BACKUP_BYTES + 1), &mut output)
            .map_err(|error| error.to_string())?;
        if copied > MAX_BACKUP_BYTES {
            return Err(Message::key("backup-source-size-limit"));
        }
        Ok((temporary, input))
    }
}

const MANIFEST_VERSION: &str = "backup_manifest_version";

pub(super) fn snapshot(store: &WorkspaceStore) -> Result<WorkspaceStore, String> {
    let snapshot = store.backup_snapshot().map_err(|error| error.to_string())?;
    snapshot.save_preference(MANIFEST_VERSION, env!("CARGO_PKG_VERSION"))
        .map_err(|error| error.to_string())?;
    Ok(snapshot)
}

fn require_saved_workspace(state: &PaneApp) -> Result<(), Message> {
    if hybrid::workspace_save_pending(state) {
        return Err(Message::key("backup-workspace-save-pending"));
    }
    Ok(())
}

fn name(label: &str) -> String {
    let mut time = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    unsafe {
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&raw mut time);
    }
    format!(
        "{label}-{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}.db",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds
    )
}
pub(super) fn records(directory: &Path) -> std::io::Result<Vec<Record>> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut result = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "db") {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let kind = if name.starts_with("auto-") {
            BackupKind::Automatic
        } else if name.starts_with("before-restore-") {
            BackupKind::BeforeRestore
        } else {
            BackupKind::Manual
        };
        let modified = metadata.modified().ok();
        result.push((modified.unwrap_or(SystemTime::UNIX_EPOCH), Record {
            path,
            date: folder::modified_text(modified),
            kind,
            bytes: metadata.len(),
        }));
    }
    result.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.path.cmp(&a.1.path)));
    Ok(result.into_iter().map(|(_, r)| r).collect())
}
fn cleanup(directory: &Path, prefix: &str, keep: usize) -> Option<Message> {
    let mut failed = 0;
    for record in records(directory).unwrap_or_default()
        .into_iter()
        .filter(|r| r.path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(prefix)))
        .skip(keep)
    {
        if std::fs::remove_file(record.path).is_err() {
            failed += 1;
        }
    }
    (failed > 0).then(|| Message::format("ui-old-backups-not-removed", [("failed", failed.to_string().into())]))
}
fn save_snapshot(
    store: &WorkspaceStore,
    directory: &Path,
    label: &str,
    keep: usize,
) -> Result<(PathBuf, Option<Message>), String> {
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let mut path = directory.join(name(label));
    // Never overwrite another snapshot, even when the clock moves backwards.
    if path.exists() {
        path = directory.join(format!(
            "{label}-{}.db",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
    }
    store.export_backup(&path).map_err(|e| e.to_string())?;
    let warning = match label {
        "auto" => cleanup(directory, "auto-", keep),
        "before-restore" => cleanup(directory, "before-restore-", 5),
        _ => None,
    };
    Ok((path, warning))
}
fn begin(
    state: &Rc<RefCell<PaneApp>>,
    label: &'static str,
    work: impl FnOnce(PathBuf) -> Result<Outcome, Message> + Send + 'static,
) -> Result<(), Message> {
    let mut s = state.borrow_mut();
    let directory = directory(&s)?;
    let wake = s.wake.clone();
    let manager = &mut s.runtime.as_mut().unwrap().backup;
    if manager.view.busy {
        return Err(Message::key("ui-a-backup-task-is-running-please-wait"));
    }
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("configuration-backup".into())
        .spawn(move || {
            let result = work(directory.clone());
            let _ = tx.send(Completed {
                result,
                records: records(&directory).ok().map(Into::into),
            });
            wake.notify();
        })
        .map_err(|e| e.to_string())?;
    manager.receiver = Some(rx);
    start_status(&mut s, label);
    Ok(())
}
pub(super) fn view(state: &PaneApp) -> View {
    state
        .runtime
        .as_ref()
        .map(|r| r.backup.view.clone())
        .unwrap_or_default()
}

fn repaint_settings(state: &PaneApp) {
    if let Some(settings) = &state.settings {
        unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(settings.hwnd().cast(), std::ptr::null(), 0); }
    }
}

pub(super) fn start_status(state: &mut PaneApp, label: &'static str) {
    let manager = &mut state.runtime.as_mut().unwrap().backup;
    // A scan started before this operation may have missed files it changes.
    manager.history = None;
    manager.history_again = false;
    manager.initialized = true;
    manager.view.busy = true;
    manager.view.status = Status::Info(Message::key(label));
    repaint_settings(state);
}

pub(super) fn refresh_history(state: &Rc<RefCell<PaneApp>>) {
    let Ok(mut state) = state.try_borrow_mut() else { return; };
    let Ok(directory) = directory(&state) else { return; };
    let wake = state.wake.clone();
    let manager = &mut state.runtime.as_mut().unwrap().backup;
    if manager.view.busy {
        return;
    }
    if manager.history.is_some() {
        manager.history_again = true;
        return;
    }
    let (sender, receiver) = mpsc::channel();
    if std::thread::Builder::new().name("backup-history".into()).spawn(move || {
        if let Ok(records) = records(&directory) {
            let _ = sender.send(records);
        }
        drop(sender);
        wake.notify();
    }).is_ok() {
        manager.history = Some(receiver);
    }
}

fn replace_records(view: &mut View, records: Arc<[Record]>) -> bool {
    let mut changed = view.records != records;
    if changed {
        view.records = records;
    }
    if view.undo.as_ref().is_some_and(|path| !view.records.iter().any(|record| &record.path == path)) {
        view.undo = None;
        changed = true;
    }
    changed
}

fn poll_history(state: &Rc<RefCell<PaneApp>>) {
    let again = {
        let mut state = state.borrow_mut();
        let Some(runtime) = &mut state.runtime else { return; };
        let manager = &mut runtime.backup;
        let Some(receiver) = &manager.history else { return; };
        let result = receiver.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        manager.history = None;
        let again = std::mem::take(&mut manager.history_again);
        if let Ok(records) = result
            && replace_records(&mut manager.view, records.into())
        {
            repaint_settings(&state);
        }
        again
    };
    if again {
        refresh_history(state);
    }
}

pub(super) fn finish_cli(state: &Rc<RefCell<PaneApp>>, status: Status) {
    state.borrow_mut().runtime.as_mut().unwrap().backup.view.busy = false;
    set_status(state, status);
    refresh_history(state);
}

pub(super) fn maintain(state: &Rc<RefCell<PaneApp>>) {
    poll_history(state);
    let completed = {
        let mut s = state.borrow_mut();
        let Some(runtime) = s.runtime.as_mut() else {
            return;
        };
        runtime
            .backup
            .receiver
            .as_ref()
            .and_then(|rx| match rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Disconnected) => Some(Completed {
                    result: Err(Message::key("ui-backup-task-ended-unexpectedly-try-again")),
                    records: None,
                }),
                _ => None,
            })
    };
    if let Some(completed) = completed {
        let history_loaded = completed.records.is_some();
        {
            let mut s = state.borrow_mut();
            let m = &mut s.runtime.as_mut().unwrap().backup;
            m.receiver = None;
            m.view.busy = false;
            if let Some(records) = completed.records {
                replace_records(&mut m.view, records);
            }
        }
        match completed.result {
            Ok(Outcome::Saved(message)) => set_status(state, Status::Info(message)),
            Ok(Outcome::HistoryLoaded) if history_loaded => {
                let current = view(&state.borrow());
                let message = current.records.first().map_or_else(
                    || Message::key("ui-no-backup-history"),
                    |record| Message::format("ui-last-backup", [("arg0", record.date.clone().into())]),
                );
                set_status(state, Status::Info(message));
            }
            Ok(Outcome::HistoryLoaded) => {
                set_status(state, Status::Failed(Message::key("backup-history-unavailable")));
            }
            Ok(Outcome::BackupSaved(message, revision)) => {
                state.borrow_mut().runtime.as_mut().unwrap().backup.checked = Some(revision);
                set_status(state, Status::Info(message));
            }
            Ok(Outcome::Unchanged(revision)) => {
                state.borrow_mut().runtime.as_mut().unwrap().backup.checked = Some(revision);
                set_status(state, Status::Info(Message::key("ui-configuration-unchanged-no-new-backup-needed")));
            }
            Ok(Outcome::Inspect(input)) => {
                defer_restore(state, move |state| confirm_restore(state, input));
            }
            Ok(Outcome::ReadyRestore(input, rollback, revision)) => {
                defer_restore(state, move |state| {
                    apply_restore(state, input, rollback, revision);
                });
            }
            Err(error) => set_status(state, Status::Failed(Message::format("backup-task-failed", [("error", error)]))),
        }
        return;
    }
    let due = {
        let mut s = state.borrow_mut();
        let policy = match Policy::load(&s.store) {
            Ok(policy) => policy,
            Err(error) => {
                drop(s);
                set_status(state, Status::Failed(Message::format("backup-policy-unavailable", [("error", error.into())])));
                return;
            }
        };
        let changes = s.store.change_count();
        let workspace_save_pending = hybrid::workspace_save_pending(&s);
        let Some(r) = s.runtime.as_mut() else {
            return;
        };
        let m = &mut r.backup;
        if changes != m.observed {
            m.observed = changes;
            m.changed = Instant::now();
        }
        if m.view.busy {
            false
        } else if !m.initialized {
            m.initialized = true;
            drop(s);
            let _ = begin(state, "ui-loading-backup-history", |_| Ok(Outcome::HistoryLoaded));
            return;
        } else {
            policy.enabled
                && !workspace_save_pending
                && m.checked != Some(changes)
                && m.changed.elapsed() >= Duration::from_secs(10)
                && m.attempted.elapsed() >= Duration::from_secs(policy.minutes * 60)
        }
    };
    if due {
        if let Some(r) = state.borrow_mut().runtime.as_mut() {
            r.backup.attempted = Instant::now();
        }
        if let Err(error) = create(state, true) {
            set_status(state, Status::Failed(Message::format("ui-automatic-backup-failed", [("error", error)])));
        }
    }
}

fn defer_restore(
    state: &Rc<RefCell<PaneApp>>,
    action: impl FnOnce(&Rc<RefCell<PaneApp>>) + 'static,
) {
    let weak = Rc::downgrade(state);
    let queued = window::defer_action(move || {
        if let Some(state) = weak.upgrade() {
            action(&state);
        }
    });
    restore_dispatch_result(state, queued);
}

fn restore_dispatch_result(state: &Rc<RefCell<PaneApp>>, queued: bool) {
    state.borrow_mut().runtime.as_mut().unwrap().backup.view.busy = queued;
    if !queued {
        set_status(state, Status::Failed(Message::key("backup-request-not-scheduled")));
    }
}
pub(super) fn deadline(s: &PaneApp) -> Option<Instant> {
    let manager = &s.runtime.as_ref()?.backup;
    if manager.view.busy {
        return None; // Completion is delivered by Wake.
    }
    let policy = Policy::load(&s.store).ok()?;
    if !manager.initialized {
        return Some(Instant::now());
    }
    if hybrid::workspace_save_pending(s) {
        return None;
    }
    (policy.enabled && manager.checked != Some(s.store.change_count())).then(|| {
        (manager.changed + Duration::from_secs(10))
            .max(manager.attempted + Duration::from_secs(policy.minutes * 60))
    })
}
fn set_status(state: &Rc<RefCell<PaneApp>>, status: Status) {
    let mut state = state.borrow_mut();
    if let Some(r) = state.runtime.as_mut() {
        r.backup.view.status = status;
    }
    repaint_settings(&state);
}
fn create(state: &Rc<RefCell<PaneApp>>, automatic: bool) -> Result<(), Message> {
    if view(&state.borrow()).busy {
        return Err(Message::key("ui-a-backup-task-is-running-please-wait"));
    }
    let (snapshot, policy, revision) = {
        let s = state.borrow();
        require_saved_workspace(&s)?;
        (
            snapshot(&s.store)?,
            Policy::load(&s.store)?,
            s.store.change_count(),
        )
    };
    begin(state, "ui-creating-backup", move |directory| {
        if automatic {
            if let Some(previous) = records(&directory).unwrap_or_default().first() {
                if WorkspaceStore::backup_file_content(&previous.path)
                    .ok()
                    .as_ref()
                    == Some(&snapshot.backup_content().map_err(|e| e.to_string())?)
                {
                    return Ok(Outcome::Unchanged(revision));
                }
            }
        }
        let (_, warning) = save_snapshot(
            &snapshot,
            &directory,
            if automatic { "auto" } else { "manual" },
            policy.keep,
        )?;
        let kind = if automatic { BackupKind::Automatic } else { BackupKind::Manual };
        let message = Message::format("ui-backup-completed", [
            ("arg0", Message::key(kind.key())),
            ("warning", warning.unwrap_or_else(|| String::new().into())),
        ]);
        Ok(Outcome::BackupSaved(message, revision))
    })
}
fn choose(owner: isize, export: bool) -> Result<Option<PathBuf>, String> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    unsafe {
        let dialog: IFileDialog = if export {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
            windows::core::Interface::cast(&d).map_err(|e| e.to_string())?
        } else {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
            windows::core::Interface::cast(&d).map_err(|e| e.to_string())?
        };
        dialog
            .SetOptions(
                FOS_FORCEFILESYSTEM
                    | FOS_PATHMUSTEXIST
                    | FOS_NOCHANGEDIR
                    | if export {
                        FOS_OVERWRITEPROMPT
                    } else {
                        FOS_FILEMUSTEXIST
                    },
            )
            .map_err(|e| e.to_string())?;
        dialog
            .SetTitle(if export {
                windows::core::PCWSTR(crate::i18n::wide("ui-export-luciddesk-configuration"))
            } else {
                windows::core::PCWSTR(crate::i18n::wide("ui-restore-luciddesk-configuration"))
            })
            .map_err(|e| e.to_string())?;
        dialog
            .SetFileTypes(&[Common::COMDLG_FILTERSPEC {
                pszName: windows::core::PCWSTR(crate::i18n::wide("ui-luciddesk-configuration-db")),
                pszSpec: windows::core::w!("*.db"),
            }])
            .map_err(|e| e.to_string())?;
        dialog
            .SetDefaultExtension(windows::core::w!("db"))
            .map_err(|e| e.to_string())?;
        if export {
            dialog
                .SetFileName(&windows::core::HSTRING::from(name("LucidDesk")))
                .map_err(|e| e.to_string())?;
        }
        if let Err(e) = dialog.Show(Some(windows::Win32::Foundation::HWND(owner as _))) {
            if e.code().0 as u32 == 0x800704c7 {
                return Ok(None);
            }
            return Err(e.to_string());
        }
        let item = dialog.GetResult().map_err(|e| e.to_string())?;
        let raw = item
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(|e| e.to_string())?;
        use std::os::windows::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_wide(raw.as_wide()));
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(Some(path))
    }
}

fn confirm_restore(state: &Rc<RefCell<PaneApp>>, input: RestoreInput) {
    let owner = state
        .borrow()
        .settings
        .as_ref()
        .map_or(0, |w| w.hwnd() as isize);
    let missing = if input.missing.is_empty() {
        String::new()
    } else {
        crate::i18n::format("ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept", &[("arg0", format!("{}", input.missing.join("\n")))])
    };
    let version = input.version.as_deref().unwrap_or_else(|| crate::i18n::text("ui-legacy-backup"));
    let text = crate::i18n::format("ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres", &[("arg0", input.count.to_string()), ("arg1", version.into()), ("arg2", input.original.display().to_string()), ("missing", missing)]);
    if !crate::error_report::confirm(owner, crate::i18n::text("ui-restore-backup"), &text)
    {
        state
            .borrow_mut()
            .runtime
            .as_mut()
            .unwrap()
            .backup
            .view
            .busy = false;
        set_status(state, Status::Info(Message::key("ui-restore-canceled")));
        return;
    }
    state
        .borrow_mut()
        .runtime
        .as_mut()
        .unwrap()
        .backup
        .view
        .busy = false;
    let result = (|| {
        let (snapshot, revision) = {
            let s = state.borrow();
            require_saved_workspace(&s)?;
            (snapshot(&s.store)?, s.store.change_count())
        };
        begin(state, "ui-backing-up-current-state", move |directory| {
            let (rollback, _) = save_snapshot(&snapshot, &directory, "before-restore", 5)?;
            Ok(Outcome::ReadyRestore(input, rollback, revision))
        })
    })();
    if let Err(e) = result {
        set_status(state, Status::Failed(Message::format("ui-restore-not-performed", [("e", e)])));
    }
}
fn apply_restore(state: &Rc<RefCell<PaneApp>>, input: RestoreInput, rollback: PathBuf, revision: u64) {
    if state.borrow().store.change_count() != revision || hybrid::workspace_save_pending(&state.borrow()) {
        state.borrow_mut().runtime.as_mut().unwrap().backup.view.busy = false;
        set_status(state, Status::Failed(Message::key("backup-restore-state-changed")));
        return;
    }
    apply_restore_with(state, input, rollback, runtime::reload);
}
pub(super) struct RestoreFailure {
    pub status: RestoreStatus,
    pub error: String,
    pub rollback_error: Option<String>,
}

impl RestoreFailure {
    pub(super) fn not_committed(error: String) -> Self {
        Self { status: RestoreStatus::NotCommitted, error, rollback_error: None }
    }

    fn after_rollback(
        mut error: String,
        restored: Result<(), Self>,
        reload: impl FnOnce() -> Result<(), String>,
    ) -> Self {
        let rollback_error = match restored {
            Err(e) if e.status != RestoreStatus::Committed => Some(e.error),
            result => {
                // A committed rollback can still report a cleanup problem. Keep
                // that detail without telling callers the old state was lost.
                if let Err(cleanup) = result {
                    error.push_str(&format!(" (rollback cleanup: {})", cleanup.error));
                }
                reload().err()
            }
        };
        Self {
            status: if rollback_error.is_some() { RestoreStatus::Unknown } else { RestoreStatus::RolledBack },
            error,
            rollback_error,
        }
    }

    pub(super) fn message(&self, rollback: &std::path::Path) -> Message {
        let error = Message::Text(self.error.clone());
        if let Some(e) = &self.rollback_error {
            return Message::format("ui-restore-failed-rollback-failed-previous-backup", [
                ("error", error), ("e", e.clone().into()), ("arg0", rollback.display().to_string().into()),
            ]);
        }
        match self.status {
            RestoreStatus::NotCommitted => Message::format("ui-restore-not-performed", [("e", error)]),
            RestoreStatus::RolledBack => Message::format("ui-restore-failed-rolled-back", [("error", error)]),
            _ => Message::format("backup-task-failed", [("error", error)]),
        }
    }
}

// Release the store borrow before reloading windows. A failed cleanup still
// requires a reload when storage has already replaced both live resources.
pub(super) fn restore_and_reload(
    state: &Rc<RefCell<PaneApp>>,
    input: &std::path::Path,
    rollback: &std::path::Path,
    mut reload: impl FnMut(&Rc<RefCell<PaneApp>>) -> Result<(), String>,
) -> Result<(), RestoreFailure> {
    let restore = |path: &std::path::Path| {
        state.borrow_mut().store.restore_backup_tracked(path)
            .map_err(|(status, error)| RestoreFailure { status, error: error.to_string(), rollback_error: None })
    };
    let saved = restore(input);
    if matches!(&saved, Err(e) if e.status != RestoreStatus::Committed) {
        return saved;
    }
    if let Err(mut error) = reload(state) {
        if let Err(cleanup) = saved {
            error.push_str(&format!(" (restore cleanup: {})", cleanup.error));
        }
        return Err(RestoreFailure::after_rollback(error, restore(rollback), || reload(state)));
    }
    state.borrow_mut().runtime.as_mut().unwrap().backup.view.undo = Some(rollback.to_owned());
    saved
}

fn apply_restore_with(
    state: &Rc<RefCell<PaneApp>>,
    input: RestoreInput,
    rollback: PathBuf,
    reload: impl FnMut(&Rc<RefCell<PaneApp>>) -> Result<(), String>,
) {
    let status = match restore_and_reload(state, &input.path(), &rollback, reload) {
        Ok(()) => Status::Info(Message::key("ui-restored-you-can-undo-this-restore")),
        Err(failure) => Status::Failed(failure.message(&rollback)),
    };
    state.borrow_mut().runtime.as_mut().unwrap().backup.view.busy = false;
    set_status(state, status);
}
pub(super) fn request(state: &Rc<RefCell<PaneApp>>, event: &Event) {
    request_with_success(state, event, || {});
}

pub(super) fn request_with_success(
    state: &Rc<RefCell<PaneApp>>,
    event: &Event,
    on_success: impl FnOnce() + 'static,
) {
    let event = event.clone();
    let weak = Rc::downgrade(state);
    if !window::defer_action(move || {
        if let Some(state) = weak.upgrade() {
            match execute(&state, &event) {
                Ok(()) => on_success(),
                Err(e) => {
                    let detail = e.render();
                    set_status(&state, Status::Failed(Message::format("configuration-operation-failed", [("e", e)])));
                    window::error(&detail);
                }
            }
        }
    }) {
        set_status(state, Status::Failed(Message::key("backup-request-not-scheduled")));
    }
}
fn execute(state: &Rc<RefCell<PaneApp>>, event: &Event) -> Result<(), Message> {
    if view(&state.borrow()).busy {
        return Err(Message::key("ui-a-backup-task-is-running-please-wait"));
    }
    let owner = state
        .borrow()
        .settings
        .as_ref()
        .map_or(0, |w| w.hwnd() as isize);
    if matches!(event, Event::ReloadConfig) {
        require_saved_workspace(&state.borrow())?;
        state
            .borrow()
            .store
            .reload_config()
            .map_err(|e| e.to_string())?;
        runtime::reload(state)?;
        set_status(state, Status::Info(Message::key("configuration-reloaded")));
        return Ok(());
    }
    if matches!(event, Event::OpenConfigDirectory | Event::OpenBackups) {
        let path = if matches!(event, Event::OpenBackups) {
            directory(&state.borrow())?
        } else {
            state
                .borrow()
                .store
                .config_path()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .ok_or_else(|| Message::key("configuration-directory-path-unavailable"))?
        };
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        return open_shell_identity(owner, &folder::identity(path)).map_err(|e| e.to_string().into());
    }
    match event {
        Event::CreateBackup => create(state, false),
        Event::RestoreBackup | Event::RestoreBackupPath(_) => {
            require_saved_workspace(&state.borrow())?;
            let path = if let Event::RestoreBackupPath(path) = event {
                path.clone()
            } else {
                let Some(path) = choose(owner, false)? else {
                    return Ok(());
                };
                path
            };
            let paths = {
                let state = state.borrow();
                require_saved_workspace(&state)?;
                BackupPaths::new(&state)
            };
            begin(state, "ui-validating-backup", move |_| {
                let temporary = paths.stage(&path)?;
                let (backup, workspace) = WorkspaceStore::validate_backup(&temporary.path().join(STAGED_BACKUP))?;
                let version = backup.preference(MANIFEST_VERSION)?;
                let count = workspace.panels().len();
                let missing = workspace
                    .panels()
                    .iter()
                    .filter_map(|p| p.folder())
                    .filter(|p| !p.is_dir())
                    .take(5)
                    .map(|p| p.display().to_string())
                    .collect();
                Ok(Outcome::Inspect(RestoreInput {
                    original: path,
                    temporary,
                    count,
                    version,
                    missing,
                }))
            })
        }
        Event::DeleteBackup(path) => {
            let root = directory(&state.borrow())?
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let path = path.canonicalize().map_err(|e| e.to_string())?;
            if path.parent() != Some(root.as_path()) || path.extension().is_none_or(|e| e != "db") {
                return Err(Message::key("ui-only-records-in-the-backup-folder-can-be-deleted"));
            }
            if !crate::error_report::confirm(owner,
                crate::i18n::text("ui-delete-backup"),
                crate::i18n::text("ui-delete-this-backup-your-current-configuration-will-not-change"))
            {
                return Ok(());
            }
            begin(state, "ui-deleting", move |_| {
                std::fs::remove_file(path).map_err(|e| e.to_string())?;
                Ok(Outcome::Saved(Message::key("ui-backup-deleted")))
            })
        }
        Event::ExportBackup | Event::ExportBackupPath(_) => {
            if matches!(event, Event::ExportBackup) {
                require_saved_workspace(&state.borrow())?;
            }
            let Some(path) = choose(owner, true)? else {
                return Ok(());
            };
            let source = if let Event::ExportBackupPath(source) = event { Some(source.as_path()) } else { None };
            export(state, source, path)
        }
        _ => Ok(()),
    }
}

enum BackupExport {
    History(PathBuf),
    Snapshot(WorkspaceStore),
}

fn export(state: &Rc<RefCell<PaneApp>>, source: Option<&Path>, path: PathBuf) -> Result<(), Message> {
    let paths = BackupPaths::new(&state.borrow());
    let source = if let Some(source) = source {
        BackupExport::History(source.to_owned())
    } else {
        let state = state.borrow();
        require_saved_workspace(&state)?;
        BackupExport::Snapshot(snapshot(&state.store)?)
    };
    begin(state, "ui-exporting", move |_| {
        validate_backup_path(&path)?;
        if paths.reserved(&path) {
            return Err(Message::key("backup-export-path-reserved"));
        }
        let (snapshot, _source_lock) = match source {
            BackupExport::History(source) => {
                let (staged, source_file) = paths.stage_with_source(&source)?;
                ensure_distinct_backup_destination(&source, &source_file, &path)?;
                let (snapshot, _) = WorkspaceStore::validate_backup(&staged.path().join(STAGED_BACKUP))?;
                (snapshot, Some(source_file))
            }
            BackupExport::Snapshot(snapshot) => (snapshot, None),
        };
        snapshot.export_backup_replace(&path)?;
        Ok(Outcome::Saved(Message::format("ui-exported", [("arg0", path.display().to_string().into())])))
    })
}

fn ensure_distinct_backup_destination(
    source_path: &Path,
    source: &std::fs::File,
    destination: &Path,
) -> Result<(), Message> {
    use std::{io, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}};
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    fn identity(file: &std::fs::File) -> io::Result<Option<(u32, u32, u32)>> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // Some virtual filesystems report a zero file index for every entry.
        Ok((info.nFileIndexHigh != 0 || info.nFileIndexLow != 0)
            .then_some((info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow)))
    }

    let destination_file = match std::fs::OpenOptions::new().access_mode(0).open(destination) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string().into()),
    };
    let same = match (
        identity(source).map_err(|error| error.to_string())?,
        identity(&destination_file).map_err(|error| error.to_string())?,
    ) {
        (Some(source_id), Some(destination_id)) => source_id == destination_id,
        _ => match (source_path.canonicalize(), destination.canonicalize()) {
            (Ok(source_canonical), Ok(destination_canonical)) => source_canonical == destination_canonical,
            _ => false,
        },
    };
    if same {
        return Err(Message::key("backup-export-source-is-destination"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn committed_rollback_with_cleanup_error_depends_on_the_second_reload() {
        for reloaded in [true, false] {
            let cleanup = RestoreFailure {
                status: RestoreStatus::Committed,
                error: "cleanup failed".into(),
                rollback_error: None,
            };
            let result = RestoreFailure::after_rollback("first reload".into(), Err(cleanup), || {
                if reloaded { Ok(()) } else { Err("second reload".into()) }
            });
            assert!(result.error.contains("first reload") && result.error.contains("cleanup failed"));
            if reloaded {
                assert_eq!(result.status, RestoreStatus::RolledBack);
                assert!(result.rollback_error.is_none());
            } else {
                assert_eq!(result.status, RestoreStatus::Unknown);
                assert_eq!(result.rollback_error.as_deref(), Some("second reload"));
            }
        }
    }

    #[test]
    fn backup_task_reports_missing_runtime_before_resolving_directory() {
        let app = Rc::new(RefCell::new(super::super::tests::test_state()));
        assert!(app.borrow().runtime.is_none());
        let missing = Message::key("backup-runtime-state-missing");
        assert_eq!(directory(&app.borrow()).unwrap_err(), missing);
        assert_eq!(begin(&app, "unused", |_| panic!("must not start a worker without runtime state")).unwrap_err(), missing);

        // A missing parent is a path derivation error, not a permission error.
        app.borrow_mut().runtime = Some(runtime::State::new(PathBuf::from(r"C:\")));
        let missing_path = Message::key("configuration-directory-path-unavailable");
        assert_eq!(begin(&app, "unused", |_| panic!("must not start a worker without a directory path")).unwrap_err(), missing_path);
        let app = app.borrow();
        let manager = &app.runtime.as_ref().unwrap().backup;
        assert!(!manager.view.busy);
        assert!(manager.receiver.is_none());
    }

    #[test]
    fn backup_directory_resolution_does_not_claim_to_check_access() {
        let root = tempfile::tempdir().unwrap();
        let absent = root.path().join("not-created");
        let mut app = super::super::tests::test_state();
        app.runtime = Some(runtime::State::new(absent.join("workspace.db")));
        assert_eq!(directory(&app).unwrap(), absent.join("backups"));
        assert!(!absent.exists());
    }

    #[test]
    fn backup_defaults_only_apply_to_missing_preferences() {
        assert_eq!(super::Policy::decode(Ok(None)).unwrap(), super::Policy::default());
        assert!(super::Policy::decode(Err("database read failed".into())).is_err());
        for raw in ["", "bad", "1,5,1", "x,5,10"] {
            assert!(super::Policy::decode(Ok(Some(raw.into()))).is_err());
        }
        let policy = super::Policy::decode(Ok(Some("0,30,50".into()))).unwrap();
        assert!(!policy.enabled);
        assert_eq!(policy.keep, 50);
    }

    #[test]
    fn completion_reaches_runtime_without_dispatching_timers() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        state.borrow_mut().workspace = Workspace::default();
        Policy { enabled: false, ..Default::default() }.save(&state.borrow().store).unwrap();
        state.borrow_mut().runtime.as_mut().unwrap().backup.initialized = true;
        let supervisor = runtime::supervisor(&state).unwrap();
        begin(&state, "ui-loading-backup-history", |_| {
            Ok(Outcome::Saved(Message::Text("event delivered".into())))
        }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while view(&state.borrow()).busy && Instant::now() < deadline {
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&raw mut message, supervisor.hwnd().cast(), wake::READY, wake::READY, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!view(&state.borrow()).busy);
        assert_eq!(view(&state.borrow()).status.render(), "event delivered");
    }

    #[test]
    fn backup_views_share_history_and_keep_previous_snapshot_stable() {
        let mut current = super::View {
            records: (0..1000).map(|index| super::Record {
                path: std::path::PathBuf::from(format!("backup-{index}.db")),
                date: "2026-09-14".into(), kind: super::BackupKind::Manual, bytes: 1024,
            }).collect(), ..Default::default()
        };
        let previous = current.clone();
        assert!(std::sync::Arc::ptr_eq(&current.records, &previous.records));
        current.records = Default::default();
        assert_eq!(previous.records.len(), 1000);
    }

    #[test]
    fn refreshing_history_applies_external_changes_and_keeps_records_on_scan_error() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let directory = directory(&state.borrow()).unwrap();
        std::fs::create_dir(&directory).unwrap();
        let undo = directory.join("before-restore-1.db");
        std::fs::write(&undo, b"previous").unwrap();
        state.borrow_mut().runtime.as_mut().unwrap().backup.view.undo = Some(undo.clone());
        let wait = || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while state.borrow().runtime.as_ref().unwrap().backup.history.is_some() {
                assert!(Instant::now() < deadline, "history refresh timed out");
                poll_history(&state);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        refresh_history(&state);
        wait();
        assert_eq!(view(&state.borrow()).records[0].kind, BackupKind::BeforeRestore);
        assert!(!view(&state.borrow()).busy);

        std::fs::remove_file(undo).unwrap();
        std::fs::write(directory.join("manual-1.db"), b"saved").unwrap();
        refresh_history(&state);
        wait();
        let refreshed = view(&state.borrow());
        assert_eq!(refreshed.records[0].kind, BackupKind::Manual);
        assert!(refreshed.undo.is_none());

        std::fs::rename(&directory, root.path().join("renamed-backups")).unwrap();
        std::fs::write(&directory, b"not a directory").unwrap();
        refresh_history(&state);
        wait();
        assert_eq!(view(&state.borrow()).records, refreshed.records);
    }

    use super::*;
    fn staged_input(bytes: &[u8]) -> RestoreInput {
        let temporary = tempfile::tempdir().unwrap();
        let original = temporary.path().join("restore.db");
        std::fs::write(&original, bytes).unwrap();
        RestoreInput { original, temporary, count: 0, version: Some("test".into()), missing: vec![] }
    }

    #[test]
    fn invalid_restore_never_replaces_newer_configuration_with_rollback() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        state.borrow().store.save_preference("sentinel", "old").unwrap();
        let rollback = root.path().join("rollback.db");
        state.borrow().store.export_backup(&rollback).unwrap();
        state.borrow().store.save_preference("sentinel", "new").unwrap();
        let before = state.borrow().store.backup_snapshot().unwrap().backup_content().unwrap();
        apply_restore_with(&state, staged_input(b"corrupt"), rollback, |_| panic!("invalid backup must not reload or roll back"));
        assert_eq!(state.borrow().store.backup_snapshot().unwrap().backup_content().unwrap(), before);
        assert!(!view(&state.borrow()).busy);
    }

    #[test]
    fn changes_after_rollback_snapshot_cancel_restore_without_touching_live_data() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let rollback = root.path().join("rollback.db");
        state.borrow().store.export_backup(&rollback).unwrap();
        let revision = state.borrow().store.change_count();
        let input = staged_input(&std::fs::read(&rollback).unwrap());
        state.borrow().store.save_preference("sentinel", "new").unwrap();
        state.borrow_mut().runtime.as_mut().unwrap().backup.view.busy = true;
        apply_restore(&state, input, rollback, revision);
        assert_eq!(state.borrow().store.preference("sentinel").unwrap().as_deref(), Some("new"));
        assert_eq!(view(&state.borrow()).status, Status::Failed(Message::key("backup-restore-state-changed")));
        assert!(!view(&state.borrow()).busy);
    }

    #[test]
    fn backup_paths_reject_live_data_wal_and_oversized_files() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let paths = BackupPaths::new(&state.borrow());
        for name in ["WORKSPACE.DB", "Config.Toml", "workspace.db-wal", "WORKSPACE.DB-SHM"] {
            let path = root.path().join(name);
            assert!(paths.reserved(&path));
            assert_eq!(paths.stage(&path).unwrap_err(), Message::key("backup-source-path-reserved"));
        }
        let backup = root.path().join("export.db");
        assert!(!paths.reserved(&backup));
        snapshot(&state.borrow().store).unwrap().export_backup(&backup).unwrap();
        let wal = root.path().join("export.db-wal");
        std::fs::write(&wal, b"wal").unwrap();
        assert_eq!(paths.stage(&backup).unwrap_err(), Message::key("backup-source-not-standalone"));
        std::fs::remove_file(wal).unwrap();
        let staged = paths.stage(&backup).unwrap();
        assert_eq!(WorkspaceStore::inspect_backup(&staged.path().join(STAGED_BACKUP)).unwrap(), 2);
        let large = root.path().join("large.db");
        std::fs::File::create(&large).unwrap().set_len(MAX_BACKUP_BYTES + 1).unwrap();
        assert_eq!(paths.stage(&large).unwrap_err(), Message::key("backup-source-size-limit"));
    }

    #[test]
    fn exports_stamp_current_snapshots_and_keep_history_versions() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let current = root.path().join("current.db");
        export(&state, None, current.clone()).unwrap();
        finish(&state);
        let (snapshot, workspace) = WorkspaceStore::validate_backup(&current).unwrap();
        assert_eq!(workspace.panels().len(), 2);
        assert_eq!(snapshot.preference(MANIFEST_VERSION).unwrap().as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(state.borrow().store.preference(MANIFEST_VERSION).unwrap(), None);

        let historical = root.path().join("historical.db");
        snapshot.save_preference(MANIFEST_VERSION, "0.1.0").unwrap();
        snapshot.export_backup(&historical).unwrap();
        let copy = root.path().join("copy.db");
        export(&state, Some(&historical), copy.clone()).unwrap();
        finish(&state);
        assert_eq!(WorkspaceStore::read_backup(&copy).unwrap().preference(MANIFEST_VERSION).unwrap().as_deref(), Some("0.1.0"));

        let corrupt = root.path().join("corrupt-history.db");
        std::fs::write(&corrupt, b"not a backup").unwrap();
        let output = root.path().join("invalid-copy.db");
        export(&state, Some(&corrupt), output.clone()).unwrap();
        finish(&state);
        assert!(!output.exists());
        assert!(matches!(view(&state.borrow()).status, Status::Failed(_)));
    }

    #[test]
    fn history_export_rejects_the_source_file_aliases_and_wal_backups() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let source = root.path().join("historical.db");
        snapshot(&state.borrow().store).unwrap().export_backup(&source).unwrap();
        let contents = std::fs::read(&source).unwrap();
        let mut destinations = vec![source.clone()];
        let alias = root.path().join("same-file.db");
        if std::fs::hard_link(&source, &alias).is_ok() {
            destinations.push(alias);
        }
        let failed = |key| Status::Failed(Message::format("backup-task-failed", [
            ("error", Message::key(key)),
        ]));
        for destination in &destinations {
            export(&state, Some(&source), destination.clone()).unwrap();
            finish(&state);
            assert_eq!(view(&state.borrow()).status, failed("backup-export-source-is-destination"));
            assert_eq!(std::fs::read(destination).unwrap(), contents);
        }

        std::fs::write(root.path().join("historical.db-wal"), b"wal").unwrap();
        let copy = root.path().join("copy.db");
        export(&state, Some(&source), copy.clone()).unwrap();
        finish(&state);
        assert_eq!(view(&state.borrow()).status, failed("backup-source-not-standalone"));
        assert!(!copy.exists());
    }

    #[test]
    fn failed_restore_dispatch_releases_busy_and_preserves_the_rollback_file() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let rollback = root.path().join("before-restore.db");
        std::fs::write(&rollback, b"rollback").unwrap();
        restore_dispatch_result(&state, true);
        assert!(view(&state.borrow()).busy);
        restore_dispatch_result(&state, false);
        let view = view(&state.borrow());
        assert!(!view.busy);
        assert_eq!(view.status, Status::Failed(Message::key("backup-request-not-scheduled")));
        assert_eq!(std::fs::read(rollback).unwrap(), b"rollback");
    }

    fn state(root: &Path) -> Rc<RefCell<PaneApp>> {
        let mut state = super::super::tests::test_state();
        let path = root.join("workspace.db");
        state.store = WorkspaceStore::open(&path).unwrap();
        state.store.save_workspace(&state.workspace).unwrap();
        state.runtime = Some(runtime::State::new(path));
        Rc::new(RefCell::new(state))
    }
    fn finish(state: &Rc<RefCell<PaneApp>>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while view(&state.borrow()).busy {
            assert!(Instant::now() < deadline, "backup worker timed out");
            maintain(state);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    #[test]
    fn unchanged_scheduler_sleeps_and_changes_during_backup_are_not_lost() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        state.borrow_mut().runtime.as_mut().unwrap().backup.initialized = true;
        create(&state, true).unwrap();
        // A later change must not be marked as included in the running snapshot.
        state.borrow().store.save_preference("during_backup", "new").unwrap();
        finish(&state);
        assert!(deadline(&state.borrow()).is_some());
        create(&state, true).unwrap();
        finish(&state);
        assert!(deadline(&state.borrow()).is_none());
        let count = view(&state.borrow()).records.len();
        maintain(&state);
        assert!(!view(&state.borrow()).busy);
        assert_eq!(view(&state.borrow()).records.len(), count);
        state.borrow().store.save_preference("after_backup", "new").unwrap();
        assert!(deadline(&state.borrow()).is_some());
    }

    #[test]
    fn worker_serializes_jobs_deduplicates_content_and_rejects_corrupt_restore() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        create(&state, true).unwrap();
        assert!(create(&state, false).is_err());
        finish(&state);
        assert_eq!(view(&state.borrow()).records.len(), 1);
        create(&state, true).unwrap();
        finish(&state);
        assert_eq!(view(&state.borrow()).records.len(), 1);
        assert_eq!(view(&state.borrow()).status, Status::Info(Message::key("ui-configuration-unchanged-no-new-backup-needed")));
        state
            .borrow()
            .store
            .save_preference("test_changed", "yes")
            .unwrap();
        create(&state, true).unwrap();
        finish(&state);
        assert_eq!(view(&state.borrow()).records.len(), 2);
        let corrupt = root.path().join("corrupt.db");
        std::fs::write(&corrupt, b"not sqlite").unwrap();
        execute(&state, &Event::RestoreBackupPath(corrupt)).unwrap();
        finish(&state);
        assert!(matches!(view(&state.borrow()).status, Status::Failed(_)));
        assert_eq!(
            state
                .borrow()
                .store
                .preference("test_changed")
                .unwrap()
                .as_deref(),
            Some("yes")
        );
        let policy = Policy { enabled: false, minutes: 30, keep: 20 };
        policy.save(&state.borrow().store).unwrap();
        assert_eq!(Policy::load(&state.borrow().store).unwrap(), policy);
    }
    #[test]
    fn retention_preserves_manual_snapshots_and_reports_cleanup_failure_separately() {
        let root = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::open_in_memory().unwrap();
        for _ in 0..12 {
            save_snapshot(&store, root.path(), "auto", 10).unwrap();
        }
        for _ in 0..7 {
            save_snapshot(&store, root.path(), "before-restore", 5).unwrap();
        }
        for _ in 0..3 {
            save_snapshot(&store, root.path(), "manual", 10).unwrap();
        }
        let rows = records(root.path()).unwrap();
        assert_eq!(rows.iter().filter(|r| r.kind == BackupKind::Automatic).count(), 10);
        assert_eq!(rows.iter().filter(|r| r.kind == BackupKind::BeforeRestore).count(), 5);
        assert_eq!(rows.iter().filter(|r| r.kind == BackupKind::Manual).count(), 3);
        let path = rows.iter().find(|r| r.kind == BackupKind::Automatic).unwrap().path.clone();
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(
            cleanup(root.path(), "auto-", 0)
                .unwrap()
                .render()
                .contains("清理失败")
        );
        drop(held);
    }
    #[test]
    fn failed_reload_restores_previous_database_and_configuration() {
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        state
            .borrow()
            .store
            .save_preference("search_enabled", "0")
            .unwrap();
        let rollback = root.path().join("rollback.db");
        state.borrow().store.export_backup(&rollback).unwrap();
        state
            .borrow()
            .store
            .save_preference("search_enabled", "1")
            .unwrap();
        let temporary = tempfile::tempdir().unwrap();
        let staged = temporary.path().join("restore.db");
        state.borrow().store.export_backup(&staged).unwrap();
        state.borrow_mut().store.restore_backup(&rollback).unwrap();
        let input = RestoreInput {
            original: staged,
            temporary,
            count: 3,
            version: Some("test".into()),
            missing: vec![],
        };
        let mut attempts = 0;
        apply_restore_with(&state, input, rollback, |state| {
            assert!(state.try_borrow_mut().is_ok(), "reload must not retain a store borrow");
            attempts += 1;
            if attempts == 1 {
                Err("injected reload failure".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(attempts, 2);
        assert_eq!(
            state
                .borrow()
                .store
                .preference("search_enabled")
                .unwrap()
                .as_deref(),
            Some("0")
        );
        let status = view(&state.borrow()).status;
        assert!(matches!(status, Status::Failed(_)));
        assert!(status.render().contains("已还原为恢复前的配置"));
    }
}
