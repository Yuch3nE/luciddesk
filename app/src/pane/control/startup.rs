//! Asynchronous operating-system startup operations with process-local receipts.
use super::json;
use crate::startup::{Commit, Operation, Request as StartupRequest, Service, Status};

#[derive(Default)]
pub(super) struct Control {
    service: Service,
    pending: Option<Operation>,
    operation_id: Option<String>,
}

fn result(
    id: &str,
    operation: &str,
    commit: &str,
    status: Status,
    changed: Option<bool>,
    error: Option<&str>,
) -> serde_json::Value {
    json!({"scope":"system","operation_id":id,"operation_status":operation,"commit_status":commit,
        "presentation_status":if operation=="pending"{"pending"}else if error.is_some(){"failed"}else{"applied"},
        "changed":changed,"startup_status":status.code(),"error":error})
}
impl Control {
    pub(super) fn new(service: Service) -> Self {
        Self {
            service,
            pending: None,
            operation_id: None,
        }
    }

    pub(super) fn needs_poll(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn poll(&mut self) -> Option<(String, serde_json::Value)> {
        let outcome = self.service.poll(&mut self.pending)?;
        if let Some(error) = &outcome.error {
            luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "cli.startup", error);
        }
        let id = self.operation_id.take()?;
        let (commit, changed) = match outcome.commit {
            Commit::Changed => ("committed", Some(true)),
            Commit::Unchanged => ("unchanged", Some(false)),
            Commit::Rejected => ("not_committed", Some(false)),
            Commit::Unknown | Commit::Interrupted => ("unknown", None),
        };
        let data = result(
            &id,
            if outcome.error.is_some() {
                "failed"
            } else {
                "completed"
            },
            commit,
            outcome.state.status,
            changed,
            outcome.error.as_deref(),
        );
        Some((id, data))
    }

    pub(super) fn apply(
        &mut self,
        id: &str,
        enabled: bool,
        expected_status: &str,
    ) -> serde_json::Value {
        let started = Status::from_code(expected_status)
            .ok_or_else(|| "Invalid expected startup status".to_owned())
            .and_then(|expected| {
                self.service
                    .try_start(StartupRequest::SetEnabled { enabled, expected })
            })
            .and_then(|pending| {
                pending.ok_or_else(|| {
                    "Startup operation is busy; query current request before retrying".to_owned()
                })
            });
        match started {
            Ok(pending) => {
                self.pending = Some(pending);
                self.operation_id = Some(id.into());
                result(
                    id,
                    "pending",
                    "pending",
                    self.service.state().status,
                    None,
                    None,
                )
            }
            Err(error) => result(
                id,
                "failed",
                "not_committed",
                self.service.state().status,
                Some(false),
                Some(&error),
            ),
        }
    }
    pub(super) fn query(&mut self) -> serde_json::Value {
        let (state, error) = self.service.cached().unwrap_or_else(|| {
            let error = self.service.refresh_if_idle(&mut self.pending).err();
            (self.service.state(), error)
        });
        let status = state.status;
        let busy = self.service.busy();
        json!({"status":status.code(),"busy":busy,"error":if busy { None } else { error.as_deref() },
            "warning":state.warning(),
            "editable":state.editable() && !busy && error.is_none(),"registered":state.registered(),
            "effective_enabled":status.effective_enabled(),
            "operation_id":self.operation_id.as_deref(),"cache_seconds":Service::TTL.as_secs()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::startup::Completion;

    #[test]
    fn startup_completion_invalidates_open_settings_without_a_followup_request() {
        use crate::pane;
        use std::{cell::RefCell, rc::Rc};
        use windows_sys::Win32::{
            Graphics::Gdi::{GetUpdateRect, ValidateRect},
            UI::WindowsAndMessaging::{SendMessageW, WM_CLOSE},
        };
        let _sta = pane::test_support::apartment();
        let _graphics = pane::native_graphics::GraphicsLifetime;
        let state = Rc::new(RefCell::new(pane::tests::test_state()));
        let mut snapshot = super::super::Snapshot::new();
        snapshot.startup = Control::new(state.borrow().startup.clone());
        let (sender, receiver) = snapshot.startup.service.pending_for_test(true);
        snapshot.startup.pending = Some(receiver);
        snapshot.startup.operation_id = Some("write".into());
        pane::settings::show_home(&state, None).unwrap();
        let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
        crate::pane::test_support::wait_until_revealed(hwnd);
        unsafe {
            ValidateRect(hwnd, std::ptr::null());
            assert_eq!(GetUpdateRect(hwnd, std::ptr::null_mut(), 0), 0);
        }
        sender
            .send(Completion {
                state: Status::Enabled.into(),
                commit: Commit::Changed,
                error: None,
            })
            .unwrap();
        snapshot.poll_startup(&state.borrow());
        assert!(!snapshot.startup.needs_poll());
        unsafe {
            assert_ne!(GetUpdateRect(hwnd, std::ptr::null_mut(), 0), 0);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }

    #[test]
    fn startup_worker_disconnect_discards_cached_success_and_rechecks_without_writing() {
        let service = Service::default();
        service.observe_for_test(Status::Enabled);
        let mut cli = Control::new(service.clone());
        let (tx, receiver) = service.pending_for_test(true);
        cli.pending = Some(receiver);
        cli.operation_id = Some("disable".into());
        drop(tx);
        let (id, receipt) = cli.poll().unwrap();
        assert_eq!(id, "disable");
        assert_eq!(receipt["commit_status"], "unknown");
        assert_eq!(receipt["operation_status"], "failed");
        assert_eq!(receipt["startup_status"], "unknown");
        let data = cli.query();
        assert_eq!(data["busy"], true);
        assert_eq!(data["editable"], false);
        assert!(data["operation_id"].is_null());
        assert!(cli.needs_poll() && cli.operation_id.is_none());
    }

    #[test]
    fn startup_interrupted_cli_write_leaves_the_queued_settings_refresh_in_charge() {
        let service = Service::default();
        let mut cli = Control::new(service.clone());
        let mut gui = crate::startup::Controller::new(service.clone());
        let (tx, operation) = service.pending_for_test(true);
        cli.pending = Some(operation);
        cli.operation_id = Some("write".into());
        gui.start(StartupRequest::AUTO_REFRESH).unwrap();
        drop(tx);

        let (id, receipt) = cli.poll().unwrap();
        assert_eq!(id, "write");
        assert_eq!(receipt["commit_status"], "unknown");
        assert!(!cli.needs_poll());
        assert!(cli.query()["operation_id"].is_null());
        assert!(gui.busy() && gui.needs_poll());
        assert!(gui.poll().is_none());
        assert!(gui.needs_poll());
    }

    #[test]
    fn startup_query_disconnect_never_exposes_previous_editable_state() {
        let service = Service::default();
        service.observe_for_test(Status::Enabled);
        let mut cli = Control::new(service.clone());
        let (tx, receiver) = service.pending_for_test(false);
        cli.pending = Some(receiver);
        drop(tx);
        assert!(cli.poll().is_none());
        let data = cli.query();
        assert_eq!(data["status"], "unknown");
        assert_eq!(data["editable"], false);
        assert!(data["error"].is_string());
    }

    #[test]
    fn startup_gui_job_blocks_cli_even_with_a_fresh_cached_state() {
        let service = Service::default();
        service.observe_for_test(Status::Off);
        let mut gui = crate::startup::Controller::new(service.clone());
        let mut cli = Control::new(service);
        gui.start(StartupRequest::AUTO_REFRESH).unwrap();
        let read = cli.query();
        assert_eq!(read["busy"], true);
        assert_eq!(read["editable"], false);
        assert!(read["operation_id"].is_null());
        assert!(!cli.needs_poll());
        assert_eq!(
            cli.apply("blocked", false, "off")["commit_status"],
            "not_committed"
        );
        assert!(!cli.needs_poll());
        assert!(gui.busy());
    }

    #[test]
    fn startup_clients_share_observations_but_receipts_keep_their_own_result() {
        let service = Service::default();
        let gui = crate::startup::Controller::new(service.clone());
        let mut cli = Control::new(service.clone());
        service.observe_for_test(Status::Off);
        assert_eq!(cli.query()["status"], "off");
        let (sender, receiver) = service.pending_for_test(true);
        cli.pending = Some(receiver);
        cli.operation_id = Some("write".into());
        assert!(gui.busy());
        assert!(!gui.needs_poll());
        service.observe_for_test(Status::Enabled);
        sender
            .send(Completion {
                state: Status::Enabled.into(),
                commit: Commit::Changed,
                error: None,
            })
            .unwrap();
        assert_eq!(gui.state().status, Status::Enabled);
        service.observe_for_test(Status::DisabledByWindows);
        assert_eq!(cli.poll().unwrap().1["startup_status"], "enabled");
        assert!(!gui.busy());
        let read = cli.query();
        assert_eq!(read["busy"], false);
        assert_eq!(read["status"], gui.state().status.code());
        assert_eq!(read["registered"], true);
        assert_eq!(read["effective_enabled"], false);
        assert_eq!(read["editable"], true);
    }

    #[test]
    fn startup_apply_rejects_unknown_expected_status_without_starting_worker() {
        let mut control = Control::default();
        let outcome = control.apply("one", true, "invalid");
        assert_eq!(outcome["operation_status"], "failed");
        assert_eq!(outcome["commit_status"], "not_committed");
        assert_eq!(outcome["changed"], false);
        assert!(control.pending.is_none());
    }

    #[test]
    fn startup_completion_distinguishes_pending_noop_limited_and_unknown() {
        for (state, commit, error, expected_commit, operation) in [
            (
                Status::Off,
                Commit::Unchanged,
                None,
                "unchanged",
                "completed",
            ),
            (
                Status::Enabled,
                Commit::Changed,
                None,
                "committed",
                "completed",
            ),
            (
                Status::DisabledByWindows,
                Commit::Changed,
                Some("disabled"),
                "committed",
                "failed",
            ),
            (
                Status::Off,
                Commit::Rejected,
                Some("desktop version enabled"),
                "not_committed",
                "failed",
            ),
            (
                Status::Unknown,
                Commit::Unknown,
                Some("injected OS failure"),
                "unknown",
                "failed",
            ),
        ] {
            let outcome = Completion {
                state: state.into(),
                commit,
                error: error.map(str::to_owned),
            };
            let mut control = Control::default();
            let (sender, receiver) = control.service.pending_for_test(true);
            control.pending = Some(receiver);
            control.operation_id = Some("one".into());
            assert!(control.poll().is_none());
            assert_eq!(control.query()["busy"], true);
            assert_eq!(
                control.apply("two", true, "off")["commit_status"],
                "not_committed"
            );
            sender.send(outcome).unwrap();
            let (id, result) = control.poll().unwrap();
            assert_eq!(id, "one");
            assert_eq!(result["commit_status"], expected_commit);
            assert_eq!(result["operation_status"], operation);
            assert_eq!(result["startup_status"], state.code());
            assert!(control.poll().is_none());
            assert!(!control.needs_poll());
        }
    }
}
