//! One path-preview worker per UI thread, with only the newest waiting job retained.
use super::{super::window, Wake};
use std::{
    cell::RefCell,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Queue {
    pending: Option<Job>,
    running: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

#[derive(Default)]
struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    fn submit(&self, job: Job, idle: Duration) -> Result<(), String> {
        let mut queue = self.shared.queue.lock().unwrap();
        if queue.running {
            queue.pending = Some(job);
            self.shared.ready.notify_one();
            return Ok(());
        }
        let shared = self.shared.clone();
        std::thread::Builder::new()
            .name("file-preview".into())
            .spawn(move || {
                loop {
                    let (mut queue, _) = shared.ready
                        .wait_timeout_while(shared.queue.lock().unwrap(), idle, |q| {
                            !q.closed && q.pending.is_none()
                        })
                        .unwrap();
                    // Retire under the same lock as submit so a racing job always has a worker.
                    let Some(job) = queue.pending.take() else {
                        queue.running = false;
                        return;
                    };
                    drop(queue);
                    job();
                }
            })
            .map_err(|error| error.to_string())?;
        queue.running = true;
        queue.pending = Some(job);
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut queue = self.shared.queue.lock().unwrap();
        queue.closed = true;
        queue.pending = None;
        self.shared.ready.notify_one();
    }
}

struct Request {
    owner: isize,
    window: window::MenuOwner,
    cancelled: Arc<AtomicBool>,
    errors: mpsc::Receiver<String>,
}

impl Drop for Request {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

thread_local! {
    static WORKER: RefCell<Worker> = RefCell::default();
    static CURRENT: RefCell<Option<Request>> = const { RefCell::new(None) };
    static NOTIFY: RefCell<Wake> = RefCell::default();
}

pub(in crate::pane) fn bind(wake: Wake) {
    NOTIFY.with_borrow_mut(|notify| *notify = wake);
}

pub(in crate::pane) fn shutdown() {
    cancel();
    WORKER.with_borrow_mut(|worker| *worker = Worker::default());
    NOTIFY.with_borrow_mut(|notify| *notify = Wake::default());
}

pub(super) fn cancel() {
    CURRENT.with_borrow_mut(|slot| slot.take());
}

pub(in crate::pane) fn owner_closed(owner: isize) {
    CURRENT.with_borrow_mut(|slot| {
        if slot.as_ref().is_some_and(|request| request.owner == owner) {
            slot.take();
        }
    });
}

pub(in crate::pane) fn report_error() {
    let failure = CURRENT.with_borrow(|slot| {
        let request = slot.as_ref()?;
        let error = request.errors.try_recv().ok()?;
        Some((
            request.owner,
            request.window.is_current(),
            request.cancelled.clone(),
            error,
        ))
    });
    if let Some((owner, true, cancelled, error)) = failure {
        window::defer_action(move || {
            if !cancelled.load(Ordering::Acquire) {
                window::error_for(owner as _, &error);
            }
        });
    }
}

pub(super) fn start(
    owner: isize,
    work: impl FnOnce(&AtomicBool) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let (sender, errors) = mpsc::channel();
    let request = Request {
        owner,
        window: window::MenuOwner::capture(owner as _),
        cancelled: cancelled.clone(),
        errors,
    };
    let wake = NOTIFY.with_borrow(Clone::clone);
    let job = Box::new(move || {
        if cancelled.load(Ordering::Acquire) {
            return;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&cancelled)))
            .unwrap_or_else(|_| Err(crate::i18n::text("ui-preview-canceled").into()));
        // Success needs no UI work. A superseded request loses its receiver.
        if let Err(error) = result
            && sender.send(error).is_ok()
        {
            wake.notify();
        }
    });
    cancel();
    WORKER.with_borrow(|worker| worker.submit(job, Duration::from_secs(60)))?;
    CURRENT.with_borrow_mut(|slot| *slot = Some(request));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    #[test]
    fn idle_exit_and_resubmission_never_lose_the_next_preview() {
        let worker = Worker::default();
        let (send, ran) = mpsc::channel();
        let submit = || {
            let send = send.clone();
            worker.submit(Box::new(move || send.send(thread::current().id()).unwrap()), Duration::ZERO).unwrap();
            ran.recv_timeout(Duration::from_secs(3)).unwrap()
        };
        let first = submit();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while worker.shared.queue.lock().unwrap().running {
            assert!(std::time::Instant::now() < deadline);
            thread::yield_now();
        }
        assert_ne!(first, submit());
        // Resubmit immediately while the previous job is returning or retiring.
        for _ in 0..20 {
            submit();
        }
    }

    #[test]
    fn rapid_switches_cancel_old_work_keep_only_latest_and_reuse_thread() {
        let (started, first) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (ran, second) = mpsc::channel();
        start(0, move |cancelled| {
            started.send(thread::current().id()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            ran.send(cancelled.load(Ordering::Acquire)).unwrap();
            Err("obsolete error".into())
        })
        .unwrap();
        let first_id = first.recv_timeout(Duration::from_secs(3)).unwrap();
        let (done, received) = mpsc::channel();
        for i in 0..30 {
            let done = done.clone();
            start(0, move |cancelled| {
                done.send((i, thread::current().id(), cancelled.load(Ordering::Acquire)))
                    .unwrap();
                Ok(())
            })
            .unwrap();
        }
        release.send(()).unwrap();
        assert!(second.recv_timeout(Duration::from_secs(3)).unwrap());
        assert_eq!(
            received.recv_timeout(Duration::from_secs(3)).unwrap(),
            (29, first_id, false)
        );
        assert!(CURRENT.with_borrow(|slot| slot.as_ref().unwrap().errors.try_recv().is_err()));
        shutdown();
    }

    #[test]
    fn only_the_owning_panel_or_provider_change_cancels_a_request() {
        let (started, first) = mpsc::channel();
        start(0, move |_| {
            started.send(()).unwrap();
            Ok(())
        })
        .unwrap();
        first.recv_timeout(Duration::from_secs(3)).unwrap();
        let cancelled = CURRENT.with_borrow(|slot| slot.as_ref().unwrap().cancelled.clone());
        owner_closed(1);
        assert!(!cancelled.load(Ordering::Acquire));
        owner_closed(0);
        assert!(cancelled.load(Ordering::Acquire));
        start(0, |_| Ok(())).unwrap();
        let next = CURRENT.with_borrow(|slot| slot.as_ref().unwrap().cancelled.clone());
        super::super::apply(super::super::Settings {
            provider: super::super::Provider::QuickLook,
            enabled: true,
            ..Default::default()
        });
        assert!(next.load(Ordering::Acquire));
        shutdown();
    }
}
