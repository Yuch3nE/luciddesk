use super::distribution::{self, Distribution};
use super::handoff::{self, Appearance, Stage};
use std::{fs, io, os::windows::fs::OpenOptionsExt, path::{Path, PathBuf}, process::{Child, Command}};

const LEASE: &str = "launch.lock";

impl Stage {
    fn allows_cancel(self) -> bool {
        !matches!(self, Self::Confirming | Self::Applying)
    }
}

enum Process {
    Starting(std::sync::mpsc::Receiver<io::Result<Option<Child>>>),
    Started(Child),
}

pub(super) struct Running {
    process: Process,
    directory: PathBuf,
    pub stage: Stage,
    pub canceled: bool,
}

impl Running {
    #[cfg(test)]
    pub(super) fn new(child: Child, directory: PathBuf) -> Self {
        Self { process: Process::Started(child), directory, stage: Stage::Preparing, canceled: false }
    }

    pub fn poll(&mut self) -> io::Result<Option<Result<(), String>>> {
        if let Process::Starting(receiver) = &self.process {
            use std::sync::mpsc::TryRecvError;
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => return Err(io::Error::other("Updater launcher stopped")),
                Ok(Ok(Some(child))) => self.process = Process::Started(child),
                Ok(Ok(None)) => return Ok(Some(Ok(()))),
                Ok(Err(error)) => return Err(error),
            }
        }
        if let Process::Started(child) = &mut self.process
            && let Some(status) = child.try_wait()?
        {
            let outcome = if status.success() || self.canceled {
                Ok(())
            } else {
                Err(fs::read_to_string(self.directory.join(handoff::FAILURE))
                    .unwrap_or_else(|_| format!("Updater exited: {status}")))
            };
            cleanup_run(&self.directory);
            return Ok(Some(outcome));
        }
        self.refresh_stage();
        Ok(None)
    }

    pub fn cancel(&mut self) -> io::Result<()> {
        if handoff::claim_decision(&self.directory)? {
            self.canceled = true;
        } else {
            self.refresh_stage();
        }
        Ok(())
    }

    pub(super) fn can_cancel(&self) -> bool {
        !self.canceled && self.stage.allows_cancel()
    }

    pub(super) fn approve(&mut self) -> io::Result<()> {
        if self.stage != Stage::Ready || self.canceled {
            return Err(io::Error::other("The update is not awaiting approval"));
        }
        fs::File::create_new(self.directory.join(handoff::APPROVAL))?;
        self.stage = Stage::Applying;
        Ok(())
    }

    fn refresh_stage(&mut self) {
        if self.canceled || self.stage == Stage::Applying {
            return;
        }
        if let Ok(bytes) = fs::read(self.directory.join(handoff::STATUS))
            && let Ok(stage) = serde_json::from_slice::<Stage>(&bytes)
            && (self.stage.allows_cancel() || !stage.allows_cancel())
        {
            self.stage = stage;
        }
        if self.can_cancel() && self.directory.join(handoff::DECISION).exists() {
            // The updater claimed confirmation before publishing its next stage.
            self.stage = Stage::Confirming;
        }
    }
}

fn cache() -> PathBuf {
    std::env::temp_dir().join("LucidDesk-Updaters")
}

fn cleanup_run(directory: &Path) {
    if distribution::no_links(directory).is_err() { return; }
    let lease_path = directory.join(LEASE);
    let lease = match fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&lease_path) {
        Ok(handle) => Some(handle),
        Err(error) if error.kind() == io::ErrorKind::NotFound
            && fs::metadata(directory).and_then(|meta| meta.modified()).ok()
                .and_then(|time| time.elapsed().ok()).is_some_and(|age| age.as_secs() >= 60) => None,
        Err(_) => return,
    };
    match fs::remove_file(directory.join("updater.exe")) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return,
    }
    if let Ok(warning) = fs::read_to_string(directory.join(handoff::STATUS_WARNING)) {
        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Warn, "updates.progress", warning.trim_end());
    }
    for name in [
        handoff::STATUS, handoff::NEXT_STATUS, handoff::DECISION, handoff::STATUS_WARNING,
        handoff::FAILURE, handoff::APPROVAL,
    ] {
        let _ = fs::remove_file(directory.join(name));
    }
    drop(lease);
    let _ = fs::remove_file(lease_path);
    let _ = fs::remove_dir(directory);
}

fn cleanup(cache: &Path) -> bool {
    if distribution::no_links(cache).is_err() { return false; }
    let Ok(entries) = fs::read_dir(cache) else { return false; };
    let mut pending = false;
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with("run-")
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            cleanup_run(&entry.path());
            pending |= entry.path().exists();
        }
    }
    pending
}

fn cleanup_released_updates(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else { return false };
    let mut retry = false;
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(distribution::UPDATE_WORK_PREFIX)
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
            && super::cleanup::remove(&entry.path()).is_err()
        {
            retry = true;
        }
    }
    retry
}

pub(crate) fn cleanup_after_start() {
    let cache = cache();
    let _ = std::thread::Builder::new().name("updater-cleanup".into()).spawn(move || {
        let root = std::env::current_exe().ok();
        for delay in [0, 2, 8, 50] {
            std::thread::sleep(std::time::Duration::from_secs(delay));
            let pending = root.as_deref().and_then(Path::parent).is_some_and(cleanup_released_updates);
            if !cleanup(&cache) && !pending { break; }
        }
    });
}

pub(super) fn kind() -> Option<&'static str> {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))?;
    if !dir.join("build.json").is_file() || !dir.join("updater.exe").is_file() {
        return None;
    }
    Distribution::detect(&dir).map(Distribution::kind)
}

pub(super) fn launch(version: &str, route: super::Route, sha256: &str) -> Result<Running, String> {
    stage_and_launch(version, route, sha256).map_err(|e| e.to_string())
}

fn stage_and_launch(version: &str, route: super::Route, sha256: &str) -> io::Result<Running> {
    let exe = std::env::current_exe()?;
    let updater = exe.with_file_name("updater.exe");
    let cache = cache();
    distribution::no_links(&cache)?;
    std::fs::create_dir_all(&cache)?;
    let work = tempfile::Builder::new().prefix("run-").tempdir_in(&cache)?;
    let lease = fs::OpenOptions::new().write(true).create_new(true).share_mode(0)
        .open(work.path().join(LEASE))?;
    let image = work.path().join("updater.exe");
    let mut command = Command::new(&image);
    command.env(super::assets::ROUTE_ENV, route.token())
        .env(super::assets::SHA256_ENV, sha256);
    if let Some(path) = luciddesk_diagnostics::path()
        && let Ok(path) = std::path::absolute(path.with_file_name("updater.log"))
    {
        command.env(handoff::DIAGNOSTIC_LOG, path);
    }
    let mut font = None;
    crate::pane::with_interface_font(|family| font = Some(family.to_owned()));
    command.arg(handoff::CONFIRM_IN_APP)
        .arg(std::process::id().to_string())
        .arg(version)
        .arg(crate::i18n::format(
            "update-restart",
            &[("version", version.into())],
        ))
        .arg(serde_json::to_string(&Appearance {
            confirm: crate::i18n::text("dialog-confirm").into(),
            cancel: crate::i18n::text("dialog-cancel").into(),
            copy: crate::i18n::text("ui-copy").into(),
            retry_copy: Some(crate::i18n::text("copy-retry").into()),
            dark: luciddesk_ui::dialogs::message_is_dark(),
            failed: crate::i18n::text("update-install-failed").into(),
            backdrop: Some(luciddesk_ui::dialogs::message_backdrop()),
            font,
        })?);
    let directory = work.path().to_path_buf();
    // Resolve thread-local UI settings above. File copies and process startup
    // can stall on slow media and must not block the dialog event loop.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("updater-launch".into()).spawn(move || {
        let result = (|| {
            let _lease = lease;
            let decision = work.path().join(handoff::DECISION);
            if decision.try_exists()? {
                return Ok(None);
            }
            fs::copy(updater, image)?;
            if decision.try_exists()? {
                return Ok(None);
            }
            let child = command.spawn()?;
            let _ = work.keep();
            Ok(Some(child))
        })();
        let _ = sender.send(result);
    })?;
    Ok(Running {
        process: Process::Starting(receiver),
        directory,
        stage: Stage::Preparing,
        canceled: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparing_can_be_canceled_without_waiting_for_the_launcher() {
        let directory = tempfile::tempdir().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut running = Running {
            process: Process::Starting(receiver),
            directory: directory.path().to_owned(),
            stage: Stage::Preparing,
            canceled: false,
        };
        assert!(running.poll().unwrap().is_none());
        assert!(running.approve().is_err());
        running.cancel().unwrap();
        assert!(directory.path().join(handoff::DECISION).exists());
        assert!(!running.can_cancel());
        fs::write(directory.path().join(handoff::STATUS), br#""Ready""#).unwrap();
        running.refresh_stage();
        assert_eq!(running.stage, Stage::Preparing);
        sender.send(Ok(None)).unwrap();
        assert_eq!(running.poll().unwrap(), Some(Ok(())));
    }

    #[test]
    fn approval_is_available_only_after_verification_and_disables_cancellation() {
        use std::process::Stdio;
        let directory = tempfile::tempdir().unwrap();
        let mut child = Command::new("cmd.exe").arg("/D").stdin(Stdio::piped())
            .stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let mut running = Running::new(child, directory.path().to_path_buf());
        let approval = directory.path().join(handoff::APPROVAL);
        assert!(running.approve().is_err());
        assert!(!approval.exists());
        fs::write(directory.path().join(handoff::STATUS), br#""Ready""#).unwrap();
        running.refresh_stage();
        assert!(running.can_cancel());
        running.approve().unwrap();
        assert!(approval.is_file());
        fs::write(directory.path().join(handoff::STATUS), br#""Confirming""#).unwrap();
        running.refresh_stage();
        assert_eq!(running.stage, Stage::Applying);
        assert!(!running.can_cancel());
        drop(input);
        let Process::Started(mut child) = running.process else { panic!("expected test child") };
        child.wait().unwrap();
    }

    #[test]
    fn staged_cleanup_respects_the_lease_and_leaves_unrelated_files() {
        let cache = tempfile::tempdir().unwrap();
        let run = cache.path().join("run-fixture");
        fs::create_dir(&run).unwrap();
        let lease = fs::OpenOptions::new().write(true).create_new(true).share_mode(0)
            .open(run.join(LEASE)).unwrap();
        fs::write(run.join("updater.exe"), b"fixture").unwrap();
        fs::write(run.join(handoff::STATUS), b"fixture").unwrap();
        fs::write(run.join("note.txt"), b"user data").unwrap();
        assert!(cleanup(cache.path()));
        assert!(run.join("updater.exe").is_file());

        drop(lease);
        cleanup(cache.path());
        assert!(!run.join("updater.exe").exists());
        assert!(!run.join(handoff::STATUS).exists());
        assert_eq!(fs::read(run.join("note.txt")).unwrap(), b"user data");
    }

    #[test]
    fn status_reader_allows_concurrent_atomic_replacement() {
        use io::Read as _;

        let run = tempfile::tempdir().unwrap();
        let status = run.path().join(handoff::STATUS);
        let next = run.path().join(handoff::NEXT_STATUS);
        fs::write(&status, serde_json::to_vec(&Stage::Extracting).unwrap()).unwrap();

        // fs::read uses this same default Windows sharing mode, including FILE_SHARE_DELETE.
        let mut reader = fs::File::open(&status).unwrap();
        fs::write(&next, serde_json::to_vec(&Stage::Confirming).unwrap()).unwrap();
        fs::rename(&next, &status).unwrap();

        let mut previous = Vec::new();
        reader.read_to_end(&mut previous).unwrap();
        assert_eq!(serde_json::from_slice::<Stage>(&previous).unwrap(), Stage::Extracting);
        assert_eq!(
            serde_json::from_slice::<Stage>(&fs::read(&status).unwrap()).unwrap(),
            Stage::Confirming
        );
    }
}
