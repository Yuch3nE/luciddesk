//! One reusable STA per pane UI thread. The worker is checked out while the
//! UI owns a pending request, so a nested menu cannot wait on its own reply.
use super::{Exchange, Request, event, host, wait};
use crate::pane::interface_flags::COMPACT_MENU;
use luciddesk_shell::ModernMenuSession;
use std::{
    cell::Cell,
    os::windows::io::{AsRawHandle, OwnedHandle, RawHandle},
    sync::{Arc, Mutex, Weak, atomic::Ordering},
    time::Duration,
};
use windows_sys::Win32::System::Threading::SetEvent;

const IDLE: Duration = Duration::from_secs(5);
// Classic users may take time to find their first item. Neither warm-up
// holds a user selection. Once used, both return to the normal idle limit.
const CLASSIC_FIRST_USE: Duration = Duration::from_secs(45);
const COMPACT_FIRST_USE: Duration = Duration::from_secs(15);

thread_local! {
    // The owner retains no thread or event handles after the worker expires.
    static CACHED: Cell<Weak<Worker>> = const { Cell::new(Weak::new()) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Warmup {
    Compact,
    Classic,
    Catalog,
}

enum Start {
    Warm(Warmup),
    Open(Request),
}

enum Slot {
    Warming,
    Idle,
    Pending(Request),
    Stopped,
}

pub(super) struct Worker {
    wake: OwnedHandle,
    slot: Mutex<Slot>,
}

pub(in crate::pane) fn prewarm_host() {
    let mode = if COMPACT_MENU.get() {
        Warmup::Compact
    } else {
        Warmup::Classic
    };
    prewarm(mode);
}

pub(in crate::pane::shell_menu) fn has_worker() -> bool {
    let current = CACHED.take();
    let active = current.strong_count() != 0;
    CACHED.set(current);
    active
}

pub(in crate::pane::shell_menu) fn prewarm_catalog() {
    prewarm(Warmup::Catalog);
}

fn prewarm(mode: Warmup) {
    if !has_worker()
        && let Ok(worker) = Worker::start(Start::Warm(mode))
    {
        CACHED.set(worker);
    }
}

impl Worker {
    pub(super) fn is_warming(&self) -> bool {
        self.slot
            .lock()
            .is_ok_and(|slot| matches!(*slot, Slot::Warming))
    }

    pub(super) fn wake_handle(&self) -> RawHandle {
        self.wake.as_raw_handle()
    }

    // Clone the exchange before pumping messages. The slot must stay unlocked
    // so another gesture can cancel or supersede this request.
    pub(super) fn pending_exchange(&self) -> Option<Arc<Exchange>> {
        match &*self.slot.lock().ok()? {
            Slot::Pending(request) => Some(Arc::clone(&request.exchange)),
            _ => None,
        }
    }

    pub(super) fn release(worker: Weak<Self>) {
        let _ = CACHED.try_with(|cache| cache.set(worker));
    }

    pub(super) fn submit(request: Request) -> Result<Weak<Self>, String> {
        if let Some(worker) = CACHED.take().upgrade()
            && let Ok(mut slot) = worker.slot.lock()
        {
            if matches!(*slot, Slot::Warming)
                && !request
                    .exchange
                    .kind
                    .benefits_from_warmup(&request.selected)
            {
                // A local compact menu, background or batch does not need the
                // classic handlers. Preserve its independent fast path.
                *slot = Slot::Stopped;
                unsafe { SetEvent(worker.wake.as_raw_handle()) };
            }
            if matches!(*slot, Slot::Idle | Slot::Warming)
                || matches!(&*slot, Slot::Pending(old) if old.exchange.cancelled.load(Ordering::Acquire))
            {
                *slot = Slot::Pending(request);
                if unsafe { SetEvent(worker.wake.as_raw_handle()) } == 0 {
                    *slot = Slot::Stopped;
                    return Err(std::io::Error::last_os_error().to_string());
                }
                return Ok(Arc::downgrade(&worker));
            }
        }
        Self::start(Start::Open(request))
    }

    fn start(first: Start) -> Result<Weak<Self>, String> {
        let worker = Arc::new(Self {
            wake: event()?,
            slot: Mutex::new(if matches!(first, Start::Open(_)) {
                Slot::Idle
            } else {
                Slot::Warming
            }),
        });
        let cached = Arc::downgrade(&worker);
        std::thread::Builder::new()
            .name("menu-shell".into())
            .spawn(move || worker.serve(first))
            .map_err(|e| e.to_string())?;
        Ok(cached)
    }

    fn serve(&self, first: Start) {
        let _sta = match luciddesk_shell::ShellApartment::initialize_sta() {
            Ok(sta) => sta,
            Err(error) => {
                if let Start::Open(request) = first {
                    request.finish(Err(error.to_string()));
                }
                return;
            }
        };
        let mut host = host::Cache::default();
        let mut request = match first {
            Start::Open(request) => request,
            Start::Warm(mode) => {
                let warmed = host.prewarm(self, mode);
                let pending = {
                    let Ok(mut slot) = self.slot.lock() else {
                        return;
                    };
                    // A wake consumed during warm-up must not leave a real click
                    // sleeping until the idle timeout. Check for it under the same lock.
                    match std::mem::replace(&mut *slot, Slot::Idle) {
                        Slot::Pending(request) => Some(request),
                        Slot::Warming if warmed => None,
                        _ => {
                            // A failed warm-up must not advertise an idle worker
                            // and suppress a later hover hint.
                            *slot = Slot::Stopped;
                            return;
                        }
                    }
                };
                let idle = match mode {
                    Warmup::Classic | Warmup::Catalog => CLASSIC_FIRST_USE,
                    Warmup::Compact => COMPACT_FIRST_USE,
                };
                let Some(request) = pending.or_else(|| self.next(idle)) else {
                    return;
                };
                request
            }
        };
        let mut session = ModernMenuSession::default();
        loop {
            // Drop all selection-specific COM objects and the result view before idling.
            let result = request.execute(&mut session, &mut host);
            request.finish(result);
            let Some(next) = self.next(IDLE) else { return };
            request = next;
        }
    }

    fn next(&self, idle: Duration) -> Option<Request> {
        loop {
            let wake = wait(&[self.wake.as_raw_handle()], Some(idle));
            // Check the slot and retire under the same lock as submit. If a
            // publisher wins at the timeout boundary its request still runs.
            let mut slot = self.slot.lock().ok()?;
            match std::mem::replace(&mut *slot, Slot::Stopped) {
                Slot::Pending(next) => {
                    *slot = Slot::Idle;
                    return Some(next);
                }
                Slot::Idle if matches!(wake, Ok(0)) => {
                    // A signal racing the previous timeout can remain set.
                    *slot = Slot::Idle;
                }
                _ => return None,
            }
        }
    }
}
