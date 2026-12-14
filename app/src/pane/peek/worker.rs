//! One path-preview worker per UI thread, with only the newest waiting job retained.
use super::{super::window, Wake};
use std::{
    cell::RefCell,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

type Job = Box<dyn FnOnce() + Send>;

struct Worker {
    pending: Arc<Mutex<Option<Job>>>,
    signal: mpsc::SyncSender<()>,
}

impl Worker {
    fn new() -> Result<Self, String> {
        let pending = Arc::new(Mutex::new(None::<Job>));
        let jobs = pending.clone();
        let (signal, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("file-preview".into())
            .spawn(move || {
                while receive.recv().is_ok() {
                    let job = jobs.lock().unwrap().take();
                    if let Some(job) = job {
                        job();
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { pending, signal })
    }

    fn submit(&self, job: Job) -> Result<(), String> {
        *self.pending.lock().unwrap() = Some(job);
        match self.signal.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => {
                Err(crate::i18n::text("ui-preview-canceled").into())
            }
        }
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
    static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) };
    static CURRENT: RefCell<Option<Request>> = const { RefCell::new(None) };
    static NOTIFY: RefCell<Wake> = RefCell::default();
}

pub(in crate::pane) fn bind(wake: Wake) {
    NOTIFY.with_borrow_mut(|notify| *notify = wake);
}

pub(in crate::pane) fn shutdown() {
    cancel();
    WORKER.with_borrow_mut(|worker| worker.take());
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
    WORKER.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Some(Worker::new()?);
        }
        if let Err(error) = slot.as_ref().unwrap().submit(job) {
            *slot = None;
            return Err(error);
        }
        CURRENT.with_borrow_mut(|slot| *slot = Some(request));
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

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
