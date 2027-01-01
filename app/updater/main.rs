#![windows_subsystem = "windows"]

#[path = "../src/updates/assets.rs"]
mod assets;
#[path = "../src/updates/cleanup.rs"]
mod cleanup;
#[path = "../src/updates/distribution.rs"]
mod distribution;
#[path = "../src/updates/handoff.rs"]
mod handoff;
#[path = "../src/updates/http.rs"]
mod http;
#[path = "../src/msix/marker.rs"]
mod msix;
mod package;
mod platform;
#[path = "../src/updates/probe.rs"]
mod probe;
mod release;
mod restart;

use distribution::Distribution;
use semver::Version;
use handoff::{Appearance, Stage};
use luciddesk_diagnostics::{Level, log};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::io::OwnedHandle,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    time::Duration,
};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDOK, MB_ICONINFORMATION, MB_OKCANCEL,
};
type UpdateError = Box<dyn std::error::Error>;
type Result<T> = std::result::Result<T, UpdateError>;

#[derive(Debug)]
enum ApplyFailure {
    Restartable(UpdateError),
    RecoveryRequired(UpdateError),
}

type ApplyResult = std::result::Result<(), ApplyFailure>;

#[track_caller]
fn log_apply(message: &str) {
    log(Level::Info, "update.apply", message);
}

fn sharing_conflict(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error().map(i32::cast_unsigned),
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    )
}

fn main() {
    probe::run_if_requested(&env::args_os().skip(1).collect::<Vec<_>>());
    if let Some(path) = env::var_os(handoff::DIAGNOSTIC_LOG).map(PathBuf::from)
        && path.is_absolute()
        && path.file_name().is_some_and(|name| name == "updater.log")
    {
        luciddesk_diagnostics::initialize_file(
            &path, env!("CARGO_PKG_VERSION"), env!("LUCIDDESK_BUILD_REVISION"),
            || format!("LucidDesk updater {}", env!("CARGO_PKG_VERSION")),
        );
    }
    luciddesk_diagnostics::install_panic_hook();
    let mut failed = "The update failed.".to_owned();
    let mut inline_failure = None;
    if let Err(error) = run(&mut failed, &mut inline_failure) {
        let mut cause = luciddesk_diagnostics::error_chain(error.as_ref());
        let handed_off = match inline_failure.map(|path| fs::write(path, &cause)) {
            Some(Ok(())) => true,
            Some(Err(error)) => {
                cause.push_str("\nCould not write the failure result: ");
                cause.push_str(&luciddesk_diagnostics::error_chain(&error));
                false
            }
            None => false,
        };
        let details = luciddesk_diagnostics::report_failure(luciddesk_diagnostics::Level::Error, "update.helper", &cause);
        if !handed_off {
            luciddesk_ui::dialogs::show_message_with_details(0, "LucidDesk", &failed, luciddesk_ui::dialogs::MessageKind::Error, &details);
        }
        std::process::exit(1);
    }
}

fn run(failed: &mut String, inline_failure: &mut Option<PathBuf>) -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("updater {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let inline = args.first().is_some_and(|arg| arg == handoff::CONFIRM_IN_APP);
    let [pid, version, prompt, appearance @ ..] = &args[usize::from(inline)..] else {
        return Err("Start the updater from Settings → About in LucidDesk.".into());
    };
    let mut progress = Progress(None);
    if let [appearance] = appearance {
        let json = appearance.to_str().ok_or("Invalid dialog settings")?;
        let appearance = if let Ok(appearance) = serde_json::from_str::<Appearance>(json) {
            progress = Progress::staged();
            appearance
        } else {
            let (confirm, cancel, copy, dark) = serde_json::from_str(json)?;
            Appearance { confirm, cancel, copy, retry_copy: None, dark, failed: failed.clone(), backdrop: None, font: None }
        };
        *failed = appearance.failed;
        luciddesk_ui::dialogs::set_message_labels(
            &appearance.confirm, &appearance.cancel, &appearance.copy,
            appearance.retry_copy.as_deref().unwrap_or(&appearance.copy),
        );
        luciddesk_ui::dialogs::set_message_theme(Some(appearance.dark));
        if let Some(backdrop) = appearance.backdrop {
            luciddesk_ui::dialogs::set_message_backdrop(backdrop);
        }
        if let Some(font) = appearance.font.as_deref().filter(|font| !font.is_empty()) {
            luciddesk_ui::dialogs::set_message_font(font);
        }
    } else if !appearance.is_empty() {
        return Err("Unexpected updater arguments".into());
    }
    if inline {
        let directory = progress.0.as_ref().ok_or("Missing updater session directory")?;
        *inline_failure = Some(directory.join(handoff::FAILURE));
    }
    let original = platform::Original::open(pid.to_str().ok_or("Invalid PID")?.parse()?)?;
    let version = version.to_str().ok_or("Invalid version")?;
    let incoming = Version::parse(version)?;
    let current = env!("CARGO_PKG_VERSION");
    if !incoming.pre.is_empty()
        || !incoming.build.is_empty()
        || incoming <= Version::parse(current)?
    {
        return Err("Invalid upgrade version".into());
    }
    let root = original
        .exe
        .parent()
        .ok_or("Missing installation directory")?;
    let canceled = || progress.canceled() || inline && original.exited(0).unwrap_or(true);
    let update = PreparedUpdate::prepare(root, version, current, &progress, &canceled);
    if canceled() { return Ok(()); }
    let update = update?;
    let approved = if inline {
        progress.wait_for_approval(|timeout| original.exited(timeout))?
    } else {
        progress.confirm(|| {
            platform::message(&prompt.to_string_lossy(), MB_OKCANCEL | MB_ICONINFORMATION) == IDOK
        })?
    };
    if !approved {
        return Ok(());
    }
    luciddesk_diagnostics::set_level(Level::Info);
    log_apply(&format!("Approved {} update to {version}", update.distribution.kind()));
    progress.show(Stage::Applying);
    let gates = update.stop_application(root, &original);
    if gates.is_ok() || original.exited(0).unwrap_or(true) {
        *inline_failure = None;
    }
    let gates = gates?;
    // Release the exited process handle before replacing its executable.
    let exe = original.into_executable();
    log_apply("Application exited");
    update.install(&exe, gates, Command::spawn).map(drop)
}

struct Progress(Option<PathBuf>);

impl Progress {
    fn staged() -> Self {
        let directory = env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
        let cache = env::temp_dir().join("LucidDesk-Updaters").canonicalize().ok();
        Self(directory.filter(|directory| {
            cache.is_some()
                && directory.parent().and_then(|p| p.canonicalize().ok()) == cache
                && directory.file_name().is_some_and(|name| name.to_string_lossy().starts_with("run-"))
                && distribution::no_links(directory).is_ok()
        }))
    }

    fn show(&self, stage: Stage) {
        let Some(directory) = &self.0 else { return; };
        if let Err(error) = publish_stage(directory, stage) && !matches!(stage, Stage::Downloading(_)) {
            let warning = format!("Could not publish {stage:?}: {error}");
            let recorded = OpenOptions::new().create(true).append(true)
                .open(directory.join(handoff::STATUS_WARNING))
                .and_then(|mut file| writeln!(file, "{warning}"));
            if recorded.is_err() {
                luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Warn, "updates.progress", &warning);
            }
        }
    }

    fn canceled(&self) -> bool {
        self.0.as_ref().is_some_and(|directory| directory.join(handoff::DECISION).exists())
    }

    fn confirm(&self, prompt: impl FnOnce() -> bool) -> std::io::Result<bool> {
        if let Some(directory) = &self.0 && !handoff::claim_decision(directory)? {
            return Ok(false);
        }
        self.show(Stage::Confirming);
        Ok(prompt())
    }

    fn wait_for_approval(&self, mut original_exited: impl FnMut(u32) -> io::Result<bool>) -> io::Result<bool> {
        let directory = self.0.as_ref().ok_or_else(|| io::Error::other("Missing updater session directory"))?;
        let approval = directory.join(handoff::APPROVAL);
        publish_stage(directory, Stage::Ready)?;
        loop {
            if self.canceled() {
                return Ok(false);
            }
            if approval.try_exists()? {
                return Ok(true);
            }
            if original_exited(100)? {
                // Approval can arrive while the original is closing.
                return approval.try_exists();
            }
        }
    }
}

fn publish_stage(directory: &Path, stage: Stage) -> io::Result<()> {
    let bytes = serde_json::to_vec(&stage)?;
    let next = directory.join(handoff::NEXT_STATUS);
    let target = directory.join(handoff::STATUS);
    let publish = || fs::write(&next, &bytes).and_then(|()| fs::rename(&next, &target));
    let retries = if matches!(stage, Stage::Downloading(_)) { 0 } else { 3 };
    for _ in 0..retries {
        match publish() {
            Err(e) if sharing_conflict(&e) || e.raw_os_error() == Some(ERROR_ACCESS_DENIED.cast_signed()) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
    publish()
}

enum PreparedPayload {
    Zip(Vec<package::StagedFile>),
    Inno { setup: PathBuf, scope: &'static str },
}

struct PreparedUpdate {
    // Drop the staged file and archive handles before removing the working directory.
    payload: PreparedPayload,
    verified_archive: File,
    work: tempfile::TempDir,
    distribution: Distribution,
    build: package::Build,
}

impl PreparedUpdate {
    fn prepare(
        root: &Path,
        version: &str,
        current: &str,
        progress: &Progress,
        canceled: &impl Fn() -> bool,
    ) -> Result<Self> {
        check_pending_recovery(root)?;
        let build = package::build(root)?;
        let distribution = Distribution::detect(root)
            .ok_or("Use the original installer to update this installation")?;
        let portable = distribution == Distribution::Portable;
        if build.version != current
            || build.architecture != "windows-x64"
            || build.portable != portable
        {
            return Err("Unsupported distribution or updater version".into());
        }

        let (parent, archive_name) = match distribution {
            Distribution::Inno(_) => (env::temp_dir(), "setup.exe"),
            _ => (root.to_path_buf(), "update.zip"),
        };
        distribution::no_links(&parent)?;
        let work = tempfile::Builder::new()
            .prefix(distribution::UPDATE_WORK_PREFIX)
            .tempdir_in(parent)?;
        let archive = work.path().join(archive_name);
        let mut verified_archive = release::fetch(version, distribution.kind(), &archive, canceled,
            |stage| progress.show(stage))?;
        let payload = if let Distribution::Inno(scope) = distribution {
            PreparedPayload::Inno { setup: archive, scope }
        } else {
            progress.show(Stage::Extracting);
            let mut files = package::extract(
                &mut verified_archive,
                &work.path().join("new"),
                version,
                portable,
                canceled,
            )?;
            package::check_targets(root, &mut files, &build)?;
            PreparedPayload::Zip(files)
        };

        Ok(Self {
            payload,
            verified_archive,
            work,
            distribution,
            build,
        })
    }

    fn stop_application(&self, root: &Path, original: &platform::Original) -> Result<(OwnedHandle, OwnedHandle)> {
        let install_gate = platform::installation_gate(root)?;
        let session_gate = platform::gate(r"Local\LucidDesk.UpdateApplying")?;
        check_pending_recovery(root)?;
        // Another session may have completed an update while we waited for confirmation.
        if package::build(root)? != self.build
            || Distribution::detect(root) != Some(self.distribution)
        {
            return Err(
                "The installation changed while preparing the update. Check for updates again."
                    .into(),
            );
        }
        if let PreparedPayload::Zip(files) = &self.payload {
            package::check_space(root, files)?;
        }
        log_apply("Closing application");
        original.close()?;
        Ok((session_gate, install_gate))
    }

    fn install(
        self,
        exe: &Path,
        gates: (OwnedHandle, OwnedHandle),
        restart: impl FnOnce(&mut Command) -> io::Result<std::process::Child>,
    ) -> Result<std::process::Child> {
        let root = exe.parent().ok_or("Missing installation directory")?;
        let Self {
            payload,
            verified_archive,
            work,
            build,
            ..
        } = self;
        let zip = matches!(payload, PreparedPayload::Zip(_));
        let outcome = match payload {
            PreparedPayload::Inno { setup, scope } => {
                platform::setup(&setup, root, scope).map_err(ApplyFailure::Restartable)
            }
            PreparedPayload::Zip(files) => apply_zip(root, work.path(), &files, &build),
        };
        drop(verified_archive);

        let result = match outcome {
            Ok(()) => Ok(()),
            Err(ApplyFailure::Restartable(error)) => Err(error),
            Err(ApplyFailure::RecoveryRequired(error)) => {
                let _recovery = work.keep();
                return Err(error);
            }
        };
        // The recovery marker has been retired, or no files were changed. Never
        // make a successful restart depend on deleting the old files.
        drop(gates);
        log_apply("Restarting application");
        let launched = restart::launch(exe, root, restart);
        finish_restart(work, zip, result, launched)
    }
}

fn finish_restart(
    work: tempfile::TempDir,
    zip: bool,
    result: Result<()>,
    launched: io::Result<std::process::Child>,
) -> Result<std::process::Child> {
    let child = match launched {
        Ok(child) => child,
        Err(error) => {
            let mut message = format!("Application restart failed: {error}");
            if let Err(apply) = result {
                message = format!("{apply}. {message}");
            }
            if zip {
                // The new application may already have migrated user data. Never
                // downgrade it automatically or block a manual retry on timeout.
                let recovery = work.keep();
                message = format!("{message}. Recovery folder: {}", recovery.display());
            }
            log(Level::Error, "update.restart", &message);
            return Err(message.into());
        }
    };
    if let Err(error) = bounded("update-cleanup", Duration::from_secs(5), move || {
        if zip && work.path().join("backup-completed").is_file() {
            let path = work.keep();
            let mark = File::create_new(path.join(cleanup::READY))
                .and_then(|mut file| file.write_all(cleanup::TOKEN));
            mark.and_then(|()| cleanup::remove(&path))
                .map_err(|error| format!("{}: {error}", path.display()))
        } else {
            work.close().map_err(|error| error.to_string())
        }
    }) {
        log(Level::Warn, "update.cleanup", &error);
    } else {
        log(Level::Info, "update.cleanup", "Temporary files removed");
    }
    result?;
    Ok(child)
}

// Only for read-only inspection or disposable files. The worker can outlive
// the wait. File replacement, rollback and recovery must always finish first.
fn bounded<T: Send + 'static>(
    name: &'static str,
    timeout: Duration,
    task: impl FnOnce() -> std::result::Result<T, String> + Send + 'static,
) -> std::result::Result<T, String> {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new().name(name.into()).spawn(move || {
        let _ = send.send(task());
    }).map_err(|error| format!("{name}: {error}"))?;
    receive.recv_timeout(timeout).map_err(|error| format!("{name}: {error}"))?
}

fn check_pending_recovery(root: &Path) -> Result<()> {
    if let Some(work) = distribution::interrupted_update(root)? {
        return Err(format!(
            "Recover the interrupted update in {} before retrying",
            work.display()
        )
        .into());
    }
    Ok(())
}

fn apply_zip(
    root: &Path,
    work: &Path,
    files: &[package::StagedFile],
    build: &package::Build,
) -> ApplyResult {
    let _instance =
        platform::gate(r"Local\LucidDesk.DesktopSession").map_err(ApplyFailure::Restartable)?;
    log_apply("Waiting for Explorer to release the desktop component");
    match bounded("desktop-probe", Duration::from_secs(15), probe::wait) {
        Ok(true) => {
            log_apply("Replacing ZIP files");
            package::replace(root, work, files, build)
        }
        Ok(false) => Err(ApplyFailure::Restartable(
            "Explorer has not released the desktop component".into(),
        )),
        Err(error) => Err(ApplyFailure::Restartable(
            format!("Could not inspect the Explorer desktop component: {error}").into(),
        )),
    }
}


#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use std::fs;

    #[test]
    fn failed_restart_keeps_original_without_blocking_manual_retry() {
        for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::TimedOut] {
            let root = tempfile::tempdir().unwrap();
            let work = tempfile::Builder::new()
                .prefix(distribution::UPDATE_WORK_PREFIX)
                .tempdir_in(root.path()).unwrap();
            let path = work.path().to_path_buf();
            fs::create_dir(path.join("backup-files")).unwrap();
            fs::write(path.join("backup-files/luciddesk.exe"), b"original").unwrap();
            fs::write(path.join("backup-completed"), []).unwrap();
            let error = finish_restart(work, true, Ok(()), Err(kind.into())).unwrap_err();
            assert!(error.to_string().contains(&path.display().to_string()));
            assert!(distribution::interrupted_update(root.path()).unwrap().is_none());
            cleanup::remove(&path).unwrap();
            assert_eq!(fs::read(path.join("backup-files/luciddesk.exe")).unwrap(), b"original");
        }
    }

    #[test]
    fn a_stalled_probe_or_cleanup_cannot_block_the_updater() {
        let (release, wait) = mpsc::channel();
        let (finished, done) = mpsc::channel();
        let result = bounded("test-probe", Duration::from_millis(50), move || {
            let _ = wait.recv_timeout(Duration::from_secs(3));
            let _ = finished.send(());
            Ok(true)
        });
        assert!(result.unwrap_err().contains("test-probe"));
        release.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(bounded("test-probe", Duration::from_secs(3), || Ok(false)), Ok(false));
        assert_eq!(
            bounded::<()>("test-cleanup", Duration::from_secs(3), || Err("locked".into())),
            Err("locked".into()),
        );
    }

    #[test]
    fn inline_confirmation_waits_for_approval_and_honors_cancellation_or_exit() {
        let work = tempfile::tempdir().unwrap();
        let progress = Progress(Some(work.path().to_path_buf()));
        let approved = progress.wait_for_approval(|_| {
            let bytes = fs::read(work.path().join(handoff::STATUS)).unwrap();
            assert_eq!(serde_json::from_slice::<Stage>(&bytes).unwrap(), Stage::Ready);
            fs::write(work.path().join(handoff::APPROVAL), b"").unwrap();
            Ok(false)
        }).unwrap();
        assert!(approved);

        let work = tempfile::tempdir().unwrap();
        let progress = Progress(Some(work.path().to_path_buf()));
        assert!(!progress.wait_for_approval(|_| Ok(true)).unwrap());
        handoff::claim_decision(work.path()).unwrap();
        assert!(!progress.wait_for_approval(|_| panic!("a canceled update must stop waiting")).unwrap());
    }

    #[test]
    fn cancellation_and_confirmation_are_arbitrated_before_showing_the_dialog() {
        let work = tempfile::tempdir().unwrap();
        let progress = Progress(Some(work.path().to_path_buf()));
        progress.show(Stage::Downloading(10));
        progress.show(Stage::Verifying);
        let status = fs::read(work.path().join(handoff::STATUS)).unwrap();
        assert_eq!(serde_json::from_slice::<Stage>(&status).unwrap(), Stage::Verifying);
        assert!(!progress.canceled());
        assert!(progress.confirm(|| {
            let status = fs::read(work.path().join(handoff::STATUS)).unwrap();
            assert_eq!(serde_json::from_slice::<Stage>(&status).unwrap(), Stage::Confirming);
            assert!(!handoff::claim_decision(work.path()).unwrap(), "a late Settings click lost the claim");
            true
        }).unwrap());

        let work = tempfile::tempdir().unwrap();
        let progress = Progress(Some(work.path().to_path_buf()));
        assert!(handoff::claim_decision(work.path()).unwrap());
        assert!(progress.canceled());
        assert!(!progress.confirm(|| panic!("a cancel that won must prevent the dialog")).unwrap());
    }

    #[test]
    fn a_blocked_milestone_rename_leaves_the_old_status_and_records_a_warning() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

        let work = tempfile::tempdir().unwrap();
        let progress = Progress(Some(work.path().to_path_buf()));
        let status = work.path().join(handoff::STATUS);
        let read_stage = || serde_json::from_slice::<Stage>(&fs::read(&status).unwrap()).unwrap();
        progress.show(Stage::Extracting);
        let blocker = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&status).unwrap();
        progress.show(Stage::Confirming);
        assert_eq!(read_stage(), Stage::Extracting);
        let warning = fs::read_to_string(work.path().join(handoff::STATUS_WARNING)).unwrap();
        assert!(warning.contains("Confirming"));
        drop(blocker);

        progress.show(Stage::Applying);
        assert_eq!(read_stage(), Stage::Applying);
    }

    #[test]
    #[ignore = "Installs two isolated Inno fixtures through the native updater launcher"]
    fn real_installer_upgrade_preserves_files() {
        let root = std::path::PathBuf::from(env::var_os("LUCIDDESK_TEST_INSTALL_DIR").unwrap());
        for (index, name) in ["LUCIDDESK_TEST_SETUP_OLD", "LUCIDDESK_TEST_SETUP_NEW"]
            .iter()
            .enumerate()
        {
            let setup = std::path::PathBuf::from(env::var_os(name).unwrap());
            platform::setup(&setup, &root, "/CURRENTUSER").unwrap();
            assert!(root.join("installed").is_file());
            assert!(root.join("updater.exe").is_file());
            if index == 0 {
                fs::create_dir_all(root.join("data")).unwrap();
                fs::write(root.join("data/user-note.txt"), b"preserve").unwrap();
                fs::write(root.join("updater.exe"), b"old updater fixture").unwrap();
            } else {
                assert_eq!(
                    fs::read(root.join("data/user-note.txt")).unwrap(),
                    b"preserve"
                );
                assert!(fs::metadata(root.join("updater.exe")).unwrap().len() > 10000);
            }
        }
    }
    struct Running(std::process::Child);
    impl Drop for Running {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                if let Ok(original) = platform::Original::open(self.0.id()) {
                    let _ = original.close();
                }
                if self.0.try_wait().ok().flatten().is_none() {
                    let _ = self.0.kill();
                }
                let _ = self.0.wait();
            }
        }
    }
    #[test]
    #[ignore = "Launches an isolated GUI from LUCIDDESK_TEST_ZIP to exercise native process handoff"]
    fn real_zip_upgrade_preserves_workspace() {
        let available = platform::gate(r"Local\LucidDesk.DesktopSession")
            .expect("Exit the existing LucidDesk before running this isolated lifecycle test");
        drop(available);
        let zip = env::var_os("LUCIDDESK_TEST_ZIP").expect("Provide a newly built ZIP");
        let sandbox = tempfile::Builder::new()
            .prefix("native-lifecycle-")
            .tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"))
            .unwrap();
        let root = sandbox.path().join("app");
        let version = env!("CARGO_PKG_VERSION");
        let portable = env::var("LUCIDDESK_TEST_PORTABLE").unwrap() == "true";
        let (source, source_version) = match env::var_os("LUCIDDESK_TEST_OLD_ZIP") {
            Some(path) => (path, env::var("LUCIDDESK_TEST_OLD_VERSION").unwrap()),
            None => (zip.clone(), version.to_owned()),
        };
        let mut archive = fs::File::open(source).unwrap();
        package::extract(&mut archive, &root, &source_version, portable, &|| false).unwrap();
        let data = if portable {
            root.join("data")
        } else {
            sandbox.path().join("userdata")
        };
        let mut old = Running(
            Command::new(root.join("luciddesk.exe"))
                .arg("--title")
                .arg("Updater lifecycle fixture")
                .env("LUCIDDESK_DATA_DIR", &data)
                .spawn()
                .unwrap(),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !data.join("workspace.db").exists() {
            let status = old.0.try_wait().unwrap();
            assert!(
                status.is_none(),
                "Fixture exited during startup: {status:?}"
            );
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // Startup may create the database before the tray window is ready.
        std::thread::sleep(std::time::Duration::from_secs(2));
        let original = platform::Original::open(old.0.id()).unwrap();
        fs::write(data.join("user-note.txt"), b"preserve").unwrap();
        fs::create_dir_all(root.join("plugins")).unwrap();
        fs::write(root.join("plugins/user-notes.txt"), b"custom").unwrap();
        let work = tempfile::Builder::new()
            .prefix(".luciddesk-update-")
            .tempdir_in(&root)
            .unwrap();
        let mut archive = fs::File::open(zip).unwrap();
        let mut files =
            package::extract(&mut archive, &work.path().join("new"), version, portable, &|| false).unwrap();
        let build = package::build(&root).unwrap();
        package::check_targets(&root, &mut files, &build).unwrap();
        let work_path = work.path().to_owned();
        let update = PreparedUpdate {
            payload: PreparedPayload::Zip(files),
            verified_archive: archive,
            work,
            distribution: Distribution::detect(&root).unwrap(),
            build,
        };
        let gates = update.stop_application(&root, &original).unwrap();
        old.0.wait().unwrap();
        drop(old);
        let exe = original.into_executable();
        let before_config = fs::read(data.join("config.toml")).unwrap();
        let before_database = fs::read(data.join("workspace.db")).unwrap();
        let mut new = Running(update.install(&exe, gates, |command| {
            assert!(work_path.is_dir(), "restart must precede cleanup");
            assert!(distribution::interrupted_update(&root).unwrap().is_none());
            assert_eq!(package::build(&root).unwrap().version, version);
            for name in package::REQUIRED_BINARIES {
                let staged = fs::read(work_path.join("new").join(name)).unwrap();
                assert!(fs::read(root.join(name)).unwrap() == staged, "mismatch in {name}");
            }
            assert_eq!(fs::read(data.join("config.toml")).unwrap(), before_config);
            assert_eq!(fs::read(data.join("workspace.db")).unwrap(), before_database);
            command.env("LUCIDDESK_DATA_DIR", &data).spawn()
        }).unwrap());
        assert!(!work_path.exists());
        assert_eq!(fs::read(data.join("user-note.txt")).unwrap(), b"preserve");
        assert_eq!(
            fs::read(root.join("plugins/user-notes.txt")).unwrap(),
            b"custom"
        );
        std::thread::sleep(std::time::Duration::from_secs(3));
        assert!(new.0.try_wait().unwrap().is_none());
        platform::Original::open(new.0.id())
            .unwrap()
            .close()
            .unwrap();
        assert!(new.0.wait().unwrap().success());
    }
}
