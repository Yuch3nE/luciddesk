//! Background release checks and user-initiated package updates.
mod assets;
mod cleanup;
mod http;
mod handoff;
mod install;
pub(crate) mod dialog;
mod distribution;
pub(crate) mod probe;
use crate::i18n;
use semver::Version;
use serde::Deserialize;
use std::io;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

pub const PAGE: &str = "https://github.com/Yuch3nE/luciddesk/releases/latest";
pub(crate) const STORE_PAGE: &str = "ms-windows-store://pdp/?productid=9P8KDKPVHG9J";
pub(crate) const STORE_WEB_PAGE: &str = "https://apps.microsoft.com/detail/9P8KDKPVHG9J";
const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(45);
const FAILED_CHECK_INTERVAL: Duration = Duration::from_secs(20 * 60);

pub(crate) fn cleanup_after_start() {
    if Channel::current() == Channel::GitHub {
        install::cleanup_after_start();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    GitHub,
    Store,
    Managed,
}

impl Channel {
    fn resolve(marker: io::Result<bool>, from_store: impl FnOnce() -> io::Result<bool>) -> Self {
        match marker {
            Ok(false) => Self::GitHub,
            Ok(true) if matches!(from_store(), Ok(true)) => Self::Store,
            // Never fall back to the standalone updater on an ambiguous package.
            _ => Self::Managed,
        }
    }

    fn current() -> Self {
        static CHANNEL: std::sync::OnceLock<Channel> = std::sync::OnceLock::new();
        *CHANNEL.get_or_init(|| {
            let marker = std::env::current_exe().and_then(|exe| {
                crate::msix::has_marker(exe.parent().ok_or(io::ErrorKind::InvalidInput)?)
            });
            Self::resolve(marker, crate::msix::from_store)
        })
    }
}

impl Default for Channel {
    fn default() -> Self {
        Self::current()
    }
}

pub(crate) fn notify_ready() {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent},
    };
    let Some(pid) = std::env::var(handoff::READY_PARENT).ok().and_then(|s| s.parse().ok()) else {
        return;
    };
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, handoff::ready_event(pid).as_ptr());
        if !event.is_null() {
            SetEvent(event);
            CloseHandle(event);
        }
    }
}

pub(crate) fn check_recovery(root: &std::path::Path) -> Result<(), String> {
    if let Some(work) = distribution::interrupted_update(root).map_err(|error| error.to_string())? {
        return Err(i18n::format(
            "update-recovery-required",
            &[("folder", work.display().to_string())],
        ));
    }
    Ok(())
}

pub(crate) fn applying(root: &std::path::Path) -> Result<bool, String> {
    if root.join("msix").exists() {
        return Ok(false);
    }
    let name = distribution::update_gate_name(root).map_err(|error| error.to_string())?;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND},
        System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    };
    let handle = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if handle.is_null() {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) {
            return Ok(false);
        }
        return Err(error.to_string());
    }
    unsafe { CloseHandle(handle) };
    Ok(true)
}

pub fn automatic_enabled(store: &luciddesk_storage::WorkspaceStore) -> bool {
    if Channel::current() != Channel::GitHub {
        return false;
    }
    store
        .preference("auto_check_updates")
        .ok()
        .flatten()
        .as_deref()
        != Some("false")
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn parse_release(bytes: &[u8], current: &str) -> Result<Option<String>, String> {
    let release: Release = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    newer_version(release.tag_name.trim_prefix('v'), current)
}

fn parse_manifest(bytes: &[u8], current: &str) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct Manifest {
        version: String,
    }
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    newer_version(&manifest.version, current)
}

fn newer_version(value: &str, current: &str) -> Result<Option<String>, String> {
    let version = Version::parse(value).map_err(|e| e.to_string())?;
    let current = Version::parse(current).map_err(|e| e.to_string())?;
    Ok((version.pre.is_empty() && version.build.is_empty() && version > current).then(|| version.to_string()))
}

struct AvailableRelease {
    version: String,
    install: InstallAvailability,
}

enum InstallAvailability {
    Manual,
    Ready,
    Failed(String),
}

impl InstallAvailability {
    fn from_asset_check<T>(result: Result<Option<T>, String>) -> Self {
        match result {
            Ok(Some(_)) => Self::Ready,
            Ok(None) => Self::Manual,
            Err(error) => Self::Failed(error),
        }
    }
}

type CheckResult = Result<Option<AvailableRelease>, String>;
struct Work {
    receiver: mpsc::Receiver<CheckResult>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Controller {
    channel: Channel,
    installer: Option<install::Running>,
    #[cfg(test)]
    preview: bool,
    install_failed: bool,
    work: Option<Work>,
    available: Option<AvailableRelease>,
    checked: bool,
    error: Option<String>,
    next_check: Option<Instant>,
    automatic_enabled: Option<bool>,
    automatic: bool,
}
impl Controller {
    pub(crate) fn channel(&self) -> Channel {
        self.channel
    }

    #[cfg(test)]
    pub(crate) fn with_channel(channel: Channel) -> Self {
        Self { channel, ..Self::default() }
    }

    /// Poll from the runtime, independently of the settings window's lifetime.
    /// Results only update the status shown in Settings -> About.
    pub fn maintain(&mut self, enabled: bool, now: Instant) {
        self.set_automatic_enabled(enabled, now);
        self.poll_at(now);
        if self.automatic_due(enabled, now) {
            let _ = self.check_with_mode(true, now);
        }
    }

    pub(crate) fn automatic_deadline(&self, enabled: bool) -> Option<Instant> {
        if !enabled || self.busy() { return None; }
        self.next_check
    }

    fn automatic_due(&self, enabled: bool, now: Instant) -> bool {
        self.automatic_deadline(enabled).is_some_and(|due| due <= now)
    }

    pub fn set_automatic_enabled(&mut self, enabled: bool, now: Instant) {
        if self.channel != Channel::GitHub {
            return;
        }
        let previous = self.automatic_enabled.replace(enabled);
        if enabled {
            if previous == Some(false) {
                self.next_check = Some(now);
            } else {
                self.next_check.get_or_insert(now + FIRST_CHECK_DELAY);
            }
        } else if self.automatic {
            self.work = None;
            self.automatic = false;
        }
    }

    pub fn busy(&self) -> bool {
        self.work.is_some() || self.installer.is_some()
    }
    pub fn is_up_to_date(&self) -> bool {
        self.checked && self.available.is_none() && self.error.is_none() && !self.busy()
    }
    pub fn available_version(&self) -> Option<&str> {
        if self.busy() {
            None
        } else {
            self.available
                .as_ref()
                .map(|release| release.version.as_str())
        }
    }
    #[cfg(test)]
    pub(crate) fn with_available_version(version: &str) -> Self {
        Self::with_release(version, true)
    }

    #[cfg(test)]
    pub(crate) fn update_preview() -> Self {
        Self {
            preview: true,
            ..Self::with_available_version("0.28.1")
        }
    }
    #[cfg(test)]
    pub(crate) fn with_release(version: &str, installable: bool) -> Self {
        Self {
            available: Some(AvailableRelease {
                version: version.into(),
                install: if installable {
                    InstallAvailability::Ready
                } else {
                    InstallAvailability::Manual
                },
            }),
            checked: true,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn with_failed_manifest(version: &str, error: &str) -> Self {
        Self {
            available: Some(AvailableRelease {
                version: version.into(),
                install: InstallAvailability::Failed(error.into()),
            }),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn with_running_installer(child: std::process::Child, directory: std::path::PathBuf) -> Self {
        let mut controller = Self::with_available_version("99.1.2");
        controller.installer = Some(install::Running::new(child, directory));
        controller
    }
    pub fn can_install(&self) -> bool {
        self.channel == Channel::GitHub && self.available
            .as_ref()
            .is_some_and(|release| matches!(release.install, InstallAvailability::Ready))
    }
    pub(crate) fn check_needs_retry(&self) -> bool {
        self.error.is_some()
            || self.available.as_ref()
                .is_some_and(|release| matches!(release.install, InstallAvailability::Failed(_)))
    }
    pub fn install(&mut self) -> Result<(), String> {
        if let Some(version) = self.available_version().filter(|_| self.can_install()) {
            #[cfg(test)]
            let installer = if self.preview { install::launch_preview() } else { install::launch(version) };
            #[cfg(not(test))]
            let installer = install::launch(version);
            self.installer = Some(installer?);
            self.install_failed = false;
            self.error = None;
        }
        Ok(())
    }

    pub fn installer_running(&self) -> bool {
        self.installer.is_some()
    }

    fn download_percent(&self) -> Option<u8> {
        use handoff::Stage;
        self.installer.as_ref().map(|installer| match installer.stage {
            Stage::Preparing => 0,
            Stage::Downloading(percent) => percent,
            Stage::Verifying | Stage::Extracting | Stage::Confirming | Stage::Ready | Stage::Applying => 100,
        })
    }

    pub fn can_cancel_install(&self) -> bool {
        self.installer.as_ref().is_some_and(install::Running::can_cancel)
    }

    fn ready_to_install(&self) -> bool {
        self.installer.as_ref().is_some_and(|installer|
            installer.stage == handoff::Stage::Ready && installer.can_cancel())
    }

    pub(crate) fn install_failed(&self) -> bool {
        self.install_failed
    }

    fn approve_install(&mut self) -> Result<(), String> {
        self.installer.as_mut().ok_or_else(|| "No update is prepared".to_owned())?
            .approve().map_err(|error| error.to_string())
    }

    pub fn cancel_install(&mut self) -> Result<(), String> {
        if self.can_cancel_install() && let Some(installer) = &mut self.installer {
            installer.cancel().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub fn status(&self) -> String {
        match self.channel {
            Channel::Store => return i18n::text("update-store-managed").into(),
            Channel::Managed => return i18n::text("update-package-managed").into(),
            Channel::GitHub => {}
        }
        if let Some(installer) = &self.installer {
            use handoff::Stage;
            if installer.canceled { return i18n::text("update-canceling").into(); }
            return match installer.stage {
                Stage::Preparing => i18n::text("update-preparing").into(),
                Stage::Downloading(percent) => i18n::format("update-downloading", &[("percent", percent.to_string())]),
                Stage::Verifying => i18n::text("update-verifying").into(),
                Stage::Extracting => i18n::text("update-extracting").into(),
                Stage::Confirming => i18n::text("update-awaiting-confirmation").into(),
                Stage::Ready => i18n::text("update-ready").into(),
                Stage::Applying => i18n::text("update-applying").into(),
            };
        }
        if self.busy() {
            return i18n::text("update-checking").into();
        }
        if self.install_failed {
            return i18n::text("update-install-failed").into();
        }
        if let Some(error) = &self.error {
            return format!("{}: {error}", i18n::text("update-failed"));
        }
        if let Some(release) = &self.available {
            let available =
                i18n::format("update-available", &[("version", release.version.clone())]);
            if let InstallAvailability::Failed(error) = &release.install {
                return format!(
                    "{available} · {} ({error})",
                    i18n::text("update-manifest-unavailable")
                );
            }
            return available;
        }
        i18n::text(if self.checked {
            "update-current"
        } else {
            "update-manual"
        })
        .into()
    }
    pub fn check(&mut self) -> Result<(), String> {
        self.check_with_mode(false, Instant::now())
    }

    fn check_with_mode(&mut self, automatic: bool, now: Instant) -> Result<(), String> {
        if self.channel != Channel::GitHub {
            return Err(self.status());
        }
        #[cfg(test)]
        if self.preview {
            const PREVIEW_VERSION: &str = "0.28.2";
            let retry = self.available.as_ref().is_some_and(|release| release.version == PREVIEW_VERSION);
            return self.start(automatic, now, move |cancel| {
                // Leave enough time to toggle the preference while the simulated check is running.
                for _ in 0..12 {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Update canceled".into());
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                Ok(Some(AvailableRelease {
                    version: PREVIEW_VERSION.into(),
                    install: if retry {
                        InstallAvailability::Ready
                    } else {
                        InstallAvailability::Failed("模拟更新包校验失败".into())
                    },
                }))
            });
        }
        self.start(automatic, now, |cancel| {
            let canceled = || cancel.load(Ordering::Relaxed);
            let current = env!("CARGO_PKG_VERSION");
            let version = if let Some(bytes) = http::get(
                "github.com",
                "/Yuch3nE/luciddesk/releases/latest/download/version.json",
                &canceled,
            )? {
                parse_manifest(&bytes, current)?
            } else {
                let bytes = http::get(
                    "api.github.com",
                    "/repos/Yuch3nE/luciddesk/releases/latest",
                    &canceled,
                )?
                .ok_or("No published release")?;
                parse_release(&bytes, current)?
            };
            Ok(version.map(|version| {
                let install = install::kind().map_or(InstallAvailability::Manual, |kind| {
                    InstallAvailability::from_asset_check(assets::find_asset(
                        &version, kind, &canceled,
                    ))
                });
                AvailableRelease { version, install }
            }))
        })
    }
    fn start(
        &mut self,
        automatic: bool,
        now: Instant,
        job: impl FnOnce(Arc<AtomicBool>) -> CheckResult + Send + 'static,
    ) -> Result<(), String> {
        if self.busy() {
            return Ok(());
        }
        self.automatic = automatic;
        if !automatic { self.error = None; }
        let (sender, receiver) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let _ = sender.send(job(worker_cancel));
            })
            .map_err(|e| {
                self.check_failed(automatic, now, e.to_string());
                self.automatic = false;
                e.to_string()
            })?;
        self.work = Some(Work { receiver, cancel });
        Ok(())
    }
    pub fn poll(&mut self) {
        self.poll_at(Instant::now());
    }

    fn poll_at(&mut self, now: Instant) {
        if let Some(child) = &mut self.installer {
            match child.poll() {
                Ok(None) => return,
                Ok(Some(result)) => {
                    self.installer = None;
                    if let Err(error) = result {
                        self.install_failed = true;
                        crate::error_report::log("update.install", &error);
                    }
                }
                Err(error) => {
                    self.installer = None;
                    self.install_failed = true;
                    crate::error_report::log("update.wait", &luciddesk_diagnostics::error_chain(&error));
                }
            }
        }
        let Some(work) = &self.work else {
            return;
        };
        let result = match work.receiver.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Update check worker stopped".into())
            }
            Ok(result) => result,
        };
        self.work = None;
        let automatic = std::mem::take(&mut self.automatic);
        match result {
            Ok(available) => {
                self.next_check = Some(now + CHECK_INTERVAL);
                if let Some(release) = &available
                    && let InstallAvailability::Failed(error) = &release.install
                {
                    crate::error_report::log("update.manifest", error);
                    if automatic {
                        self.next_check = Some(now + FAILED_CHECK_INTERVAL);
                    }
                }
                self.available = available;
                self.install_failed = false;
                self.checked = true;
                self.error = None;
            }
            Err(error) => self.check_failed(automatic, now, error),
        }
    }

    fn check_failed(&mut self, automatic: bool, now: Instant, error: String) {
        self.next_check = Some(now + FAILED_CHECK_INTERVAL);
        crate::error_report::log(
            if automatic { "update.check.automatic" } else { "update.check.manual" },
            &error,
        );
        if !automatic {
            self.error = Some(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_channel_requires_confirmed_store_origin() {
        assert_eq!(Channel::resolve(Ok(false), || panic!()), Channel::GitHub);
        assert_eq!(Channel::resolve(Ok(true), || Ok(true)), Channel::Store);
        assert_eq!(Channel::resolve(Ok(true), || Ok(false)), Channel::Managed);
        let invalid = || Err(io::Error::from(io::ErrorKind::InvalidData));
        assert_eq!(Channel::resolve(Ok(true), invalid), Channel::Managed);
        assert_eq!(Channel::resolve(invalid(), || panic!()), Channel::Managed);
    }

    #[test]
    fn msix_never_schedules_or_starts_github_checks() {
        for channel in [Channel::Store, Channel::Managed] {
            let mut controller = Controller::with_channel(channel);
            let now = Instant::now();
            controller.maintain(true, now);
            controller.maintain(true, now + CHECK_INTERVAL);
            assert_eq!(controller.automatic_deadline(true), None);
            assert_eq!(controller.check(), Err(controller.status()));
            assert!(!controller.busy());
            assert!(!controller.can_install());
            assert!(controller.available_version().is_none());
        }
    }

    #[test]
    fn automatic_checks_obey_switch_interval_and_busy_work() {
        let now = std::time::Instant::now();
        let mut controller = Controller::default();
        assert!(!controller.automatic_due(false, now));
        controller.maintain(true, now);
        assert!(!controller.busy());
        assert!(!controller.automatic_due(true, now));
        assert!(controller.automatic_due(true, now + FIRST_CHECK_DELAY));
        completed(&mut controller, Ok(None), true);
        controller.poll_at(now);
        let next_hour = now + Duration::from_secs(60 * 60);
        assert!(!controller.automatic_due(
            true,
            next_hour - Duration::from_secs(1)
        ));
        assert!(controller.automatic_due(true, next_hour));
        let (_sender, receiver) = mpsc::channel();
        controller.work = Some(Work {
            receiver,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        assert!(!controller.automatic_due(true, next_hour));
        // Disabling automatic checks must leave a user-initiated check running.
        controller.set_automatic_enabled(false, next_hour);
        assert!(controller.busy());
    }

    #[test]
    fn reenabled_automatic_checks_are_due_immediately_after_canceling() {
        let now = Instant::now();
        let mut controller = Controller::default();
        controller.maintain(true, now);
        completed(&mut controller, Ok(None), true);
        controller.poll_at(now);

        let (sender, receiver) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        controller.work = Some(Work { receiver, cancel: Arc::clone(&cancel) });
        controller.automatic = true;
        let disabled_at = now + Duration::from_secs(5);
        controller.maintain(false, disabled_at);
        assert!(cancel.load(Ordering::Relaxed));
        assert!(!controller.busy());
        assert!(!controller.automatic_due(false, disabled_at));
        assert!(sender.send(Err("canceled worker result".into())).is_err());

        let enabled_at = disabled_at + Duration::from_secs(5);
        controller.set_automatic_enabled(true, enabled_at);
        assert_eq!(controller.automatic_deadline(true), Some(enabled_at));
        controller.set_automatic_enabled(true, enabled_at + Duration::from_secs(1));
        assert!(controller.automatic_due(true, enabled_at));
    }

    fn completed(controller: &mut Controller, result: CheckResult, automatic: bool) {
        let (sender, receiver) = mpsc::channel();
        sender.send(result).unwrap();
        controller.work = Some(Work {
            receiver,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        controller.automatic = automatic;
    }

    #[test]
    fn automatic_and_manual_results_update_status_without_notifications() {
        let now = std::time::Instant::now();
        let mut controller = Controller::default();
        for automatic in [true, false] {
            for version in ["1.0.0", "1.1.0"] {
                completed(
                    &mut controller,
                    Ok(Some(AvailableRelease {
                        version: version.into(),
                        install: if automatic {
                            InstallAvailability::Ready
                        } else {
                            InstallAvailability::Manual
                        },
                    })),
                    automatic,
                );
                controller.maintain(true, now);
                assert!(!controller.busy());
                assert!(controller.checked);
                assert_eq!(controller.available_version(), Some(version));
                assert_eq!(controller.can_install(), automatic);
                assert_eq!(controller.status(), i18n::format("update-available", &[("version", version.into())]));
            }
        }
        completed(&mut controller, Err("offline".into()), true);
        controller.maintain(true, now);
        assert!(controller.error.is_none());
        assert_eq!(controller.available_version(), Some("1.1.0"));
        assert!(!controller.automatic_due(true, now + FAILED_CHECK_INTERVAL - Duration::from_secs(1)));
        assert!(controller.automatic_due(true, now + FAILED_CHECK_INTERVAL));
        completed(&mut controller, Ok(None), true);
        controller.maintain(true, now);
        assert_eq!(controller.status(), i18n::text("update-current"));
    }

    #[test]
    fn version_manifest_matches_workspace_and_selects_newer_stable_versions() {
        let manifest = include_bytes!("../../../version.json");
        assert_eq!(parse_manifest(manifest, "0.0.0").unwrap().as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(parse_manifest(manifest, env!("CARGO_PKG_VERSION")).unwrap(), None);
        assert_eq!(parse_manifest(br#"{"version":"2.0.0-beta.1"}"#, "1.0.0").unwrap(), None);
        assert!(parse_manifest(br#"{"version":"bad"}"#, "1.0.0").is_err());
        assert!(parse_manifest(b"{}", "1.0.0").is_err());
    }

    fn release(tag: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false
        }))
        .unwrap()
    }
    #[test]
    fn numeric_versions_and_both_tag_styles_without_packages() {
        for tag in ["v0.10.0", "0.10.0"] {
            assert_eq!(
                parse_release(&release(tag), "0.9.9").unwrap(),
                Some("0.10.0".into())
            );
            assert_eq!(parse_release(&release(tag), "0.10.0").unwrap(), None);
            assert_eq!(parse_release(&release(tag), "0.11.0").unwrap(), None);
        }
    }
    #[test]
    fn rejects_preview_releases_and_invalid_metadata() {
        for flag in ["draft", "prerelease"] {
            let mut value: serde_json::Value = serde_json::from_slice(&release("v0.15.0")).unwrap();
            value[flag] = true.into();
            assert_eq!(
                parse_release(&serde_json::to_vec(&value).unwrap(), "0.14.0").unwrap(),
                None
            );
        }
        assert_eq!(
            parse_release(&release("0.15.0-beta.1"), "0.14.0").unwrap(),
            None
        );
        assert!(parse_release(&release("invalid"), "0.14.0").is_err());
        assert!(parse_release(b"invalid JSON", "0.14.0").is_err());
    }
    fn wait(controller: &mut Controller) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while controller.busy() {
            assert!(
                std::time::Instant::now() < deadline,
                "release check timed out"
            );
            controller.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    #[test]
    fn check_failure_can_be_retried_and_close_cancels_work() {
        let mut controller = Controller::default();
        controller.start(false, Instant::now(), |_| Err("offline".into())).unwrap();
        wait(&mut controller);
        assert_eq!(controller.error.as_deref(), Some("offline"));
        assert!(!controller.checked);
        controller
            .start(false, Instant::now(), |_| {
                Ok(Some(AvailableRelease {
                    version: "0.15.0".into(),
                    install: InstallAvailability::Manual,
                }))
            })
            .unwrap();
        wait(&mut controller);
        assert_eq!(controller.available_version(), Some("0.15.0"));
        assert!(!controller.can_install());
        controller.install().unwrap();
        assert!(controller.installer.is_none());
        assert!(controller.error.is_none());
        controller.start(false, Instant::now(), |_| Ok(None)).unwrap();
        let cancel = controller.work.as_ref().unwrap().cancel.clone();
        drop(controller);
        assert!(cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn updater_failure_keeps_the_verified_install_action_available() {
        let dir = tempfile::tempdir().unwrap();
        let child = std::process::Command::new("cmd.exe").args(["/D", "/C", "exit /B 1"]).spawn().unwrap();
        let mut controller = Controller::with_running_installer(child, dir.path().to_path_buf());
        wait(&mut controller);
        assert_eq!(controller.available_version(), Some("99.1.2"));
        assert!(controller.can_install());
        assert!(controller.error.is_none());
    }

    #[test]
    fn startup_requires_recovery_only_when_a_zip_replacement_is_pending() {
        let root = tempfile::tempdir().unwrap();
        let work = root.path().join(".luciddesk-update-fixture");
        let backup = work.join("backup");
        std::fs::create_dir_all(work.join("new")).unwrap();
        check_recovery(root.path()).unwrap();
        std::fs::create_dir(&backup).unwrap();
        for locale in 0..7 {
            i18n::with_locale(locale, || {
                let error = check_recovery(root.path()).unwrap_err();
                assert!(error.contains(".luciddesk-update-fixture"));
                assert!(!error.contains("update-recovery-required"));
            });
        }
        std::fs::rename(&backup, work.join("backup-completed")).unwrap();
        check_recovery(root.path()).unwrap();
        // The new updater keeps the payload separate from the marker.
        std::fs::create_dir(work.join("backup-files")).unwrap();
        std::fs::write(&backup, []).unwrap();
        assert!(check_recovery(root.path()).is_err());
        std::fs::remove_file(&backup).unwrap();
        check_recovery(root.path()).unwrap();
    }

    #[test]
    fn failed_asset_check_keeps_manual_download_and_reports_the_error() {
        let mut controller = Controller::default();
        completed(
            &mut controller,
            Ok(Some(AvailableRelease {
                version: "99.1.2".into(),
                install: InstallAvailability::from_asset_check::<()>(Err(
                    "invalid checksum".into()
                )),
            })),
            false,
        );
        controller.poll();
        assert_eq!(controller.available_version(), Some("99.1.2"));
        assert!(!controller.can_install());
        assert!(controller.status().contains("invalid checksum"));
        assert!(controller.check_needs_retry());
        assert!(matches!(
            InstallAvailability::from_asset_check::<()>(Ok(None)),
            InstallAvailability::Manual
        ));
    }

    #[test]
    fn automatic_asset_check_failure_keeps_the_new_version_and_retries() {
        let now = Instant::now();
        let mut controller = Controller::with_available_version("99.1.1");
        completed(&mut controller, Ok(Some(AvailableRelease {
            version: "99.1.2".into(),
            install: InstallAvailability::Failed("invalid checksum".into()),
        })), true);
        controller.maintain(true, now);

        assert_eq!(controller.available_version(), Some("99.1.2"));
        assert!(controller.status().contains("99.1.2"));
        assert!(controller.check_needs_retry());
        assert!(!controller.can_install());
        let retry_at = now + FAILED_CHECK_INTERVAL;
        assert_eq!(controller.automatic_deadline(true), Some(retry_at));

        completed(&mut controller, Ok(Some(AvailableRelease {
            version: "99.1.2".into(),
            install: InstallAvailability::Ready,
        })), true);
        controller.maintain(true, retry_at);
        assert!(controller.can_install());
        assert!(!controller.check_needs_retry());
        assert_eq!(controller.automatic_deadline(true), Some(retry_at + CHECK_INTERVAL));
    }

    #[test]
    #[ignore = "Checks GitHub metadata without downloading packages or opening a browser"]
    fn live_release_check() {
        let mut controller = Controller::default();
        controller.check().unwrap();
        wait(&mut controller);
        assert!(controller.error.is_none(), "{:?}", controller.error);
        assert!(controller.checked);
    }
}
