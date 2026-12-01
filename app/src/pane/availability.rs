//! Keyed background detection for settings pages.
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

struct Pending<K, V> {
    key: K,
    revision: u64,
    result: mpsc::Receiver<V>,
}

pub(super) struct Probe<K, V> {
    pending: Option<Pending<K, V>>,
    previous: Option<(K, Instant)>,
    result: Option<(K, V)>,
    revision: u64,
}

impl<K, V> Default for Probe<K, V> {
    fn default() -> Self {
        Self {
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

    pub(super) fn poll(
        &mut self,
        key: K,
        interval: Duration,
        detect: impl FnOnce(K) -> V + Send + 'static,
    ) -> bool {
        let mut changed = false;
        if let Some(pending) = &self.pending {
            let result = match pending.result.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            if pending.key == key && pending.revision == self.revision {
                if let Some(result) = result {
                    changed = self.result(&key) != Some(&result);
                    self.result = Some((key.clone(), result));
                }
                self.previous = Some((key.clone(), Instant::now()));
            }
            self.pending = None;
        }
        if self
            .previous
            .as_ref()
            .is_none_or(|(previous, at)| *previous != key || at.elapsed() >= interval)
        {
            let (sender, result) = mpsc::channel();
            let input = key.clone();
            if std::thread::Builder::new()
                .name("program-discovery".into())
                .spawn(move || {
                    let _ = sender.send(detect(input));
                })
                .is_ok()
            {
                self.pending = Some(Pending {
                    key,
                    revision: self.revision,
                    result,
                });
            } else {
                self.previous = Some((key, Instant::now()));
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_refresh_discards_an_in_progress_result_for_the_same_key() {
        let (send, result) = mpsc::channel();
        let mut probe = Probe {
            pending: Some(Pending {
                key: "auto",
                revision: 0,
                result,
            }),
            previous: Some(("auto", Instant::now())),
            ..Probe::default()
        };
        probe.refresh();
        let age = Duration::from_secs(60);
        assert!(!probe.poll("auto", age, |_| "new"));
        assert_eq!(probe.pending.as_ref().unwrap().revision, 0);
        send.send("stale").unwrap();
        assert!(!probe.poll("auto", age, |_| "new"));
        assert_eq!(probe.result(&"auto"), None);
        assert_eq!(probe.pending.as_ref().unwrap().revision, 1);
    }
}
