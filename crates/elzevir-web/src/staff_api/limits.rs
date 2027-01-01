// SPDX-License-Identifier: GPL-3.0-or-later
//! How much of the server another system may take: the desk comes first
//! (docs/specs/operations/staff-api.md, item 16).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::staff::StaffId;

/// The calls of an account being answered at once.
const AT_ONCE: u32 = 4;
/// The calls of an account in a minute.
const A_MINUTE: u32 = 300;
/// The same for whoever did not say whose they are, by address.
const UNKNOWN_A_MINUTE: u32 = 60;
/// How long each count lasts.
const MINUTE: Duration = Duration::from_mins(1);
/// The most callers followed, so that made-up addresses do not fill the memory.
const MOST_FOLLOWED: usize = 10_000;

/// Whose calls are counted together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Of {
    /// An account.
    Account(StaffId),
    /// Whoever asks for a token, from one address: apart from the next, so that calls with a
    /// token that ended do not keep a system from a new one.
    Key(Option<IpAddr>),
    /// Whoever calls without a token in force, from one address.
    Nobody(Option<IpAddr>),
}

impl Of {
    const fn most(self) -> u32 {
        match self {
            Self::Account(_) => A_MINUTE,
            Self::Key(_) | Self::Nobody(_) => UNKNOWN_A_MINUTE,
        }
    }
}

struct Count {
    since: Instant,
    calls: u32,
    going: u32,
    /// Answered `busy` since the last call that was kept on record.
    busy: u32,
}

/// The counts, in memory.
#[derive(Default)]
pub(super) struct Limits(Mutex<HashMap<Of, Count>>);

impl Limits {
    fn lock(&self) -> MutexGuard<'_, HashMap<Of, Count>> {
        // A poisoned lock only means a request panicked while it changed one count.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets a call in, or says how long to wait.
    pub(super) fn enter(self: &Arc<Self>, of: Of, now: Instant) -> Result<Place, Duration> {
        let mut counts = self.lock();
        if counts.len() >= MOST_FOLLOWED {
            counts.retain(|_, count| {
                count.going > 0 || now.saturating_duration_since(count.since) < MINUTE
            });
            if counts.len() >= MOST_FOLLOWED && !counts.contains_key(&of) {
                return Err(MINUTE);
            }
        }
        let count = counts.entry(of).or_insert(Count {
            since: now,
            calls: 0,
            going: 0,
            busy: 0,
        });
        let passed = now.saturating_duration_since(count.since);
        if passed >= MINUTE {
            count.since = now;
            count.calls = 0;
        }
        let left = if count.calls >= of.most() {
            Some(MINUTE.saturating_sub(passed))
        } else if count.going >= AT_ONCE && matches!(of, Of::Account(_)) {
            Some(Duration::from_secs(1))
        } else {
            None
        };
        if let Some(left) = left {
            count.busy = count.busy.saturating_add(1);
            return Err(left);
        }
        count.calls += 1;
        count.going += 1;
        Ok(Place {
            limits: Arc::clone(self),
            of,
            busy_before: std::mem::take(&mut count.busy),
        })
    }
}

/// The place of one call, which leaves with it.
pub(super) struct Place {
    limits: Arc<Limits>,
    of: Of,
    /// How many calls before it were answered `busy`.
    pub(super) busy_before: u32,
}

impl Drop for Place {
    fn drop(&mut self) {
        if let Some(count) = self.limits.lock().get_mut(&self.of) {
            count.going = count.going.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Of = Of::Account(StaffId(1));

    #[test]
    fn an_account_has_four_calls_at_once_and_the_others_wait() {
        let limits = Arc::new(Limits::default());
        let now = Instant::now();
        let mut going: Vec<Place> = (0..4).map(|_| limits.enter(ONE, now).unwrap()).collect();
        assert_eq!(limits.enter(ONE, now).err(), Some(Duration::from_secs(1)));
        assert!(limits.enter(Of::Account(StaffId(2)), now).is_ok());
        going.pop();
        // The one that was refused is told by the next one that enters, and only once.
        assert_eq!(limits.enter(ONE, now).unwrap().busy_before, 1);
        assert_eq!(limits.enter(ONE, now).unwrap().busy_before, 0);
    }

    #[test]
    fn the_calls_of_a_minute_end_with_it() {
        let limits = Arc::new(Limits::default());
        let start = Instant::now();
        for _ in 0..A_MINUTE {
            drop(limits.enter(ONE, start).unwrap());
        }
        let later = start + Duration::from_secs(20);
        assert_eq!(
            limits.enter(ONE, later).err(),
            Some(Duration::from_secs(40))
        );
        assert!(limits.enter(ONE, start + MINUTE).is_ok());

        let from = "192.0.2.1".parse().ok();
        for _ in 0..UNKNOWN_A_MINUTE {
            drop(limits.enter(Of::Nobody(from), start).unwrap());
        }
        assert!(limits.enter(Of::Nobody(from), start).is_err());
        assert!(limits.enter(Of::Key(from), start).is_ok());
    }
}
