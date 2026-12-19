//! One observed OS state for the settings window and the automation endpoint.
//! Only workers wait on the operation lock. Reading a snapshot never waits on Windows.
use super::{APPROVED, CURRENT_USER, ChangeError, RUN, Request, State, Status, apply_enabled};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex, Weak, mpsc},
    time::{Duration, Instant},
};

fn log_error(message: &str) {
    luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "startup", message);
}

#[derive(Clone, Default)]
pub(crate) struct Service(Arc<Mutex<Shared>>);

#[derive(Default)]
struct Shared {
    observed: Option<Observation>,
    active: Weak<()>,
}

// Both the worker and its uncollected result keep the operation busy. Closing
// either window cannot unlock a write which is still running on Windows.
pub(crate) struct Operation {
    receiver: mpsc::Receiver<Completion>,
    _active: Arc<()>,
    report_error: bool,
}

impl Service {
    // Retire the original receipt before trying to reserve a read-only recovery.
    // A queued refresh or confirmed transfer already owns the next observation.
    pub(crate) fn poll(&self, pending: &mut Option<Operation>) -> Option<Completion> {
        let operation = pending.as_ref()?;
        let result = match operation.receiver.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => self.interrupted(),
        };
        let recover = operation.report_error && result.commit == Commit::Interrupted;
        *pending = None;
        if recover && let Err(error) = self.refresh_if_idle(pending) {
            log_error(&error);
        }
        Some(result)
    }

    pub(crate) fn refresh_if_idle(&self, pending: &mut Option<Operation>) -> Result<(), String> {
        if let Some(refresh) = self.try_start(Request::AUTO_REFRESH)? {
            *pending = Some(refresh);
        }
        Ok(())
    }

    fn interrupted(&self) -> Completion {
        let failed = Completion {
            state: Status::Unknown.into(),
            commit: Commit::Interrupted,
            error: Some("Startup worker disconnected; query OS state before retrying".into()),
        };
        self.publish(failed.state, failed.error.clone());
        failed
    }
}

struct Observation {
    state: State,
    query_error: Option<String>,
    checked: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Commit {
    Changed,
    Unchanged,
    Rejected,
    Unknown,
    Interrupted,
}

pub(crate) struct Completion {
    pub state: State,
    pub commit: Commit,
    pub error: Option<String>,
}

impl Completion {
    fn checked(before: State, after: State, desired: Option<bool>) -> Self {
        let reached = match desired {
            Some(true) => after.status.effective_enabled(),
            Some(false) => after.status == Status::Off,
            None => true,
        };
        Self {
            state: after,
            commit: if before.status == after.status {
                Commit::Unchanged
            } else {
                Commit::Changed
            },
            error: (!reached).then(|| {
                format!(
                    "{} {}",
                    crate::i18n::text("startup-not-applied"),
                    after.restriction_message()
                )
            }),
        }
    }

    fn failed(state: State, error: String) -> Self {
        Self {
            state,
            commit: Commit::Unknown,
            error: Some(error),
        }
    }
}

impl Service {
    pub(crate) const TTL: Duration = Duration::from_secs(5);

    pub(crate) fn state(&self) -> State {
        self.0
            .lock()
            .unwrap()
            .observed
            .as_ref()
            .map_or_else(|| Status::Unknown.into(), |o| o.state)
    }

    pub(crate) fn cached(&self) -> Option<(State, Option<String>)> {
        let latest = self.0.lock().unwrap();
        let observed = latest.observed.as_ref()?;
        (observed.checked.elapsed() < Self::TTL)
            .then(|| (observed.state, observed.query_error.clone()))
    }

    fn publish(&self, state: State, query_error: Option<String>) {
        self.0.lock().unwrap().observed = Some(Observation {
            state,
            query_error,
            checked: Instant::now(),
        });
    }

    #[cfg(test)]
    pub(crate) fn observe_for_test(&self, status: Status) {
        self.publish(status.into(), None);
    }

    fn launch(&self, active: Arc<()>, request: Request) -> Result<Operation, String> {
        let (desired, expected, report_error) = match request {
            Request::Refresh { report_error } => (None, None, report_error),
            Request::SetEnabled { enabled, expected } => (Some(enabled), Some(expected), true),
        };
        self.dispatch(active, report_error, move |service| {
            service.finish(
                apply_enabled(desired, expected),
                desired,
                desired.is_some(),
                || apply_enabled(None, None),
            )
        })
    }

    fn finish(
        &self,
        result: Result<(State, State), ChangeError>,
        desired: Option<bool>,
        writing: bool,
        recheck: impl FnOnce() -> Result<(State, State), ChangeError>,
    ) -> Completion {
        let mut query_error = None;
        let completion = match result {
            Ok((before, after)) => Completion::checked(before, after, desired),
            Err(ChangeError::Rejected { state, message }) => Completion {
                state,
                commit: Commit::Rejected,
                error: Some(message),
            },
            Err(ChangeError::Failed(error)) => {
                let state = if writing {
                    match recheck() {
                        Ok((_, state)) => state,
                        Err(
                            ChangeError::Failed(message) | ChangeError::Rejected { message, .. },
                        ) => {
                            query_error = Some(message);
                            Status::Unknown.into()
                        }
                    }
                } else {
                    query_error = Some(error.clone());
                    Status::Unknown.into()
                };
                Completion::failed(state, error)
            }
        };
        // An unsuccessful write is reported to its caller, not as a failed read.
        self.publish(completion.state, query_error);
        completion
    }

    pub(crate) fn busy(&self) -> bool {
        self.0.lock().unwrap().active.strong_count() != 0
    }

    // The existing reservation is returned on contention. A deferred read can
    // hold it across UI timer ticks without a release/reacquire gap.
    fn reserve(&self) -> Result<Arc<()>, Arc<()>> {
        let mut shared = self.0.lock().unwrap();
        if let Some(active) = shared.active.upgrade() {
            return Err(active);
        }
        let active = Arc::new(());
        shared.active = Arc::downgrade(&active);
        Ok(active)
    }

    #[cfg(test)]
    pub(crate) fn pending_for_test(
        &self,
        report_error: bool,
    ) -> (mpsc::Sender<Completion>, Operation) {
        let (sender, receiver) = mpsc::channel();
        (
            sender,
            Operation {
                receiver,
                _active: self.reserve().unwrap(),
                report_error,
            },
        )
    }

    // Busy is a normal outcome for background reads. Explicit writes report it to the caller.
    pub(crate) fn try_start(&self, request: Request) -> Result<Option<Operation>, String> {
        self.reserve()
            .ok()
            .map(|active| self.launch(active, request))
            .transpose()
    }

    fn dispatch(
        &self,
        active: Arc<()>,
        report_error: bool,
        run: impl FnOnce(&Self) -> Completion + Send + 'static,
    ) -> Result<Operation, String> {
        let (sender, receiver) = mpsc::channel();
        let service = self.clone();
        let worker = active.clone();
        std::thread::Builder::new()
            .name("login-startup".into())
            .spawn(move || {
                // Serialize OS access and publication, including interruptions.
                // A later transfer may finish before the first result is polled.
                static OPERATION: Mutex<()> = Mutex::new(());
                let guard = OPERATION
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&service)))
                        .unwrap_or_else(|_| service.interrupted());
                drop(guard);
                drop(worker);
                if let Err(mpsc::SendError(Completion {
                    error: Some(error), ..
                })) = sender.send(result)
                {
                    log_error(&error);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Operation {
            receiver,
            _active: active,
            report_error,
        })
    }
}

pub(crate) struct Controller {
    service: Service,
    pending: Option<Operation>,
    confirmed: Rc<RefCell<Option<Operation>>>,
    deferred: Option<Deferred>,
}

// A modal confirmation may outlive its owner. Only receipt delivery depends
// on the window. The confirmed request goes straight to the worker.
pub(crate) struct Confirmation {
    service: Service,
    receipt: std::rc::Weak<RefCell<Option<Operation>>>,
}

impl Confirmation {
    pub(crate) fn submit(
        self,
        transfer: super::Transfer,
        watch: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        self.dispatch(
            move |service| {
                let result = transfer
                    .apply(CURRENT_USER, RUN, APPROVED)
                    .map(|after| (Status::OtherLocation.into(), after))
                    .map_err(ChangeError::Failed);
                service.finish(result, None, true, || apply_enabled(None, None))
            },
            watch,
        )
    }

    fn dispatch(
        self,
        run: impl FnOnce(&Service) -> Completion + Send + 'static,
        watch: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let receipt = self.receipt.upgrade();
        if receipt.as_ref().is_some_and(|slot| slot.borrow().is_some()) {
            return Err(crate::i18n::text("startup-working").into());
        }
        // An activation refresh can already hold a reservation. OS work
        // remains serialized and Transfer::apply rechecks the original value.
        let active = self.service.reserve().unwrap_or_else(|active| active);
        let operation = self.service.dispatch(active, true, run)?;
        if let Some(slot) = receipt {
            watch()?;
            *slot.borrow_mut() = Some(operation);
        }
        Ok(())
    }
}

// Keep the shared reservation across the interval between the CLI and
// settings timers. Only the settings window queues follow-up reads.
struct Deferred {
    report_error: bool,
    active: Arc<()>,
}

impl Controller {
    pub fn new(service: Service) -> Self {
        Self {
            service,
            pending: None,
            deferred: None,
            confirmed: Rc::default(),
        }
    }
    pub fn state(&self) -> State {
        self.service.state()
    }
    pub fn busy(&self) -> bool {
        self.service.busy()
    }

    pub fn needs_poll(&self) -> bool {
        self.pending.is_some() || self.confirmed.borrow().is_some() || self.deferred.is_some()
    }

    pub(crate) fn confirmation(&self) -> Confirmation {
        Confirmation {
            service: self.service.clone(),
            receipt: Rc::downgrade(&self.confirmed),
        }
    }

    pub(crate) fn start(&mut self, request: Request) -> Result<(), String> {
        let active = match self.service.reserve() {
            Ok(active) => active,
            Err(active) => {
                let Request::Refresh { report_error } = request else {
                    return Err(crate::i18n::text("startup-working").into());
                };
                let refresh = self.deferred.get_or_insert(Deferred {
                    report_error,
                    active,
                });
                refresh.report_error |= report_error;
                return Ok(());
            }
        };
        self.pending = Some(self.service.launch(active, request)?);
        Ok(())
    }

    pub fn poll(&mut self) -> Option<String> {
        let mut error = None;
        if let Some(operation) = &self.pending {
            let report_error = operation.report_error;
            error = self.service.poll(&mut self.pending)?.error;
            if !report_error && let Some(message) = error.take() {
                log_error(&message);
            }
        }
        if let Some(operation) = self.confirmed.take() {
            self.pending = Some(operation);
        } else if let Some(Deferred {
            report_error,
            active,
        }) = self.deferred.take_if(|d| Arc::strong_count(&d.active) == 1)
        {
            match self
                .service
                .launch(active, Request::Refresh { report_error })
            {
                Ok(operation) => self.pending = Some(operation),
                Err(message) => {
                    error = Some(match error {
                        Some(prior) => format!("{prior}\n{message}"),
                        None => message,
                    });
                }
            }
        }
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_refresh_while_result_is_unread_runs_exactly_one_followup() {
        let service = Service::default();
        let mut gui = Controller::new(service.clone());
        let (tx, operation) = service.pending_for_test(true);
        gui.pending = Some(operation);
        tx.send(Completion::failed(
            Status::Off.into(),
            "original error".into(),
        ))
        .unwrap();
        for _ in 0..3 {
            gui.start(Request::AUTO_REFRESH).unwrap();
        }
        assert_eq!(gui.poll().as_deref(), Some("original error"));
        assert!(gui.busy() && gui.needs_poll());
        assert!(gui.deferred.is_none());
        let deadline = Instant::now() + Duration::from_secs(5);
        while gui.needs_poll() {
            assert!(Instant::now() < deadline);
            assert!(gui.poll().is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!service.busy());
        assert!(service.cached().is_some());
    }

    #[test]
    fn startup_refresh_waits_for_other_client_and_keeps_its_reservation() {
        let service = Service::default();
        let mut gui = Controller::new(service.clone());
        let (_tx, other) = service.pending_for_test(false);
        gui.start(Request::AUTO_REFRESH).unwrap();
        gui.start(Request::Refresh { report_error: true }).unwrap();
        gui.start(Request::AUTO_REFRESH).unwrap();
        assert!(gui.poll().is_none());
        assert!(gui.pending.is_none());
        assert!(gui.busy() && gui.needs_poll());
        drop(other);
        assert!(service.busy());
        assert!(service.reserve().is_err());
        assert!(gui.poll().is_none());
        assert!(gui.pending.as_ref().unwrap().report_error);
    }

    #[test]
    fn startup_dropping_settings_does_not_cancel_a_confirmed_worker() {
        let service = Service::default();
        let mut gui = Controller::new(service.clone());
        let (_tx, read) = service.pending_for_test(false);
        gui.pending = Some(read);
        let (release, wait) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        gui.confirmation()
            .dispatch(
                move |s| {
                    wait.recv().unwrap();
                    let result = s.finish(
                        Ok((
                            Status::OtherLocation.into(),
                            Status::DisabledByWindows.into(),
                        )),
                        None,
                        true,
                        || unreachable!(),
                    );
                    done.send(()).unwrap();
                    result
                },
                || Ok(()),
            )
            .unwrap();
        drop(gui);
        assert!(service.busy());
        assert!(service.reserve().is_err());
        release.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(service.state().status, Status::DisabledByWindows);
    }

    #[test]
    fn startup_confirmation_survives_owner_closing_before_submission() {
        let service = Service::default();
        let gui = Controller::new(service.clone());
        let confirmation = gui.confirmation();
        drop(gui);
        let (done, finished) = mpsc::channel();
        confirmation
            .dispatch(
                move |s| {
                    let result = s.finish(
                        Ok((Status::OtherLocation.into(), Status::Enabled.into())),
                        None,
                        true,
                        || unreachable!(),
                    );
                    done.send(()).unwrap();
                    result
                },
                || panic!("must not access a destroyed window"),
            )
            .unwrap();
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(service.state().status, Status::Enabled);
    }

    #[test]
    fn startup_confirmation_starts_even_if_the_window_cannot_watch_it() {
        let service = Service::default();
        let gui = Controller::new(service.clone());
        let (done, finished) = mpsc::channel();
        let result = gui.confirmation().dispatch(
            move |s| {
                let result = s.finish(
                    Ok((Status::OtherLocation.into(), Status::Enabled.into())),
                    None,
                    true,
                    || unreachable!(),
                );
                done.send(()).unwrap();
                result
            },
            || Err("timer unavailable".into()),
        );
        assert_eq!(result.unwrap_err(), "timer unavailable");
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!gui.needs_poll());
        assert_eq!(service.state().status, Status::Enabled);
    }

    #[test]
    fn startup_interrupted_gui_write_rechecks_once_without_replaying_it() {
        let service = Service::default();
        service.observe_for_test(Status::Enabled);
        let mut gui = Controller::new(service.clone());
        let (tx, op) = service.pending_for_test(true);
        gui.pending = Some(op);
        drop(tx);
        assert!(gui.poll().unwrap().contains("disconnected"));
        assert!(gui.needs_poll());
        assert!(!gui.pending.as_ref().unwrap().report_error);
        let deadline = Instant::now() + Duration::from_secs(5);
        while gui.needs_poll() {
            assert!(Instant::now() < deadline);
            assert!(gui.poll().is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!service.busy());
    }

    #[test]
    fn startup_interruption_uses_the_already_queued_manual_refresh() {
        let service = Service::default();
        let mut gui = Controller::new(service.clone());
        let (tx, op) = service.pending_for_test(true);
        gui.pending = Some(op);
        gui.start(Request::Refresh { report_error: true }).unwrap();
        gui.start(Request::AUTO_REFRESH).unwrap();
        drop(tx);
        assert!(gui.poll().unwrap().contains("disconnected"));
        assert!(gui.deferred.is_none());
        assert!(gui.pending.as_ref().unwrap().report_error);
        assert!(gui.busy());
    }

    #[test]
    fn startup_poll_keeps_the_rechecked_state_when_a_change_fails() {
        let service = Service::default();
        service.publish(Status::OtherLocation.into(), None);
        let mut controller = Controller::new(service.clone());
        let (sender, receiver) = service.pending_for_test(true);
        controller.pending = Some(receiver);
        sender
            .send(service.finish(
                Err(ChangeError::Failed("registration changed".into())),
                Some(true),
                true,
                || Ok((Status::Off.into(), Status::Off.into())),
            ))
            .unwrap();
        assert_eq!(controller.poll().as_deref(), Some("registration changed"));
        assert!(!controller.busy());
        assert_eq!(controller.state().status, Status::Off);
        assert!(controller.state().editable());
        assert_eq!(service.cached(), Some((Status::Off.into(), None)));
    }

    #[test]
    fn startup_readback_distinguishes_registration_from_effective_enablement() {
        use Status::*;
        for (after, requested, success) in [
            (Enabled, true, true),
            (EnabledByPolicy, true, true),
            (Off, false, true),
            (DisabledByWindows, true, false),
            (DisabledByWindows, false, false),
            (DisabledByUser, true, false),
            (DisabledByPolicy, true, false),
            (Off, true, false),
            (Enabled, false, false),
            (Unknown, false, false),
        ] {
            let result = Completion::checked(Off.into(), after.into(), Some(requested));
            assert_eq!(
                result.error.is_none(),
                success,
                "{after:?}, requested={requested}"
            );
            assert_eq!(result.state.status, after);
        }
        let transfer = Completion::checked(OtherLocation.into(), DisabledByWindows.into(), None);
        assert_eq!(transfer.commit, Commit::Changed);
        assert!(transfer.error.is_none());
    }

    #[test]
    fn delayed_startup_poll_neither_extends_cache_nor_rolls_back_another_client() {
        let service = Service::default();
        let mut controller = Controller::new(service.clone());
        let (sender, receiver) = service.pending_for_test(false);
        controller.pending = Some(receiver);
        let off = Status::Off.into();
        sender
            .send(service.finish(Ok((off, off)), None, false, || unreachable!()))
            .unwrap();
        service.0.lock().unwrap().observed.as_mut().unwrap().checked -= Service::TTL;
        assert!(service.cached().is_none());
        controller.poll();
        assert!(!controller.busy());
        assert!(service.cached().is_none());

        let (sender, receiver) = service.pending_for_test(false);
        controller.pending = Some(receiver);
        sender
            .send(service.finish(Ok((off, off)), None, false, || unreachable!()))
            .unwrap();
        service.publish(Status::Enabled.into(), None);
        controller.poll();
        assert_eq!(controller.state().status, Status::Enabled);
    }
}
