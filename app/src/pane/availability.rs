//! Keyed background detection for settings pages.
use super::wake::Wake;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc,
    time::{Duration, Instant},
};

type Detection = Box<dyn FnOnce() + Send>;

struct Pending<K, V> {
    key: K,
    revision: u64,
    result: mpsc::Receiver<V>,
    wake: Wake,
}

pub(super) struct Probe<K, V> {
    worker: Option<mpsc::Sender<Detection>>,
    pending: Option<Pending<K, V>>,
    previous: Option<(K, Instant)>,
    result: Option<(K, V)>,
    revision: u64,
}

impl<K, V> Default for Probe<K, V> {
    fn default() -> Self {
        Self {
            worker: None,
            pending: None,
            previous: None,
            result: None,
            revision: 0,
        }
    }
}

impl<K, V> Probe<K, V>
where
    K: Clone + Eq + Send + 'static,
    V: PartialEq + Send + 'static,
{
    #[cfg(test)]
    pub(super) fn has_worker(&self) -> bool {
        self.worker.is_some()
    }

    pub(super) fn stop_worker(&mut self) {
        // A running detection may finish, but the UI never waits for it.
        self.worker = None;
        self.pending = None;
        self.previous = None;
    }

    pub(super) fn refresh(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.previous = None;
    }

    pub(super) fn result(&self, key: &K) -> Option<&V> {
        self.result
            .as_ref()
            .filter(|(stored, _)| stored == key)
            .map(|(_, value)| value)
    }

    pub(super) fn next_poll_in(&self, interval: Duration) -> Option<Duration> {
        if self.pending.is_some() {
            return None;
        }
        self.previous
            .as_ref()
            .map(|(_, at)| interval.saturating_sub(at.elapsed()))
    }

    pub(super) fn poll(
        &mut self,
        key: K,
        interval: Duration,
        wake: &Wake,
        detect: impl FnOnce(K, &dyn Fn(V)) -> V + Send + 'static,
    ) -> bool {
        let mut changed = false;
        // A closed settings window can leave work in flight. A new window
        // must not wait for a completion posted to the old window's queue.
        if self.pending.as_ref().is_some_and(|pending| !pending.wake.same_queue(wake)) {
            self.pending = None;
        }
        if let Some(pending) = &self.pending {
            let current = pending.key == key && pending.revision == self.revision;
            // READY messages coalesce. Drain both the status and the optional
            // version update before deciding whether the worker has finished.
            loop {
                match pending.result.try_recv() {
                    Ok(value) if current => {
                        changed |= self.result(&key) != Some(&value);
                        self.result = Some((key.clone(), value));
                    }
                    Ok(_) => {}
                    Err(mpsc::TryRecvError::Empty) => return changed,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
            }
            if current {
                self.previous = Some((key.clone(), Instant::now()));
            }
            self.pending = None;
        }
        if self.previous.as_ref().is_none_or(|(previous, at)| {
            *previous != key || at.elapsed() >= interval
        }) {
            let (sender, result) = mpsc::channel();
            let input = key.clone();
            let worker_wake = wake.clone();
            if self.submit(Box::new(move || {
                // Close the channel before posting READY even if detection panics.
                let _finished = worker_wake.on_drop();
                let result_sender = sender;
                let publish = |value| {
                    if result_sender.send(value).is_ok() {
                        worker_wake.notify();
                    }
                };
                let _ = result_sender.send(detect(input, &publish));
            })) {
                self.pending = Some(Pending {
                    key,
                    revision: self.revision,
                    result,
                    wake: wake.clone(),
                });
            } else {
                self.previous = Some((key, Instant::now()));
            }
        }
        changed
    }

    fn submit(&mut self, detect: Detection) -> bool {
        if self.worker.is_none() {
            let (send, jobs) = mpsc::channel::<Detection>();
            if std::thread::Builder::new()
                .name("program-discovery".into())
                .spawn(move || {
                    for job in jobs {
                        // Preserve the worker when a detection drops its result
                        // channel during a panic, without hiding the failure.
                        if catch_unwind(AssertUnwindSafe(job)).is_err() {
                            luciddesk_diagnostics::emit!(
                                luciddesk_diagnostics::Level::Error,
                                "pane.availability",
                                "program discovery worker panicked"
                            );
                        }
                    }
                })
                .is_err()
            {
                return false;
            }
            self.worker = Some(send);
        }
        let submitted = self
            .worker
            .as_ref()
            .is_some_and(|send| send.send(detect).is_ok());
        if !submitted {
            self.stop_worker();
        }
        submitted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_notifies_after_the_result_can_be_drained() {
        use crate::pane::wake::READY;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        let window = windows_window::Window::new("Program discovery wake test")
            .style(WS_POPUP)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create()
            .unwrap();
        let hwnd = window.hwnd();
        let wake = Wake::default();
        let take_wake = || unsafe {
            let mut message = MSG::default();
            PeekMessageW(&raw mut message, hwnd, READY, READY, PM_REMOVE) != 0
        };
        wake.bind(hwnd as isize);
        assert!(take_wake());
        wake.received();
        let mut probe = Probe::default();
        let interval = Duration::from_secs(10);

        for fail in [false, true] {
            probe.refresh();
            assert!(!probe.poll((), interval, &wake, move |_, _| {
                assert!(!fail, "injected discovery failure");
                true
            }));
            assert_eq!(probe.next_poll_in(interval), None);
            let deadline = Instant::now() + Duration::from_secs(2);
            while !take_wake() {
                assert!(Instant::now() < deadline, "worker did not post READY");
                std::thread::sleep(Duration::from_millis(5));
            }
            wake.received();
            assert_eq!(probe.poll((), interval, &wake, |_, _| unreachable!()), !fail);
            assert_eq!(probe.result(&()), Some(&true));
            assert!(probe.next_poll_in(interval).is_some_and(|delay| !delay.is_zero()));
        }
        wake.unbind();
    }

    fn worker_for(
        probe: &mut Probe<&'static str, std::thread::ThreadId>,
        key: &'static str,
        wake: &Wake,
    ) -> std::thread::ThreadId {
        probe.poll(key, Duration::MAX, wake, |_, _| std::thread::current().id());
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(id) = probe.result(&key) {
                return *id;
            }
            assert!(Instant::now() < deadline, "probe did not finish");
            std::thread::sleep(Duration::from_millis(5));
            probe.poll(key, Duration::MAX, wake, |_, _| std::thread::current().id());
        }
    }

    #[test]
    fn repeated_detections_reuse_the_worker_until_it_is_stopped() {
        let wake = Wake::default();
        let mut probe = Probe::default();
        let first = worker_for(&mut probe, "first", &wake);
        assert_eq!(worker_for(&mut probe, "second", &wake), first);
        probe.stop_worker();
        assert_eq!(probe.result(&"second"), Some(&first));
        assert_ne!(worker_for(&mut probe, "third", &wake), first);
    }

    #[test]
    fn a_probe_runs_on_refresh_or_a_new_key_even_before_its_interval() {
        let wake = Wake::default();
        let mut probe = Probe::default();
        let first = worker_for(&mut probe, "auto", &wake);
        let old = Instant::now()
            .checked_sub(Duration::from_secs(120))
            .unwrap_or_else(Instant::now);
        probe.previous = Some(("auto", old));

        assert!(!probe.poll("auto", Duration::MAX, &wake, |_, _| panic!("probe repeated before its interval")));
        assert!(probe.pending.is_none());

        probe.refresh();
        assert!(!probe.poll("auto", Duration::MAX, &wake, |_, _| std::thread::current().id()));
        assert!(probe.pending.is_some());
        assert_eq!(worker_for(&mut probe, "manual", &wake), first);
    }

    #[test]
    fn one_probe_finishes_while_another_is_blocked() {
        let mut blocked_probe = Probe::default();
        let mut status = Probe::default();
        let (started, active) = mpsc::channel();
        let (release, blocked) = mpsc::channel::<()>();

        blocked_probe.poll((), Duration::MAX, &Wake::default(), move |_, _| {
            let _ = started.send(());
            blocked.recv_timeout(Duration::from_secs(5)).is_ok()
        });
        active.recv_timeout(Duration::from_secs(2)).unwrap();

        worker_for(&mut status, "running", &Wake::default());
        blocked_probe.stop_worker();
        release.send(()).unwrap();
    }

    #[test]
    fn running_status_arrives_while_version_is_blocked() {
        let mut probe = Probe::default();
        let wake = Wake::default();
        let (started, published) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let timeout = Duration::from_secs(2);
        probe.poll((), Duration::MAX, &wake, move |_, publish| {
            publish("running");
            started.send(()).unwrap();
            wait.recv_timeout(timeout).unwrap();
            "running v1"
        });
        published.recv_timeout(timeout).unwrap();
        assert!(probe.poll((), Duration::MAX, &wake, |_, _| unreachable!()));
        assert_eq!(probe.result(&()), Some(&"running"));
        assert_eq!(probe.next_poll_in(Duration::MAX), None);
        release.send(()).unwrap();
        let deadline = Instant::now() + timeout;
        while probe.pending.is_some() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
            probe.poll((), Duration::MAX, &wake, |_, _| unreachable!());
        }
        assert_eq!(probe.result(&()), Some(&"running v1"));
    }

    #[test]
    fn forced_refresh_discards_an_in_progress_result_for_the_same_key() {
        let wake = Wake::default();
        let (send, result) = mpsc::channel();
        let mut probe = Probe {
            pending: Some(Pending {
                key: "auto",
                revision: 0,
                result,
                wake: wake.clone(),
            }),
            previous: Some(("auto", Instant::now())),
            ..Probe::default()
        };
        probe.refresh();
        let age = Duration::from_secs(60);
        assert!(!probe.poll("auto", age, &wake, |_, _| "new"));
        assert_eq!(probe.pending.as_ref().unwrap().revision, 0);
        send.send("stale status").unwrap();
        send.send("stale version").unwrap();
        drop(send);
        assert!(!probe.poll("auto", age, &wake, |_, _| "new"));
        assert_eq!(probe.result(&"auto"), None);
        assert_eq!(probe.pending.as_ref().unwrap().revision, 1);
    }

    #[test]
    fn reopened_settings_does_not_wait_for_the_closed_windows_worker() {
        let old_wake = Wake::default();
        let new_wake = Wake::default();
        let (send, result) = mpsc::channel();
        let mut probe = Probe {
            pending: Some(Pending {
                key: "auto",
                revision: 0,
                result,
                wake: old_wake,
            }),
            ..Probe::default()
        };

        let next = worker_for(&mut probe, "auto", &new_wake);
        assert_eq!(probe.result(&"auto"), Some(&next));
        assert!(send.send(next).is_err(), "the old result channel should be discarded");
    }
}
