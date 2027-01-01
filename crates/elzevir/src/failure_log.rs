// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes in the log what failed inside the system, without letting a failure that repeats
//! fill the disk (docs/specs/operations/operational-logs.md, items 7 to 11).

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::failures::{Failure, FailureWatch};

use crate::logging;

/// How many lines of one kind a minute may have. A page read by nobody at the moment it
/// fails is read afterwards, and the first lines of a minute already tell what is wrong.
const LINES: u32 = 60;
const MINUTE: Duration = Duration::from_mins(1);

/// Every failure from now on goes to the log.
pub(crate) fn follow(failures: &FailureWatch, instance: &str) {
    let instance = instance.to_owned();
    let (store, pages) = (Limit::default(), Limit::default());
    failures.report_to(move |failure| {
        let limit = match failure {
            Failure::Store(_) => &store,
            Failure::Answer(_) => &pages,
        };
        if let Some(omitted) = limit.pass(Instant::now()) {
            logging::failed(&instance, failure, omitted);
        }
    });
}

/// How many lines the current minute has.
#[derive(Default)]
struct Limit(Mutex<Counted>);

#[derive(Default)]
struct Counted {
    since: Option<Instant>,
    lines: u32,
    omitted: u64,
}

impl Limit {
    /// Whether a line may be written `now`, with how many were left out before it.
    fn pass(&self, now: Instant) -> Option<u64> {
        // Nothing panics while holding it, and the counts would still be good.
        let mut counted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if counted
            .since
            .is_none_or(|since| now.duration_since(since) >= MINUTE)
        {
            counted.since = Some(now);
            counted.lines = 0;
        }
        if counted.lines == LINES {
            counted.omitted = counted.omitted.saturating_add(1);
            return None;
        }
        counted.lines += 1;
        Some(std::mem::take(&mut counted.omitted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_that_repeats_writes_a_bounded_number_of_lines() {
        let limit = Limit::default();
        let start = Instant::now();
        let written = (0..500).filter_map(|_| limit.pass(start)).count();
        assert_eq!(written, 60);
        // The next minute says how many were left out, once.
        assert_eq!(limit.pass(start + MINUTE), Some(440));
        assert_eq!(limit.pass(start + MINUTE), Some(0));
    }
}
