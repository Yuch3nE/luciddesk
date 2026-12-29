//! Reuse the supervisor's wakeups. Never force pages out of the working set.
use crate::pane::{PaneApp, folder, hybrid, image_pool, label, menu_idle, scaled_icons};
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Memory::{
    CreateMemoryResourceNotification, LowMemoryResourceNotification,
    QueryMemoryResourceNotification,
};

const INTERVAL: Duration = Duration::from_secs(30);

pub(super) struct Maintenance {
    next: Instant,
    low: Option<OwnedHandle>,
    under_pressure: bool,
}

impl Default for Maintenance {
    fn default() -> Self {
        Self {
            next: Instant::now() + INTERVAL,
            low: None,
            under_pressure: false,
        }
    }
}

pub(super) struct Check {
    pressure: bool,
    entered_pressure: bool,
}

impl Maintenance {
    pub(super) fn poll(&mut self, now: Instant) -> Option<Check> {
        if now < self.next {
            return None;
        }
        self.next = now + INTERVAL;
        if self.low.is_none() {
            let handle = unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) };
            if !handle.is_null() {
                self.low = Some(unsafe { OwnedHandle::from_raw_handle(handle) });
            }
        }
        let pressure = self.low.as_ref().is_some_and(|handle| {
            let mut signaled = 0;
            unsafe {
                QueryMemoryResourceNotification(handle.as_raw_handle(), &raw mut signaled) != 0
                    && signaled != 0
            }
        });
        let entered_pressure = pressure && !self.under_pressure;
        self.under_pressure = pressure;
        Some(Check {
            pressure,
            entered_pressure,
        })
    }
}

impl Check {
    pub(super) fn run(self, state: &Rc<RefCell<PaneApp>>, now: Instant) {
        let bytes = {
            let mut app = state.borrow_mut();
            if self.pressure {
                hybrid::discard_inactive_images(&mut app);
            }
            folder::trim_images(&app, now, self.pressure)
        };
        // Drop derived cache entries after removing their sources. DirectWrite
        // releases stay on the UI thread and outside the application borrow.
        let scaled = scaled_icons::trim(self.pressure);
        image_pool::prune(self.pressure);
        let layouts = label::trim(now, self.pressure);
        if self.entered_pressure || layouts >= 256 || bytes + scaled >= menu_idle::TRIM_BYTES {
            menu_idle::request_trim();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequent_wakes_do_not_repeat_checks_or_allocate_new_notifications() {
        let mut memory = Maintenance::default();
        let first = memory.next;
        assert!(
            memory
                .poll(first.checked_sub(Duration::from_millis(1)).unwrap())
                .is_none()
        );
        assert!(memory.low.is_none());
        assert!(memory.poll(first).is_some());
        let handle = memory.low.as_ref().map(AsRawHandle::as_raw_handle);
        assert!(memory.poll(first).is_none());
        assert!(memory.poll(first + INTERVAL).is_some());
        if handle.is_some() {
            assert_eq!(memory.low.as_ref().map(AsRawHandle::as_raw_handle), handle);
        }
    }

    #[test]
    fn maintenance_never_waits_for_a_busy_thumbnail_worker() {
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let cache = state.borrow().folder_images.clone();
        let _held = cache.lock().unwrap();
        Check {
            pressure: true,
            entered_pressure: false,
        }
        .run(&state, Instant::now());
    }
}
