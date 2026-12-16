use super::{
    super::{availability::Probe, wake::Wake},
    everything,
};
use luciddesk_storage::WorkspaceStore;
use std::{cell::RefCell, time::Duration};

pub(in crate::pane) fn configured_enabled(store: &WorkspaceStore) -> Result<bool, String> {
    Ok(store
        .preference("search_enabled")
        .map_err(|e| e.to_string())?
        .as_deref()
        == Some("1"))
}

pub(in crate::pane) fn set_enabled(store: &WorkspaceStore, enabled: bool) -> Result<(), String> {
    store
        .save_preference("search_enabled", if enabled { "1" } else { "0" })
        .map_err(|e| e.to_string())
}

pub(in crate::pane) fn running() -> bool {
    #[cfg(test)]
    if let Some(running) = test_availability::current() {
        return running;
    }
    everything::running()
}

thread_local! {
    static AVAILABILITY: RefCell<Probe<(), Option<String>>> = RefCell::default();
}

pub(in crate::pane) fn cached_availability() -> Option<bool> {
    AVAILABILITY.with_borrow(|probe| probe.result(&()).map(Option::is_some))
}

pub(in crate::pane) fn connection_details() -> Option<String> {
    AVAILABILITY.with_borrow(|probe| probe.result(&()).cloned().flatten())
}

pub(in crate::pane) fn refresh_availability() {
    AVAILABILITY.with_borrow_mut(Probe::refresh);
}

pub(in crate::pane) fn stop_availability_worker() {
    AVAILABILITY.with_borrow_mut(Probe::stop_worker);
}

pub(in crate::pane) fn poll_availability(wake: &Wake, interval: Duration) -> (bool, Option<Duration>) {
    #[cfg(test)]
    let override_running = test_availability::current();
    AVAILABILITY.with_borrow_mut(|probe| {
        let ready = probe.result(&()).is_some_and(Option::is_some);
        let changed = probe.poll((), interval, wake, move |_, publish| {
            #[cfg(test)]
            if let Some(running) = override_running {
                return running.then(String::new);
            }
            everything::connection_status(|| {
                if !ready { publish(Some(String::new())); }
            })
        });
        (changed, probe.next_poll_in(interval))
    })
}

#[cfg(test)]
pub(in crate::pane) use test_availability::{
    everything_available_for_test, everything_running_for_test,
};

#[cfg(test)]
mod test_availability {
    use std::{cell::Cell, marker::PhantomData, rc::Rc};

    thread_local! {
        static OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
    }

    pub(super) fn current() -> Option<bool> {
        OVERRIDE.with(Cell::get)
    }

    pub(in crate::pane) fn everything_available_for_test() -> impl Drop {
        everything_running_for_test(true)
    }

    pub(in crate::pane) fn everything_running_for_test(running: bool) -> impl Drop {
        Availability {
            previous: OVERRIDE.with(|slot| slot.replace(Some(running))),
            _thread_bound: PhantomData,
        }
    }

    struct Availability {
        previous: Option<bool>,
        _thread_bound: PhantomData<Rc<()>>,
    }

    impl Drop for Availability {
        fn drop(&mut self) {
            OVERRIDE.with(|slot| slot.set(self.previous));
        }
    }
}
