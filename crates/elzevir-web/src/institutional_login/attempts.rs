// SPDX-License-Identifier: GPL-3.0-or-later
//! What waits for the next step of a browser: the attempts, for it to come back from a
//! provider, and the people proved, for it to say what is still missing
//! (docs/specs/operations/institutional-login.md, items 8, 17, 18 and 21). They are in memory
//! alone: a restart ends them, and whoever was at the provider begins again.

use std::sync::{Mutex, PoisonError};

use elzevir_app::sign_in_guard::Origin;
use elzevir_app::sign_in_providers::{Attempt, InvitationDigest, NamedProvider, Person};
use elzevir_app::staff::StaffId;
use jiff::Timestamp;

use crate::security::tokens_match;

/// Most of each kind that wait at once. Beyond it one gives way, so that beginning attempts
/// without end takes no memory without end.
const MOST: usize = 500;

/// What an attempt is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// The test of a provider, by this account.
    Test(StaffId),
    /// Entering Elzevir.
    SignIn,
    /// Linking this account, by whoever is signed in to it.
    LinkOwn(StaffId),
    /// Linking this account, by an invitation for it.
    LinkInvited(StaffId, InvitationDigest),
    /// Authorizing the next desk exception of the session of this account, by whoever the
    /// provider proves.
    Authorize(StaffId),
}

/// An attempt that waits for its answer.
#[derive(Clone)]
pub(crate) struct Going {
    pub(crate) attempt: Attempt,
    pub(crate) purpose: Purpose,
}

/// A person that a provider proved, before the step that is missing.
#[derive(Clone)]
pub(crate) struct Proved {
    pub(crate) provider: NamedProvider,
    pub(crate) person: Person,
    /// Never [`Purpose::Test`] nor [`Purpose::Authorize`], which miss nothing.
    pub(crate) purpose: Purpose,
    /// The anti-forgery token of the page of that step.
    pub(crate) csrf: String,
}

struct Held<T> {
    /// What names it.
    key: String,
    /// What the browser it is of keeps in a cookie.
    browser: String,
    origin: Origin,
    until: Timestamp,
    what: T,
}

/// What waits, the oldest first.
pub(crate) struct Waiting<T>(Mutex<Vec<Held<T>>>);

impl<T> Default for Waiting<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

/// Who a thing that waits is of: what names it, and the browser that has it.
#[derive(Clone, Copy)]
pub(crate) struct Of<'a> {
    pub(crate) key: &'a str,
    pub(crate) browser: &'a str,
}

impl<T: Clone> Waiting<T> {
    /// Keeps `what` until `until`, for the browser at `origin`.
    pub(crate) fn keep(
        &self,
        of: Of<'_>,
        what: T,
        origin: Origin,
        (now, until): (Timestamp, Timestamp),
    ) {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|one| one.until > now);
        if waiting.len() >= MOST {
            give_way(&mut waiting);
        }
        waiting.push(Held {
            key: of.key.to_owned(),
            browser: of.browser.to_owned(),
            origin,
            until,
            what,
        });
    }

    /// What waits by this name, for this browser, still in time and still waiting after.
    pub(crate) fn see(&self, of: Of<'_>, now: Timestamp) -> Option<T> {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|one| one.until > now);
        find(&waiting, of).and_then(|at| waiting.get(at).map(|held| held.what.clone()))
    }

    /// The same, once. One named by another browser stays for the browser it is of.
    pub(crate) fn take(&self, of: Of<'_>, now: Timestamp) -> Option<T> {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|one| one.until > now);
        let at = find(&waiting, of)?;
        Some(waiting.remove(at).what)
    }
}

fn find<T>(waiting: &[Held<T>], of: Of<'_>) -> Option<usize> {
    waiting
        .iter()
        .position(|one| tokens_match(&one.key, of.key) && tokens_match(&one.browser, of.browser))
}

/// Takes out the oldest of the origin that has the most (item 25), so that a computer that
/// begins without end takes the place of its own and not of the others.
fn give_way<T>(waiting: &mut Vec<Held<T>>) {
    let of = |origin: Origin| waiting.iter().filter(|one| one.origin == origin).count();
    let mut most: Option<(usize, usize)> = None;
    for (at, one) in waiting.iter().enumerate() {
        let count = of(one.origin);
        // The first of the greatest is the oldest of that origin.
        if most.is_none_or(|(_, greatest)| count > greatest) {
            most = Some((at, count));
        }
    }
    if let Some((at, _)) = most {
        waiting.remove(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::SignedDuration;

    const START: Timestamp = Timestamp::UNIX_EPOCH;

    fn of<'a>(key: &'a str, browser: &'a str) -> Of<'a> {
        Of { key, browser }
    }

    fn lasting(minutes: i64) -> (Timestamp, Timestamp) {
        (START, START + SignedDuration::from_mins(minutes))
    }

    #[test]
    fn what_waits_is_of_one_browser_and_is_used_once() {
        let waiting = Waiting::default();
        waiting.keep(of("s1", "mine"), 7, None, lasting(10));
        for other in [of("s2", "mine"), of("s1", "other"), of("s1", "")] {
            assert_eq!(waiting.take(other, START), None);
        }
        assert_eq!(waiting.see(of("s1", "mine"), START), Some(7));
        assert_eq!(waiting.take(of("s1", "mine"), START), Some(7));
        assert_eq!(waiting.take(of("s1", "mine"), START), None);
    }

    #[test]
    fn what_waits_ends_by_its_time() {
        let waiting = Waiting::default();
        waiting.keep(of("s1", "b"), 7, None, lasting(10));
        let late = START + SignedDuration::from_mins(10);
        assert_eq!(waiting.see(of("s1", "b"), late), None);
        assert_eq!(waiting.take(of("s1", "b"), START), None);
    }

    #[test]
    fn a_computer_that_begins_without_end_takes_only_its_own_places() {
        let waiting = Waiting::default();
        let desk = Some("192.0.2.7".parse().unwrap());
        let other = Some("192.0.2.9".parse().unwrap());
        waiting.keep(of("desk", "b"), 0, desk, lasting(10));
        for number in 0..=MOST {
            let key = format!("s{number}");
            waiting.keep(of(&key, "b"), number, other, lasting(10));
        }
        assert_eq!(waiting.see(of("desk", "b"), START), Some(0));
        assert_eq!(waiting.see(of("s0", "b"), START), None);
        assert_eq!(waiting.see(of("s1", "b"), START), None);
        assert_eq!(waiting.see(of("s2", "b"), START), Some(2));
    }
}
