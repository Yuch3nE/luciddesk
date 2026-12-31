//! Back off idle Shell enumeration without delaying explicit change notifications.
use std::time::Duration;

const MIN_INTERVAL: Duration = Duration::from_secs(2);
const MAX_INTERVAL: Duration = Duration::from_secs(30);
// Explorer can publish UPDATEDIR before it has rebuilt the desktop view.
const VIEW_SETTLE: Duration = Duration::from_millis(650);

pub(super) struct AuditSchedule {
    interval: Duration,
    invalidated: bool,
    desktop_refresh: bool,
}

impl Default for AuditSchedule {
    fn default() -> Self {
        Self {
            interval: MIN_INTERVAL,
            invalidated: false,
            desktop_refresh: false,
        }
    }
}

impl AuditSchedule {
    pub(super) fn desktop_refreshed(&mut self) {
        self.invalidate();
        self.desktop_refresh = true;
    }

    pub(super) fn invalidate(&mut self) {
        self.interval = MIN_INTERVAL;
        self.invalidated = true;
    }

    pub(super) fn due(&self, elapsed: Duration) -> bool {
        self.invalidated || elapsed >= self.interval
    }

    pub(super) fn remaining(&self, elapsed: Duration) -> Duration {
        if self.invalidated { Duration::ZERO } else { self.interval.saturating_sub(elapsed) }
    }

    // Only consume the notification when a worker request is actually sent.
    pub(super) fn start(&mut self) -> bool {
        std::mem::take(&mut self.invalidated)
    }

    pub(super) fn complete(&mut self, changed: bool) {
        // A notification during this read belongs to the next forced read.
        if self.invalidated {
            return;
        }
        let refresh = std::mem::take(&mut self.desktop_refresh);
        self.interval = if changed {
            MIN_INTERVAL
        } else if refresh {
            // Use the ordinary revision check once, then resume idle backoff.
            VIEW_SETTLE
        } else {
            (self.interval.max(MIN_INTERVAL) * 2).min(MAX_INTERVAL)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_desktop_refresh_gets_one_early_revision_check() {
        let mut schedule = AuditSchedule::default();
        schedule.desktop_refreshed();
        schedule.desktop_refreshed();
        assert!(schedule.start());
        schedule.complete(false);
        assert_eq!(schedule.remaining(Duration::ZERO), VIEW_SETTLE);
        assert!(!schedule.due(VIEW_SETTLE - Duration::from_millis(1)));
        assert!(schedule.due(VIEW_SETTLE));
        assert!(!schedule.start(), "the follow-up must not force a full capture");
        schedule.complete(false);
        assert_eq!(schedule.remaining(Duration::ZERO), MIN_INTERVAL * 2);
    }

    #[test]
    fn refresh_during_a_read_waits_for_its_own_result() {
        let mut schedule = AuditSchedule::default();
        assert!(!schedule.start());
        schedule.desktop_refreshed();
        schedule.complete(true);
        assert!(schedule.due(Duration::ZERO));
        assert!(schedule.start());
        schedule.complete(false);
        assert_eq!(schedule.remaining(Duration::ZERO), VIEW_SETTLE);

        schedule.desktop_refreshed();
        assert!(schedule.start());
        schedule.complete(true);
        assert_eq!(schedule.remaining(Duration::ZERO), MIN_INTERVAL);
    }

    #[test]
    fn idle_checks_back_off_but_notifications_and_changes_reset_them() {
        let mut schedule = AuditSchedule::default();
        for seconds in [2, 4, 8, 16, 30, 30] {
            let interval = Duration::from_secs(seconds);
            assert_eq!(schedule.remaining(Duration::ZERO), interval);
            assert_eq!(schedule.remaining(interval), Duration::ZERO);
            assert!(!schedule.due(interval - Duration::from_millis(1)));
            assert!(schedule.due(interval));
            assert!(!schedule.start());
            schedule.complete(false);
        }
        schedule.invalidate();
        assert_eq!(schedule.remaining(Duration::ZERO), Duration::ZERO);
        assert!(schedule.due(Duration::ZERO));
        assert!(schedule.start());
        schedule.complete(true);
        assert!(!schedule.due(Duration::from_secs(1)));
        assert!(schedule.due(MIN_INTERVAL));
    }

    #[test]
    fn notification_during_in_flight_read_requires_another_forced_read() {
        let mut schedule = AuditSchedule::default();
        schedule.invalidate();
        assert!(schedule.start());
        // This change occurred after the worker captured its revision.
        schedule.invalidate();
        schedule.complete(false);
        assert!(schedule.due(Duration::ZERO));
        assert!(schedule.start());
        schedule.complete(false);
        assert!(!schedule.due(Duration::ZERO));
    }

    #[test]
    fn stable_minute_needs_fewer_audits_without_removing_fallback() {
        let mut schedule = AuditSchedule::default();
        let mut last = 0;
        let mut checks = 0;
        for second in 1..=60 {
            if schedule.due(Duration::from_secs(second - last)) {
                schedule.start();
                schedule.complete(false);
                last = second;
                checks += 1;
            }
        }
        assert_eq!(checks, 5);
        assert!(60 - last < 30);
    }
}
