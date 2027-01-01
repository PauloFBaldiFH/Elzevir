// SPDX-License-Identifier: GPL-3.0-or-later
//! When a large database is cleaned of what was deleted from it by older versions
//! (docs/specs/operations/deleted-data.md, item 4).

use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::system_health::{DiskSpace, StoredHealth};
use elzevir_store::ElzevirStore;
use jiff::{SignedDuration, Timestamp};

/// How long nobody has recorded anything before the cleaning starts: what is recorded during
/// it waits until it ends.
const QUIET: SignedDuration = SignedDuration::from_mins(15);

/// How long to wait after a cleaning that failed.
const AGAIN: Duration = Duration::from_hours(6);

/// The cleaning that a server still owes to its database.
pub(crate) struct Cleaning {
    /// When it may be tried; `None` once there is nothing to clean.
    next: Option<Instant>,
}

impl Cleaning {
    /// A server that just started, which does not know yet.
    pub(crate) fn new() -> Self {
        Self {
            next: Some(Instant::now()),
        }
    }

    /// Whether to clean now: it is due, it fits in the disk, and nobody is recording.
    pub(crate) fn is_due(&mut self, directory: &Path, store: &ElzevirStore) -> bool {
        if self.next.is_none_or(|next| Instant::now() < next) {
            return false;
        }
        match store.deleted_data_due() {
            Ok(Some(database)) => {
                fits(fs4::available_space(directory).ok(), database)
                    && store
                        .last_change()
                        .is_ok_and(|last| quiet(last, Timestamp::now()))
            }
            Ok(None) => {
                self.next = None;
                false
            }
            // Whoever cannot read cannot clean; the next round asks again.
            Err(_) => false,
        }
    }

    /// Cleans, which takes from seconds to a few minutes.
    pub(crate) fn run(&mut self, store: &ElzevirStore) {
        match store.clean_deleted_data() {
            Ok(()) => {
                self.next = None;
                tracing::info!(target: "elzevir::ops", event = "database.cleaned");
            }
            Err(error) => {
                self.next = Instant::now().checked_add(AGAIN);
                tracing::warn!(target: "elzevir::ops", event = "database.not_cleaned", %error);
            }
        }
    }
}

/// The rewrite takes twice the size of the database while it runs, as a backup may.
fn fits(free: Option<u64>, database: u64) -> bool {
    free.is_some_and(|free| {
        !DiskSpace {
            free,
            database,
            uncleaned: true,
        }
        .is_low()
    })
}

fn quiet(last: Option<Timestamp>, now: Timestamp) -> bool {
    last.is_none_or(|last| now.duration_since(last) >= QUIET)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_waits_for_a_quiet_time_and_for_room() {
        let now: Timestamp = "2026-12-31T15:00:00Z".parse().unwrap();
        let at = |minutes| Some(now - SignedDuration::from_mins(minutes));
        assert!(!quiet(at(0), now));
        assert!(!quiet(at(14), now));
        assert!(quiet(at(15), now));
        assert!(quiet(None, now), "nothing was ever recorded");
        assert!(!quiet(at(-60), now), "the clock is not to be trusted");

        let gigabyte = 1024 * 1024 * 1024;
        assert!(fits(Some(3 * gigabyte), gigabyte));
        assert!(!fits(Some(gigabyte), gigabyte));
        assert!(!fits(None, gigabyte));
    }
}
