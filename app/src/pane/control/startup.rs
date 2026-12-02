//! Asynchronous operating-system startup operations with process-local receipts.
use super::*;
use crate::startup::{ChangeError, State, Status};
struct Pending {
    id: Option<String>,
    enabled: Option<bool>,
    receiver: mpsc::Receiver<Result<(State, State), ChangeError>>,
}
pub(super) struct Control {
    state: State,
    error: Option<String>,
    pending: Option<Pending>,
    checked: Option<Instant>,
}
impl Default for Control {
    fn default() -> Self {
        Self {
            state: Status::Unknown.into(),
            error: None,
            pending: None,
            checked: None,
        }
    }
}
fn result(
    id: &str,
    operation: &str,
    commit: &str,
    status: Status,
    changed: Option<bool>,
    error: Option<String>,
) -> serde_json::Value {
    json!({"scope":"system","operation_id":id,"operation_status":operation,"commit_status":commit,
        "presentation_status":if operation=="pending"{"pending"}else if error.is_some(){"failed"}else{"applied"},
        "changed":changed,"startup_status":status.code(),"error":error})
}
impl Control {
    pub(super) fn poll(&mut self) -> Option<(String, serde_json::Value)> {
        let pending = self.pending.as_ref()?;
        let outcome = match pending.receiver.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(ChangeError::Failed(
                "Startup worker disconnected; query OS state before retrying".into(),
            )),
        };
        let pending = self.pending.take().unwrap();
        self.checked = Some(Instant::now());
        let (commit, changed) = match outcome {
            Ok((before, after)) => {
                self.state = after;
                let (before, after) = (before.status, after.status);
                self.error = pending.enabled.and_then(|enabled| {
                    let reached = if enabled {
                        matches!(after, Status::Enabled | Status::EnabledByPolicy)
                    } else {
                        after == Status::Off
                    };
                    (!reached).then(|| {
                        format!(
                            "Windows did not reach the requested state: {}",
                            after.code()
                        )
                    })
                });
                (
                    if before == after {
                        "unchanged"
                    } else {
                        "committed"
                    },
                    Some(before != after),
                )
            }
            Err(ChangeError::Rejected { state, message }) => {
                self.state = state;
                self.error = Some(message);
                ("not_committed", Some(false))
            }
            Err(ChangeError::Failed(error)) => {
                self.state = Status::Unknown.into();
                self.error = Some(error);
                ("unknown", None)
            }
        };
        if let Some(error) = &self.error {
            luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "cli.startup", error);
        }
        pending.id.map(|id| {
            let data = result(
                &id,
                if self.error.is_some() {
                    "failed"
                } else {
                    "completed"
                },
                commit,
                self.state.status,
                changed,
                self.error.clone(),
            );
            (id, data)
        })
    }
    fn launch(
        &mut self,
        id: Option<String>,
        enabled: Option<bool>,
        expected: Option<Status>,
    ) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("Startup operation is busy; query current request before retrying".into());
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("cli-startup".into())
            .spawn(move || {
                let _ = sender.send(crate::startup::operation_checked(enabled, expected));
            })
            .map_err(|e| e.to_string())?;
        self.pending = Some(Pending {
            id,
            enabled,
            receiver,
        });
        self.error = None;
        Ok(())
    }
    pub(super) fn apply(
        &mut self,
        id: &str,
        enabled: bool,
        expected_status: &str,
    ) -> serde_json::Value {
        let started = Status::from_code(expected_status)
            .ok_or_else(|| "Invalid expected startup status".to_owned())
            .and_then(|expected| self.launch(Some(id.into()), Some(enabled), Some(expected)));
        match started {
            Ok(()) => result(id, "pending", "pending", self.state.status, None, None),
            Err(error) => result(
                id,
                "failed",
                "not_committed",
                self.state.status,
                Some(false),
                Some(error),
            ),
        }
    }
    pub(super) fn query(&mut self) -> serde_json::Value {
        if self.pending.is_none()
            && self
                .checked
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
        {
            if let Err(error) = self.launch(None, None, None) {
                self.error = Some(error);
                self.checked = Some(Instant::now());
            }
        }
        let status = self.state.status;
        json!({"status":status.code(),"busy":self.pending.is_some(),"error":self.error,
            "warning":self.state.warning(),
            "editable":self.state.editable() && self.pending.is_none(),"registered":status.registered(),
            "effective_enabled":matches!(status,Status::Enabled|Status::EnabledByPolicy),
            "operation_id":self.pending.as_ref().and_then(|p|p.id.as_deref()),"cache_seconds":5})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for (outcome, desired, commit, operation, expected_status) in [
            (
                Ok((Status::Off.into(), Status::Off.into())),
                false,
                "unchanged",
                "completed",
                "off",
            ),
            (
                Ok((Status::Off.into(), Status::Enabled.into())),
                true,
                "committed",
                "completed",
                "enabled",
            ),
            (
                Ok((Status::Off.into(), Status::DisabledByWindows.into())),
                true,
                "committed",
                "failed",
                "disabled_by_windows",
            ),
            (
                Err(ChangeError::Rejected {
                    state: Status::Off.into(),
                    message: "desktop version enabled".into(),
                }),
                true,
                "not_committed",
                "failed",
                "off",
            ),
            (
                Err(ChangeError::Failed("injected OS failure".into())),
                true,
                "unknown",
                "failed",
                "unknown",
            ),
        ] {
            let mut control = Control::default();
            let (sender, receiver) = mpsc::channel();
            control.pending = Some(Pending {
                id: Some("one".into()),
                enabled: Some(desired),
                receiver,
            });
            assert!(control.poll().is_none());
            assert_eq!(control.query()["busy"], true);
            assert_eq!(
                control.apply("two", true, "off")["commit_status"],
                "not_committed"
            );
            sender.send(outcome).unwrap();
            let (id, result) = control.poll().unwrap();
            assert_eq!(id, "one");
            assert_eq!(result["commit_status"], commit);
            assert_eq!(result["operation_status"], operation);
            assert_eq!(result["startup_status"], expected_status);
            assert!(control.poll().is_none());
            assert_eq!(control.query()["busy"], false);
        }
    }
}
