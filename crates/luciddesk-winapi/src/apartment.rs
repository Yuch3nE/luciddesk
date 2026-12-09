//! Keep state owned by an STA out of COM objects whose refcounts may cross threads.
use std::{
    any::Any,
    cell::RefCell,
    collections::HashMap,
    marker::PhantomData,
    rc::Rc,
    sync::{Arc, Weak},
    thread::{self, ThreadId},
};
use windows_core::{HRESULT, Result};

const RPC_E_WRONG_THREAD: HRESULT = HRESULT(0x8001_010eu32 as i32);
const RPC_E_DISCONNECTED: HRESULT = HRESULT(0x8001_0108u32 as i32);

struct Entry {
    lease: Weak<()>,
    value: Rc<dyn Any>,
}

thread_local! {
    static STATES: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
}

/// A COM-visible handle to state that is accessed and released on its creating STA.
/// A callback entered on a different thread receives `RPC_E_WRONG_THREAD`.
pub struct ApartmentState<T: 'static> {
    owner: ThreadId,
    lease: Arc<()>,
    value_type: PhantomData<fn() -> T>,
}

impl<T: 'static> ApartmentState<T> {
    pub fn new(value: T) -> Self {
        let state = Self {
            owner: thread::current().id(),
            lease: Arc::new(()),
            value_type: PhantomData,
        };
        STATES.with(|states| {
            let mut states = states.borrow_mut();
            // COM normally releases these non-agile objects on the STA. If a raw caller releases
            // one elsewhere, free its state here (or at STA exit), on the same thread as creation.
            let expired: Vec<_> = states
                .iter()
                .filter_map(|(key, entry)| (entry.lease.strong_count() == 0).then_some(*key))
                .collect();
            let expired: Vec<_> = expired
                .into_iter()
                .filter_map(|key| states.remove(&key))
                .collect();
            states.insert(
                state.key(),
                Entry {
                    lease: Arc::downgrade(&state.lease),
                    value: Rc::new(value),
                },
            );
            drop(states);
            // Dropping a COM interface can reenter another local callback.
            drop(expired);
        });
        state
    }

    pub fn get(&self) -> Result<Rc<T>> {
        if thread::current().id() != self.owner {
            return Err(RPC_E_WRONG_THREAD.into());
        }
        let value = STATES.try_with(|states| {
            states
                .borrow()
                .get(&self.key())
                .map(|entry| entry.value.clone())
        });
        value
            .ok()
            .flatten()
            .and_then(|value| value.downcast().ok())
            .ok_or_else(|| RPC_E_DISCONNECTED.into())
    }

    fn key(&self) -> usize {
        Arc::as_ptr(&self.lease) as usize
    }
}

impl<T: 'static> Drop for ApartmentState<T> {
    fn drop(&mut self) {
        if thread::current().id() == self.owner {
            let entry = STATES.try_with(|states| states.borrow_mut().remove(&self.key()));
            drop(entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn callbacks_only_access_state_on_the_owner_thread() {
        let local = Rc::new(Cell::new(1));
        let state = ApartmentState::new(local.clone());
        let state = thread::spawn(move || {
            assert_eq!(state.get().unwrap_err().code(), RPC_E_WRONG_THREAD);
            state
        })
        .join()
        .unwrap();
        state.get().unwrap().set(2);
        drop(state);
        assert_eq!(local.get(), 2);
        assert_eq!(Rc::strong_count(&local), 1);
    }

    #[test]
    fn a_foreign_final_release_never_drops_the_sta_value_there() {
        let local = Rc::new(());
        let state = ApartmentState::new(local.clone());
        thread::spawn(move || drop(state)).join().unwrap();
        assert_eq!(Rc::strong_count(&local), 2);
        let _next = ApartmentState::new(());
        assert_eq!(Rc::strong_count(&local), 1);
    }
}
