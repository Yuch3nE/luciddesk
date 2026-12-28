//! Single in-flight desktop audit, worker channel lifecycle, and idle backoff.
use super::{
    audit_schedule::AuditSchedule,
    inventory::{self, Inventory},
};
use crate::pane::diagnostics::{self, Operation};
use crate::pane::wake;
use luciddesk_core::ShellIdentity;
use luciddesk_diagnostics::Level;
use luciddesk_shell::ShellApartment;
use std::{
    fmt,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::{FILETIME, HANDLE};

windows_link::link!("kernel32.dll" "system" fn GetCurrentThread() -> HANDLE);
windows_link::link!("kernel32.dll" "system" fn GetThreadTimes(
    thread: HANDLE, creation: *mut FILETIME, exit: *mut FILETIME,
    kernel: *mut FILETIME, user: *mut FILETIME,
) -> i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AuditTrigger {
    Deadline,
    Invalidated,
    Urgent,
}

impl AuditTrigger {
    fn label(self) -> &'static str {
        match self {
            Self::Deadline => "deadline",
            Self::Invalidated => "invalidated",
            Self::Urgent => "urgent",
        }
    }
}

type AuditRequest = (Vec<ShellIdentity>, AuditTrigger);

#[derive(Default)]
struct AuditTimings {
    view: StageTiming,
    source: StageTiming,
    snapshot: StageTiming,
}

#[derive(Default)]
struct StageTiming(Option<(Duration, Option<u64>)>);

impl StageTiming {
    fn measure<T>(&mut self, enabled: bool, read: impl FnOnce() -> T) -> T {
        if !enabled {
            return read();
        }
        let cpu_start = thread_cpu_ticks();
        let started = Instant::now();
        let result = read();
        let elapsed = started.elapsed();
        let cpu_us = cpu_start
            .zip(thread_cpu_ticks())
            .and_then(|(start, end)| end.checked_sub(start))
            .map(|ticks| ticks / 10);
        self.0 = Some((elapsed, cpu_us));
        result
    }
}

impl fmt::Display for StageTiming {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some((elapsed, Some(cpu_us))) => write!(f, "{}/{}", elapsed.as_micros(), cpu_us),
            Some((elapsed, None)) => write!(f, "{}/unavailable", elapsed.as_micros()),
            None => f.write_str("skipped"),
        }
    }
}

// GetThreadTimes reports 100 ns units. Summing kernel and user time excludes waits.
fn thread_cpu_ticks() -> Option<u64> {
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    let success = unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    };
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    (success != 0).then(|| ticks(kernel) + ticks(user))
}

pub(super) struct AuditResult {
    pub(super) member_keys: Vec<String>,
    pub(super) inventory: Result<Option<Inventory>, String>,
}
pub(super) struct DesktopAudit {
    requests: mpsc::Sender<AuditRequest>,
    results: mpsc::Receiver<AuditResult>,
    pending: bool,
    discard_pending: bool,
    schedule: AuditSchedule,
    wake: wake::Wake,
    restart_needed: bool,
}
impl DesktopAudit {
    pub(super) fn start(wake: wake::Wake) -> Result<Self, String> {
        let (requests, receiver) = mpsc::channel::<AuditRequest>();
        let (sender, results) = mpsc::channel();
        let exit_wake = wake.clone();
        std::thread::Builder::new()
            .name("desktop-audit".into())
            .spawn(move || {
                // Declare the sender after the guard: disconnect the result
                // channel before waking the UI, including during unwinding.
                let _exit = exit_wake.on_drop();
                let sender = sender;
                let apartment = ShellApartment::initialize_sta()
                    .inspect_err(|error| diagnostics::failure(Operation::StartAudit, error));
                let mut reader = luciddesk_shell::NativeDesktopReader::default();
                let mut previous = None;
                while let Ok((managed, trigger)) = receiver.recv() {
                    let profile = luciddesk_diagnostics::enabled(Level::Info);
                    let started = profile.then(Instant::now);
                    let mut timings = AuditTimings::default();
                    let mut capture_reason = "unchanged";
                    let keys = inventory::revision_keys(&managed);
                    let result = match &apartment {
                        Ok(_) => (|| -> Result<Option<Inventory>, String> {
                            capture_reason = match &previous {
                                _ if trigger != AuditTrigger::Deadline => "forced",
                                None => "initial",
                                Some((_, _, old_keys)) if old_keys != &keys => "membership",
                                Some((old_view, old_source, _)) => {
                                    // Shell PIDL bytes can change without affecting any managed item.
                                    // Compare the entries the source can actually add to the inventory.
                                    let source_changed = !managed.is_empty()
                                        && old_source != &timings.source.measure(profile, || {
                                            inventory::managed_source(&managed)
                                        })?;
                                    if source_changed {
                                        "source"
                                    } else {
                                        let view = timings.view.measure(profile, || reader.revision())
                                            .inspect_err(|error| diagnostics::failure(Operation::NativeSnapshot, error))
                                            .map_err(crate::pane::desktop_ready::desktop_inventory_error)?;
                                        if old_view == &view {
                                            return Ok(None);
                                        }
                                        "view"
                                    }
                                }
                            };
                            // Capture the source after validating the native view so a change
                            // during that check cannot publish the earlier source entries.
                            let (snapshot, view, source) = timings.snapshot.measure(profile, || {
                                inventory::capture(&managed)
                            })?;
                            previous = Some((view, source, keys.clone()));
                            Ok(Some(snapshot))
                        })(),
                        Err(error) => Err(error.to_string()),
                    };
                    if let Some(started) = started && result.is_ok() {
                        diagnostics::completed(
                            Operation::ReadAudit,
                            format_args!(
                                "elapsed_us={} managed_count={} trigger={} capture_reason={} view_elapsed_cpu_us={} source_elapsed_cpu_us={} snapshot_elapsed_cpu_us={}",
                                started.elapsed().as_micros(),
                                keys.len(),
                                trigger.label(),
                                capture_reason,
                                timings.view,
                                timings.source,
                                timings.snapshot,
                            ),
                        );
                    }
                    if sender
                        .send(AuditResult {
                            member_keys: keys,
                            inventory: result,
                        })
                        .is_err()
                    {
                        break;
                    }
                    exit_wake.notify();
                }
            })
            .inspect_err(|error| diagnostics::failure(Operation::StartAudit, error))
            .map_err(|error| error.to_string())?;
        diagnostics::completed(Operation::StartAudit, "worker=desktop-audit");
        Ok(Self {
            requests,
            results,
            pending: false,
            discard_pending: false,
            schedule: Default::default(),
            wake,
            restart_needed: false,
        })
    }

    pub(super) fn invalidate(&mut self) {
        self.schedule.invalidate();
    }

    // A membership change or a new classification baseline invalidates captures
    // already in flight, even if their member keys still match.
    pub(super) fn invalidate_snapshot(&mut self) {
        self.discard_pending |= self.pending;
        self.schedule.invalidate();
    }

    pub(super) fn due(&self, elapsed: Duration) -> bool {
        !self.pending && self.schedule.due(elapsed)
    }

    pub(super) fn remaining(&self, elapsed: Duration) -> Option<Duration> {
        (!self.pending).then(|| self.schedule.remaining(elapsed))
    }

    pub(super) fn submit(
        &mut self,
        managed: Vec<ShellIdentity>,
        urgent: bool,
    ) -> Result<(), String> {
        self.submit_with(managed, urgent, Self::start)
    }

    fn submit_with(
        &mut self,
        managed: Vec<ShellIdentity>,
        urgent: bool,
        restart: impl FnOnce(wake::Wake) -> Result<Self, String>,
    ) -> Result<(), String> {
        if self.restart_needed {
            let mut fresh = restart(self.wake.clone())?;
            fresh.invalidate();
            *self = fresh;
        }
        let trigger = if self.schedule.start() {
            AuditTrigger::Invalidated
        } else if urgent {
            AuditTrigger::Urgent
        } else {
            AuditTrigger::Deadline
        };
        if self.requests.send((managed, trigger)).is_err() {
            return Err(self.disconnected());
        }
        self.pending = true;
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Result<Option<AuditResult>, String> {
        if !self.pending {
            return Ok(None);
        }
        match self.results.try_recv() {
            Ok(result) => {
                self.pending = false;
                if std::mem::take(&mut self.discard_pending) {
                    self.schedule.invalidate();
                    return Ok(None);
                }
                Ok(Some(result))
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(self.disconnected()),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
        }
    }

    fn disconnected(&mut self) -> String {
        self.pending = false;
        self.discard_pending = false;
        self.restart_needed = true;
        self.schedule.invalidate();
        crate::i18n::text("ui-desktop-audit-thread-stopped-restarting").into()
    }

    pub(super) fn complete(&mut self, changed: bool) {
        self.schedule.complete(changed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (
        DesktopAudit,
        mpsc::Receiver<AuditRequest>,
        mpsc::Sender<AuditResult>,
    ) {
        let (requests, receive) = mpsc::channel();
        let (send, results) = mpsc::channel();
        (
            DesktopAudit {
                requests,
                results,
                pending: false,
                discard_pending: false,
                schedule: Default::default(),
                wake: Default::default(),
                restart_needed: false,
            },
            receive,
            send,
        )
    }

    fn audit_once(audit: &mut DesktopAudit, managed: &[ShellIdentity]) -> Option<Inventory> {
        audit.submit(managed.to_vec(), false).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(result) = audit.poll().unwrap() {
                audit.complete(false);
                return result.inventory.unwrap();
            }
            assert!(Instant::now() < deadline, "desktop audit timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "reads the current interactive Explorer desktop"]
    fn live_audit_only_checks_sources_for_managed_items() {
        let directory = tempfile::tempdir().unwrap();
        let log = directory.path().join("desktop-audit.log");
        luciddesk_diagnostics::initialize_file(&log, "test", "audit-test", String::new);
        luciddesk_diagnostics::set_level(Level::Info);

        let mut empty_audit = DesktopAudit::start(wake::Wake::default()).unwrap();
        let mut managed_audit = DesktopAudit::start(wake::Wake::default()).unwrap();
        let managed = vec![ShellIdentity::FileSystem {
            path: directory.path().join("missing.lnk"),
            volume_id: None,
            file_id: None,
        }];
        assert!(audit_once(&mut empty_audit, &[]).is_some());
        assert!(audit_once(&mut managed_audit, &managed).is_some());
        // The next deadline checks only the sources that can affect each inventory.
        audit_once(&mut empty_audit, &[]);
        audit_once(&mut managed_audit, &managed);
        empty_audit.invalidate();
        assert!(audit_once(&mut empty_audit, &[]).is_some());

        let contents = std::fs::read_to_string(log).unwrap();
        let mut empty_samples = 0;
        let mut managed_samples = 0;
        let mut initial_samples = 0;
        let mut forced_samples = 0;
        for row in contents.lines().filter(|row| row.contains("desktop.audit.read_result")) {
            let initial = row.contains("capture_reason=initial");
            let forced = row.contains("capture_reason=forced");
            if initial || forced || row.contains("capture_reason=source") {
                assert!(row.contains("view_elapsed_cpu_us=skipped"));
                assert!(!row.contains("snapshot_elapsed_cpu_us=skipped"));
            }
            initial_samples += usize::from(initial);
            forced_samples += usize::from(forced);
            if row.contains("managed_count=0") {
                assert!(row.contains("source_elapsed_cpu_us=skipped"));
                empty_samples += 1;
            } else if row.contains("managed_count=1") {
                assert_eq!(row.contains("source_elapsed_cpu_us=skipped"), initial);
                assert!(
                    !row.contains("capture_reason=source"),
                    "an absent managed item leaves the source unchanged: {row}",
                );
                managed_samples += 1;
            }
        }
        assert_eq!((empty_samples, managed_samples), (3, 2));
        assert_eq!(initial_samples, 2);
        assert_eq!(forced_samples, 1);
    }

    #[test]
    #[ignore = "creates and removes a temporary hidden file on the interactive Explorer desktop"]
    fn live_deadline_audit_tracks_hidden_member_rename_write_and_deletion() {
        use std::{
            fs::{self, FileTimes},
            os::windows::ffi::{OsStrExt, OsStringExt},
            path::{Path, PathBuf},
            time::SystemTime,
        };
        use windows::Win32::{
            System::Com::CoTaskMemFree,
            UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath},
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
        };

        let _apartment = ShellApartment::initialize_sta().unwrap();
        let desktop = unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_Desktop, Default::default(), None).unwrap();
            let owned = PathBuf::from(std::ffi::OsString::from_wide(path.as_wide()));
            CoTaskMemFree(Some(path.0.cast()));
            owned
        };
        let fixture = || {
            tempfile::Builder::new()
                .prefix("luciddesk-audit-fixture-")
                .suffix(".txt")
                .tempfile_in(&desktop)
                .unwrap()
                .into_temp_path()
        };
        let original = fixture();
        let wide: Vec<_> = original.as_os_str().encode_wide().chain(Some(0)).collect();
        assert_ne!(
            unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) },
            0,
        );
        let original_path: &Path = original.as_ref();
        let legacy_identity = ShellIdentity::FileSystem {
            path: original_path.to_owned(),
            volume_id: None,
            file_id: None,
        };
        let source = inventory::managed_source(&[legacy_identity]).unwrap();
        assert_eq!(source.len(), 1);
        let identity = source[0].identity.clone();
        assert!(matches!(identity, ShellIdentity::FileSystem { file_id: Some(_), .. }));
        assert!(
            luciddesk_shell::native_desktop_snapshot().unwrap().items.iter()
                .all(|(entry, _, _)| !entry.identity.equivalent_to(&identity)),
            "the fixture must be filtered from the Explorer view",
        );

        let managed = [identity];
        let mut audit = DesktopAudit::start(wake::Wake::default()).unwrap();
        let initial = audit_once(&mut audit, &managed).unwrap();
        assert!(initial.items.iter().any(|item| item.identity == managed[0]));

        let renamed = fixture();
        fs::rename(&original, &renamed).unwrap();
        let renamed_path: &Path = renamed.as_ref();
        let after_rename = audit_once(&mut audit, &managed).expect("hidden rename must trigger capture");
        let renamed_item = after_rename.items.iter().find(|item| {
            item.identity.equivalent_to(&managed[0])
        }).unwrap();
        assert_eq!(renamed_item.identity.file_system_path(), Some(renamed_path));

        let modified = SystemTime::now() + Duration::from_secs(5);
        fs::OpenOptions::new().write(true).open(renamed_path).unwrap()
            .set_times(FileTimes::new().set_modified(modified)).unwrap();
        let after_write = audit_once(&mut audit, &managed).expect("hidden timestamp change must trigger capture");
        let written = after_write.items.iter().find(|item| {
            item.identity.equivalent_to(&managed[0])
        }).unwrap();
        assert_ne!(written.modified, renamed_item.modified);

        fs::remove_file(renamed_path).unwrap();
        let after_delete = audit_once(&mut audit, &managed).expect("hidden deletion must trigger capture");
        assert!(after_delete.items.iter().all(|item| !item.identity.equivalent_to(&managed[0])));
    }

    #[test]
    fn membership_round_trip_discards_old_result_even_when_keys_match() {
        let (mut audit, requests, results) = fixture();
        audit.submit(Vec::new(), false).unwrap();
        requests.recv().unwrap();
        audit.invalidate_snapshot();
        audit.invalidate_snapshot();
        results.send(AuditResult { member_keys: Vec::new(), inventory: Ok(None) }).unwrap();
        assert!(audit.poll().unwrap().is_none(), "same keys do not make a pre-drag snapshot current");
        assert!(audit.due(Duration::ZERO));
        audit.submit(Vec::new(), false).unwrap();
        assert_eq!(requests.recv().unwrap().1, AuditTrigger::Invalidated);
        results.send(AuditResult { member_keys: Vec::new(), inventory: Ok(None) }).unwrap();
        assert!(audit.poll().unwrap().is_some());
        // With no snapshot in flight, invalidation must not discard the next one.
        audit.invalidate_snapshot();
        audit.submit(Vec::new(), false).unwrap();
        assert_eq!(requests.recv().unwrap().1, AuditTrigger::Invalidated);
        results.send(AuditResult { member_keys: Vec::new(), inventory: Ok(None) }).unwrap();
        assert!(audit.poll().unwrap().is_some());
    }

    #[test]
    fn organize_confirmation_discards_a_completed_capture_and_forces_another() {
        let (mut audit, requests, results) = fixture();
        audit.submit(Vec::new(), false).unwrap();
        requests.recv().unwrap();
        results.send(AuditResult {
            member_keys: Vec::new(),
            inventory: Ok(Some(inventory::Inventory { icon_size: 48, spacing: (88, 96), dpi: 96, items: Vec::new() })),
        }).unwrap();

        audit.invalidate_snapshot();
        assert!(audit.poll().unwrap().is_none());
        assert!(audit.due(Duration::ZERO));
        audit.submit(Vec::new(), false).unwrap();
        assert_eq!(requests.recv().unwrap().1, AuditTrigger::Invalidated);
    }

    #[test]
    fn disconnected_in_flight_worker_restarts_with_a_forced_capture() {
        let (mut audit, requests, results) = fixture();
        audit.submit(Vec::new(), false).unwrap();
        assert_eq!(requests.recv().unwrap().1, AuditTrigger::Deadline);
        drop(results);
        assert!(audit.poll().is_err());
        assert!(!audit.pending);
        assert!(audit.due(Duration::ZERO));
        // A failed spawn retains the restart request for the outer retry timer.
        assert!(
            audit
                .submit_with(Vec::new(), false, |_| Err("spawn failed".into()))
                .is_err()
        );
        assert!(audit.restart_needed);
        let (fresh, requests, results) = fixture();
        audit.submit_with(Vec::new(), false, |_| Ok(fresh)).unwrap();
        assert_eq!(requests.recv().unwrap().1, AuditTrigger::Invalidated);
        results
            .send(AuditResult {
                member_keys: Vec::new(),
                inventory: Ok(None),
            })
            .unwrap();
        assert!(audit.poll().unwrap().is_some());
        assert!(!audit.pending);
        assert!(!audit.restart_needed);
    }

    #[test]
    fn worker_exit_before_submission_also_allows_recreation() {
        let (mut audit, requests, _results) = fixture();
        drop(requests);
        assert!(audit.submit(Vec::new(), false).is_err());
        assert!(!audit.pending);
        assert!(audit.restart_needed);
        assert!(audit.due(Duration::ZERO));
    }
}
