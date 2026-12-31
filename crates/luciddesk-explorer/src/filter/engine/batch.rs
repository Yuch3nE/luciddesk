//! Drive at most one membership slice per desktop message. No nested message
//! pump and no COM pointer leaves the view's apartment.
use super::*;

pub(super) enum Completion {
    Background,
    Request(u32),
    Update { begin: u32, ack: Option<u32> },
    Restore,
}

pub(super) struct Running {
    pub(super) batch: items::Batch,
    finish: Completion,
}

impl State {
    fn defer(&mut self, batch: items::Batch, finish: Completion) {
        // Only completed slices of this request may renew the client's
        // inactivity timeout. Neither a timer nor a paint is progress.
        if let Completion::Request(sequence)
        | Completion::Update {
            ack: Some(sequence),
            ..
        } = finish
        {
            unsafe {
                let tick = windows_sys::Win32::System::SystemInformation::GetTickCount();
                SetPropW(self.hwnd, BATCH_TICK, tick.max(1) as usize as _);
                SetPropW(self.hwnd, BATCH_SEQUENCE, sequence as usize as _);
            }
        }
        let waiting = batch.deadline(&self.membership).is_some();
        self.running = Some(Running { batch, finish });
        if waiting {
            self.arm_recovery();
            return;
        }
        // Posted messages outrank hardware input. If input is already waiting,
        // let the recovery timer resume us after the queue has drained.
        unsafe {
            if GetQueueStatus(QS_INPUT) >> 16 == 0
                && PostMessageW(self.hwnd, work_message(), 0, 0) != 0
            {
                return;
            }
        }
        self.arm_recovery();
    }

    pub(super) fn resume_batch(&mut self) {
        let Some(running) = self.running.take() else {
            return;
        };
        self.drive(running.finish, Some(running.batch), false);
    }

    pub(super) fn start_batch(&mut self, finish: Completion, validate: bool) -> bool {
        self.drive(finish, None, validate)
    }

    // A true return authorizes the current paint. While suspended, the gate
    // stays closed and a single invalidation is issued at completion.
    fn drive(
        &mut self,
        finish: Completion,
        pending: Option<items::Batch>,
        validate: bool,
    ) -> bool {
        let mut gate = MembershipRedraw::new(
            self.hwnd,
            &mut self.redraw_paused,
            self.phase != Phase::Active,
        );
        if pending.is_none() && !matches!(finish, Completion::Background) {
            self.return_paint = if matches!(finish, Completion::Request(_))
                && self.phase == Phase::Active && !*gate.paused
            {
                repaint::ReturnPaint::capture(self.hwnd, &self.folder, &self.membership)
            } else {
                None
            };
        }
        let goal = if self.phase == Phase::Preview {
            items::Goal::Preview
        } else {
            items::Goal::Filter
        };
        let result = (|| {
            if validate
                && self.phase == Phase::Active
                && !self.read_retry.pending()
                && self.membership.paint_is_clean(&self.folder)?
            {
                return Ok(None);
            }
            self.membership.run_slice(
                self.hwnd,
                &self.folder,
                &self.object_view,
                goal,
                pending,
                || gate.before_write(),
            )
        })();
        if result.is_err() || (!*gate.paused && !matches!(finish, Completion::Background)) {
            self.return_paint = None;
        }
        if let Ok(Some(batch)) = result {
            gate.retain = true;
            gate.before_write();
            drop(gate);
            self.defer(batch, finish);
            return false;
        }
        // Sorting can re-enumerate the folder and reintroduce hidden rows.
        // Keep the original damage plan across that background correction.
        if *gate.paused && self.return_paint.is_some() && repaint::fully_invalid(self.hwnd) {
            // Shell already scheduled a paint. Release the gate without
            // invalidating all child windows a second time.
            *gate.paused = false;
        }
        drop(gate);
        let error = self.apply_result(result.map(|_| ()));
        let notify = matches!(finish, Completion::Update { .. });
        let (ack, prop) = match finish {
            Completion::Background => (None, REQUEST_ERROR),
            Completion::Request(sequence) => (Some(sequence), REQUEST_ERROR),
            Completion::Update { begin, ack } => {
                unsafe {
                    SetPropW(self.hwnd, UPDATE_RELEASED, begin as usize as _);
                }
                (ack, UPDATE_ERROR)
            }
            Completion::Restore => unreachable!("restore is resumed by the recovery coordinator"),
        };
        if let Some(sequence) = ack {
            unsafe {
                if let Some(error) = &error {
                    SetPropW(self.hwnd, prop, error.code().0 as u32 as usize as _);
                }
                SetPropW(self.hwnd, ACK, sequence as usize as _);
                RemovePropW(self.hwnd, BATCH_SEQUENCE);
                RemovePropW(self.hwnd, BATCH_TICK);
                if notify {
                    PostMessageW(self.owner, WM_NULL, 0, 0);
                }
            }
        }
        if self.pending.is_some() || self.queued {
            self.queued = false;
            self.queue();
        }
        error.is_none()
    }

    pub(super) fn restore_members(&mut self) -> Option<std::result::Result<(), items::ApplyError>> {
        let pending = self.running.take().and_then(|work| match work.finish {
            Completion::Restore => Some(work.batch),
            // Owner loss or DETACH cancels future writes. Every issued removal
            // is already represented in the journal.
            _ => {
                self.membership.cancel_batch(&work.batch);
                None
            }
        });
        let mut gate = MembershipRedraw::new(self.hwnd, &mut self.redraw_paused, true);
        let result = self.membership.run_slice(
            self.hwnd,
            &self.folder,
            &self.object_view,
            items::Goal::Restore,
            pending,
            || gate.before_write(),
        );
        if let Ok(Some(batch)) = result {
            gate.retain = !matches!(batch, items::Batch::Check);
            if gate.retain {
                gate.before_write();
            }
            drop(gate);
            self.defer(batch, Completion::Restore);
            return None;
        }
        // Always release the read gate, including an empty detach.
        gate.retain = false;
        drop(gate);
        Some(result.map(|_| ()))
    }
}
