//! Scheduling for one panel's host appearance reads.
//!
//! The panel calls this before building the UI, on the AE main thread.
//! A deadline measures the last attempt, including a failed one. The
//! caller replaces failed fields with fallbacks when publishing a snapshot.

use std::cell::Cell;
use std::time::{Duration, Instant};

const NATIVE_INTERVAL: Duration = Duration::from_secs(2);
const SCRIPT_INTERVAL: Duration = Duration::from_secs(30);

/// Which sources to sample together before publishing one snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshPlan {
    pub native: bool,
    pub script: bool,
}

/// Per-panel clock. No AE handles, timers or background threads.
#[derive(Default)]
pub struct RefreshSchedule {
    native: Cell<Option<Instant>>,
    script: Cell<Option<Instant>>,
    hidden: Cell<bool>,
    requested: Cell<bool>,
    resolving: Cell<bool>,
}

impl RefreshSchedule {
    /// Coalesce requests, including those received while resolving.
    pub fn request_refresh(&self) {
        self.requested.set(true);
    }

    /// Run at most one resolution. Pass the current visibility observation
    /// (None if unavailable). An unknown result does not suppress deadlines
    /// or consume a previously observed hidden-to-shown transition.
    /// The callback must finish publishing before it returns.
    pub fn refresh_if_due<T>(
        &self,
        now: Instant,
        shown: Option<bool>,
        resolve: impl FnOnce(RefreshPlan) -> T,
    ) -> Option<T> {
        if self.resolving.get() {
            return None;
        }
        if shown == Some(false) {
            self.hidden.set(true);
            return None;
        }

        let resumed = shown == Some(true) && self.hidden.replace(false);
        let forced = self.requested.replace(false) || resumed;
        let due = |last: Option<Instant>, interval| {
            forced || last.is_none_or(|t| now.saturating_duration_since(t) >= interval)
        };
        let plan = RefreshPlan {
            native: due(self.native.get(), NATIVE_INTERVAL),
            script: due(self.script.get(), SCRIPT_INTERVAL),
        };
        if !plan.native && !plan.script {
            return None;
        }

        struct Reset<'a>(&'a Cell<bool>);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }

        self.resolving.set(true);
        let _reset = Reset(&self.resolving);
        if plan.native {
            self.native.set(Some(now));
        }
        if plan.script {
            self.script.set(Some(now));
        }
        Some(resolve(plan))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: RefreshPlan = RefreshPlan {
        native: true,
        script: true,
    };

    #[test]
    fn independent_deadlines_include_failed_attempts() {
        let schedule = RefreshSchedule::default();
        let t = Instant::now();
        let failed = schedule.refresh_if_due(t, None, |p| {
            assert_eq!(p, BOTH);
            Err::<(), _>("unavailable")
        });
        assert_eq!(failed, Some(Err("unavailable")));
        let at = |ms| schedule.refresh_if_due(t + Duration::from_millis(ms), None, |p| p);
        let native_only = RefreshPlan {
            script: false,
            ..BOTH
        };
        let script_only = RefreshPlan {
            native: false,
            ..BOTH
        };
        assert_eq!(at(1999), None);
        assert_eq!(at(2000), Some(native_only));
        assert_eq!(at(29999), Some(native_only));
        assert_eq!(at(30000), Some(script_only));
        assert_eq!(at(61000), Some(BOTH));
    }

    #[test]
    fn observed_resume_and_manual_request_coalesce() {
        let schedule = RefreshSchedule::default();
        let t = Instant::now();
        let at = |shown| schedule.refresh_if_due(t, shown, |p| p);
        assert_eq!(at(Some(true)), Some(BOTH));
        assert_eq!(at(Some(false)), None);
        assert_eq!(at(None), None);
        assert_eq!(at(Some(true)), Some(BOTH));
        schedule.request_refresh();
        assert_eq!(at(Some(false)), None);
        assert_eq!(at(Some(true)), Some(BOTH));
        assert_eq!(at(Some(true)), None);
    }

    #[test]
    fn reentry_is_suppressed_but_a_new_request_survives() {
        let schedule = RefreshSchedule::default();
        let t = Instant::now();
        let at = || schedule.refresh_if_due(t, Some(true), |p| p);
        let first = schedule.refresh_if_due(t, Some(true), |p| {
            schedule.request_refresh();
            assert_eq!(at(), None);
            p
        });
        assert_eq!(first, Some(BOTH));
        assert_eq!(at(), Some(BOTH));
        assert_eq!(at(), None);
    }
}
