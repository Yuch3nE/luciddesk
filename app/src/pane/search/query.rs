//! Debouncing, request cancellation, worker lifetime and index notifications.
use super::*;

pub(super) struct Request {
    pub(super) generation: u64,
    pub(super) query: String,
    pub(super) offset: u32,
    pub(super) limit: u32,
    pub(super) cancel: everything::Cancellation,
}
pub(super) enum Response {
    Page(u64, everything::Cancellation, Result<Page, String>),
    Refresh(u64, everything::Cancellation),
}

pub(super) fn run_queries(
    requests: mpsc::Receiver<Request>,
    responses: mpsc::SyncSender<Response>,
    ready: crate::pane::wake::Wake,
    mut query: impl FnMut(&Request) -> Result<everything::Query, String>,
) {
    while let Ok(mut request) = requests.recv() {
        for next in requests.try_iter() {
            request = next;
        }
        if request.cancel.is_cancelled() {
            continue;
        }
        let result = query(&request);
        if request.cancel.is_cancelled() {
            continue;
        }
        let (result, monitor) = match result {
            Ok(everything::Query::Results(page, monitor)) => (Ok(page), monitor),
            Ok(everything::Query::Reload) => {
                if responses.send(Response::Refresh(request.generation, request.cancel)).is_err() {
                    break;
                }
                ready.notify();
                continue;
            }
            Err(error) => (Err(error), None),
        };
        if responses.send(Response::Page(request.generation, request.cancel.clone(), result)).is_err() {
            break;
        }
        ready.notify();
        // The UI cancels this wait before enqueueing any newer request,
        // including a continuation of the same generation.
        if let Some(monitor) = monitor
            && monitor.changed(&request.cancel)
            && !request.cancel.is_cancelled()
        {
            if responses.send(Response::Refresh(request.generation, request.cancel)).is_err() {
                break;
            }
            ready.notify();
        }
    }
}

pub(super) struct QueryWorker {
    pub(super) sender: mpsc::Sender<Request>,
    pub(super) receiver: mpsc::Receiver<Response>,
}

impl QueryWorker {
    fn start(ready: crate::pane::wake::Wake) -> std::io::Result<Self> {
        let (sender, requests) = mpsc::channel();
        // Keep at most one completed page queued while a Shell menu blocks the UI.
        let (responses, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("everything-query".into()).spawn(move || {
            // Normal retirement needs no redraw. On panic, wake the UI
            // after run_queries has disconnected the response channel.
            let _exit = std::mem::DropGuard::new(ready.clone(), |wake| {
                if std::thread::panicking() {
                    wake.notify();
                }
            });
            let mut client = everything::Client::default();
            run_queries(requests, responses, ready, |request| {
                client.query(&request.query, request.offset, request.limit, &request.cancel)
            });
        })?;
        Ok(Self { sender, receiver })
    }
}

impl Search {
    pub(super) fn change(&mut self, value: String) {
        self.menu_selection = None;
        self.cancel_query();
        self.wake.notify();
        self.generation += 1;
        self.snapshot_id.clear();
        self.preserve_selection = value.trim() == self.query;
        self.query = value.trim().into();
        if !self.preserve_selection || self.query.is_empty() {
            self.selection_mut().clear();
            self.focused = None;
            self.anchor = None;
            self.scroll = 0;
        }
        if self.query.is_empty() {
            self.entries = Vec::new();
            self.total = 0;
        }
        self.hovered = None;
        self.failed = false;
        self.replacing = !self.query.is_empty();
        self.busy = !self.query.is_empty();
        self.status = self.busy.then(|| crate::i18n::text("ui-searching").into());
        // One timer covers input, silent refresh and idle retirement.
        // Never retire a nonempty query: IPC3 may be watching it for changes.
        self.due = if self.busy {
            Some(Instant::now() + QUERY_DELAY)
        } else {
            self.worker.as_ref().map(|_| Instant::now() + Duration::from_secs(60))
        };
    }
    pub(super) fn cancel_query(&mut self) {
        self.check_total = None;
        if let Some(cancel) = self.active_query.take() {
            cancel.cancel();
        }
    }
    pub(super) fn request(&mut self, offset: u32) {
        // Foreground work supersedes even a refresh still in its debounce period.
        self.due = None;
        self.busy = true;
        // Everything executes a fresh query per page. Overlap the last row
        // so a shifted boundary cannot silently duplicate or skip that row.
        let (offset, limit) = if offset > 0 {
            (offset - 1, everything::PAGE_SIZE + 1)
        } else if self.preserve_selection {
            (0, self.refresh_limit(0))
        } else {
            (0, everything::PAGE_SIZE)
        };
        self.send_request(offset, limit);
    }
    fn refresh_limit(&self, offset: u32) -> u32 {
        let remaining = self.entries.len() as u32 - offset;
        remaining.clamp(everything::PAGE_SIZE, everything::MAX_REFRESH_RESULTS)
    }
    pub(super) fn check_results(&mut self, offset: u32, total: u32) {
        self.send_request(offset, self.refresh_limit(offset));
        if self.active_query.is_some() {
            self.check_total = Some(total);
        }
    }
    fn send_request(&mut self, offset: u32, limit: u32) {
        self.cancel_query();
        let cancel = match everything::Cancellation::new() {
            Ok(cancel) => cancel,
            Err(error) => {
                self.accept(self.generation, Err(error.to_string()));
                return;
            }
        };
        let worker = match &mut self.worker {
            Some(worker) => worker,
            None => match QueryWorker::start(self.wake.clone()) {
                Ok(worker) => self.worker.insert(worker),
                Err(error) => {
                    self.accept(self.generation, Err(error.to_string()));
                    return;
                }
            },
        };
        if worker
            .sender
            .send(Request {
                generation: self.generation,
                query: self.query.clone(),
                offset,
                limit,
                cancel: cancel.clone(),
            })
            .is_err()
        {
            self.worker = None;
            self.accept(
                self.generation,
                Err(crate::i18n::text("ui-search-thread-stopped-reopen-the-panel").into()),
            );
        } else {
            self.active_query = Some(cancel);
        }
    }
    pub(super) fn tick(&mut self) -> bool {
        let mut changed = false;
        if self.due.is_some_and(|t| Instant::now() >= t) {
            self.due = None;
            if self.query.is_empty() {
                self.worker = None;
                return false;
            }
            if self.busy {
                self.request(0);
                changed = true;
            } else {
                self.check_results(0, self.total);
            }
        }
        while let Some(worker) = &self.worker {
            match worker.receiver.try_recv() {
                Ok(Response::Page(generation, cancel, result)) => {
                    // Pagination can supersede a queued check in the same generation.
                    if !cancel.is_cancelled() {
                        changed |= self.accept(generation, result);
                    }
                }
                Ok(Response::Refresh(generation, cancel)) => {
                    if generation == self.generation && !cancel.is_cancelled() && !self.query.is_empty() {
                        if self.busy {
                            // A provider switch during pagination requires a full reload.
                            self.change(self.query.clone());
                            changed = true;
                        } else {
                            self.due = Some(Instant::now() + QUERY_DELAY);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    if self.busy {
                        self.due = None;
                        changed |= self.accept(
                            self.generation,
                            Err(crate::i18n::text("ui-search-thread-stopped-reopen-the-panel").into()),
                        );
                    }
                    break;
                }
            }
        }
        changed
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel_query();
    }
}
