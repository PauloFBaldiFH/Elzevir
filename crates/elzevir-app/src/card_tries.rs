// SPDX-License-Identifier: GPL-3.0-or-later
//! Refused passwords of patrons, counted by card and by where they come from, on the OPAC and
//! in the API (docs/specs/opac/patron-account.md, items 7 and 7a) and at the self-check
//! terminals (docs/specs/circulation/sip2.md, item 21b), which count together.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::sign_in_guard::Origin;

/// Refusals in a row that lock a card for the place they come from (spec, item 7).
const MAX_FAILURES: u32 = 5;
/// How many places' worth of refusals lock a card for everybody (spec, item 7).
const PLACES: u32 = 4;
/// How long the refusals count, and how long a card stays locked.
pub const WINDOW: Duration = Duration::from_mins(15);
/// Most cards followed at once, so that random card numbers cannot fill memory.
const MAX_FOLLOWED: usize = 10_000;
/// Refusals from one address, for any card, that make the address wait (spec, item 7a). Many
/// people may share one, as in a school, so it is far above what they mistype in a window.
const MOST_FROM_AN_ADDRESS: u32 = 100;

/// Refusals counted, and the moment they are remembered from.
type Tally = (u32, Instant);

/// Leaves room in `counts` for one more, when there are as many as are followed: what ended
/// goes first, and then the smallest count, the oldest of its size.
fn make_room<K: Clone + Eq + Hash>(counts: &mut HashMap<K, Tally>, now: Instant) {
    if counts.len() < MAX_FOLLOWED {
        return;
    }
    counts.retain(|_, (_, since)| now.duration_since(*since) < WINDOW);
    if counts.len() < MAX_FOLLOWED {
        return;
    }
    let least = counts
        .iter()
        .min_by_key(|(_, tally)| **tally)
        .map(|(key, _)| key.clone());
    if let Some(least) = least {
        counts.remove(&least);
    }
}

/// Takes one refusal back from the count of `key`.
fn take_back<K: Eq + Hash>(counts: &mut HashMap<K, Tally>, key: &K) {
    if let Some((count, _)) = counts.get_mut(key) {
        *count = count.saturating_sub(1);
        if *count == 0 {
            counts.remove(key);
        }
    }
}

/// Where a try of a card comes from. Each place has its own count, so that who mistypes a
/// card on purpose does not keep its owner out (spec, item 7).
#[derive(Debug, Clone, Copy)]
pub enum Place {
    /// The network address of the visitor, or nothing when it is not known.
    Network(Origin),
    /// A session of the card's owner, already open.
    Session,
    /// The request of a link to choose a new password.
    Recovery,
}

impl Place {
    /// What the tries of `card` from here are counted under, apart from the card's own count;
    /// `None` when they count for the card alone.
    fn of(self, card: &str) -> Option<Tried> {
        let here = match self {
            Self::Network(from) => Tries::Network(network(from)?),
            Self::Session => Tries::Session,
            Self::Recovery => Tries::Recovery,
        };
        Some((card.to_owned(), here))
    }
}

/// Whose tries of a card a count is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tries {
    Everybody,
    Network(IpAddr),
    Session,
    Recovery,
}

/// What a count of refusals is of.
type Tried = (String, Tries);

/// The count of `card` that sums every place.
fn everybody(card: &str) -> Tried {
    (card.to_owned(), Tries::Everybody)
}

/// Refused sign-ins by card number, in memory (spec, item 7).
pub struct Attempts {
    failures: Mutex<HashMap<Tried, Tally>>,
    /// Refusals that start the wait.
    most: AtomicU32,
}

impl Default for Attempts {
    fn default() -> Self {
        Self {
            failures: Mutex::default(),
            most: AtomicU32::new(MAX_FAILURES),
        }
    }
}

impl Attempts {
    /// Counts that start the wait at the `wrong`th refusal.
    #[must_use]
    pub fn of(wrong: u32) -> Self {
        let attempts = Self::default();
        attempts.wait_after(wrong);
        attempts
    }

    /// Starts the waits where `other` does.
    pub fn wait_as(&self, other: &Self) {
        self.wait_after(other.most.load(Ordering::Relaxed));
    }

    /// Starts the wait at the `wrong`th refusal; the counts already kept go on.
    pub fn wait_after(&self, wrong: u32) {
        self.most.store(wrong, Ordering::Relaxed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Tried, Tally>> {
        // A poisoned lock only means a request panicked mid-update of one count.
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn locks(&self, (count, last): &Tally, now: Instant) -> bool {
        *count >= self.most.load(Ordering::Relaxed) && now.duration_since(*last) < WINDOW
    }

    /// Whether `card` is locked at `now`.
    #[must_use]
    pub fn locked(&self, card: &str, now: Instant) -> bool {
        self.lock()
            .get(&everybody(card))
            .is_some_and(|tally| self.locks(tally, now))
    }

    /// Counts a try of `card` at `now`, before its password is checked; `false`, and nothing
    /// counted, when the card is locked. A try that was not refused is taken back with
    /// [`Self::succeeded_from`] or [`Self::unjudged`].
    pub fn begin(&self, card: &str, now: Instant) -> bool {
        let card = everybody(card);
        let mut failures = self.lock();
        if failures
            .get(&card)
            .is_some_and(|tally| self.locks(tally, now))
        {
            return false;
        }
        Self::count(&mut failures, card, now);
        true
    }

    /// The try counted for `card` had no answer about its password.
    #[cfg(test)]
    fn unjudged(&self, card: &str) {
        take_back(&mut self.lock(), &everybody(card));
    }

    /// Counts a try of `card` from `place` at `now`, as [`Self::begin`] does: for the place,
    /// which waits by itself, and for the card, which waits for everybody only after the
    /// refusals of several places. A place that is not known counts for the card alone.
    pub fn begin_from(&self, card: &str, place: Place, now: Instant) -> bool {
        let Some(here) = place.of(card) else {
            return self.begin(card, now);
        };
        let most = self.most.load(Ordering::Relaxed);
        let mut failures = self.lock();
        let card = everybody(card);
        let waits = |key: &Tried, most: u32| {
            failures
                .get(key)
                .is_some_and(|(count, last)| *count >= most && now.duration_since(*last) < WINDOW)
        };
        if waits(&here, most) || waits(&card, most.saturating_mul(PLACES)) {
            return false;
        }
        Self::count(&mut failures, here, now);
        Self::count(&mut failures, card, now);
        true
    }

    /// The try counted for `card` from `place` had no answer about its password.
    pub fn unjudged_from(&self, card: &str, place: Place) {
        let mut failures = self.lock();
        for key in place.of(card).into_iter().chain([everybody(card)]) {
            take_back(&mut failures, &key);
        }
    }

    /// Clears the refusals of `card`, its own and those from `place`, after a sign-in there.
    pub fn succeeded_from(&self, card: &str, place: Place) {
        let mut failures = self.lock();
        if let Some(here) = place.of(card) {
            failures.remove(&here);
        }
        failures.remove(&everybody(card));
    }

    /// Counts one refusal of `card` at `now`.
    pub fn failed(&self, card: &str, now: Instant) {
        Self::count(&mut self.lock(), everybody(card), now);
    }

    fn count(failures: &mut HashMap<Tried, Tally>, tried: Tried, now: Instant) {
        if !failures.contains_key(&tried) {
            make_room(failures, now);
        }
        let entry = failures.entry(tried).or_insert((0, now));
        if now.duration_since(entry.1) >= WINDOW {
            *entry = (0, now);
        }
        *entry = (entry.0.saturating_add(1), now);
    }
}

/// What `from` is counted under: a home has a whole range of IPv6 addresses, which count as
/// one.
#[must_use]
pub fn network(from: Origin) -> Option<IpAddr> {
    Some(match from? {
        IpAddr::V6(address) => IpAddr::V6(Ipv6Addr::from(u128::from(address) >> 64 << 64)),
        address @ IpAddr::V4(_) => address,
    })
}

/// Refused sign-ins of patrons by the network address they come from, whatever the card
/// (spec, item 7a), beside the count of each card.
#[derive(Default)]
pub struct Addresses(Mutex<HashMap<IpAddr, Tally>>);

impl Addresses {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, Tally>> {
        // A poisoned lock only means a request panicked mid-update of one count.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a try that comes `from` an address at `now`, before it is checked; `false`, and
    /// nothing counted, while the address waits. A count is of one window, from its first
    /// refusal on, so the mistakes of a day in a busy place do not add up.
    pub fn begin(&self, from: Origin, now: Instant) -> bool {
        let Some(place) = network(from) else {
            return true;
        };
        let mut counts = self.lock();
        if !counts.contains_key(&place) {
            make_room(&mut counts, now);
        }
        let entry = counts.entry(place).or_insert((0, now));
        if now.duration_since(entry.1) >= WINDOW {
            *entry = (0, now);
        }
        if entry.0 >= MOST_FROM_AN_ADDRESS {
            return false;
        }
        entry.0 = entry.0.saturating_add(1);
        true
    }

    /// The try counted for `from` was not refused.
    pub fn not_refused(&self, from: Origin) {
        if let Some(place) = network(from) {
            take_back(&mut self.lock(), &place);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_refusals_lock_a_card_for_the_window_and_a_sign_in_clears_them() {
        let attempts = Attempts::default();
        let start = Instant::now();
        for _ in 0..4 {
            attempts.failed("0042", start);
        }
        assert!(!attempts.locked("0042", start));
        attempts.failed("0042", start);
        assert!(attempts.locked("0042", start));
        assert!(!attempts.locked("0043", start));
        assert!(!attempts.locked("0042", start + WINDOW));
        attempts.succeeded_from("0042", Place::Network(None));
        assert!(!attempts.locked("0042", start));
        // Refusals older than the window start the count again.
        for _ in 0..4 {
            attempts.failed("0044", start);
        }
        attempts.failed("0044", start + WINDOW);
        assert!(!attempts.locked("0044", start + WINDOW));

        // The library chose two.
        attempts.wait_after(2);
        attempts.failed("0045", start);
        assert!(!attempts.locked("0045", start));
        attempts.failed("0045", start);
        assert!(attempts.locked("0045", start));
    }

    #[test]
    fn who_mistypes_a_card_on_purpose_does_not_keep_its_owner_out() {
        let attempts = Attempts::default();
        let start = Instant::now();
        let from = |last: u8| Place::Network(Some(IpAddr::from([192, 0, 2, last])));
        let tries = |place, times: u32| {
            (0..times)
                .filter(|_| attempts.begin_from("0042", place, start))
                .count()
        };
        assert_eq!(tries(from(1), 50), 5);
        // The owner, at home, in an open session, and asking for a new password.
        assert_eq!(tries(from(2), 1), 1);
        assert_eq!(tries(Place::Session, 1), 1);
        assert_eq!(tries(Place::Recovery, 1), 1);
        // A guess spread over many places still ends, for everybody.
        let spread: usize = (3..100).map(|last| tries(from(last), 5)).sum();
        assert_eq!(spread, 12);
        assert_eq!(tries(from(200), 1), 0);
        assert!(attempts.begin_from("0042", from(200), start + WINDOW));
        // Where the place is not known, the card waits as it always did.
        assert_eq!(
            (0..50)
                .filter(|_| attempts.begin_from("0043", Place::Network(None), start))
                .count(),
            5
        );
    }

    #[test]
    fn a_sign_in_clears_the_place_and_a_try_without_an_answer_gives_both_back() {
        let attempts = Attempts::default();
        let start = Instant::now();
        let home = Place::Network(Some(IpAddr::from([192, 0, 2, 1])));
        for _ in 0..4 {
            assert!(attempts.begin_from("0042", home, start));
        }
        attempts.unjudged_from("0042", home);
        assert_eq!(attempts.lock()[&everybody("0042")].0, 3);
        attempts.succeeded_from("0042", home);
        assert!(attempts.lock().is_empty());
    }

    #[test]
    fn the_counts_near_the_limit_are_the_last_to_be_forgotten() {
        let attempts = Attempts::default();
        let start = Instant::now();
        for number in 0..MAX_FOLLOWED {
            attempts.failed(&format!("one-{number}"), start);
        }
        for _ in 0..5 {
            assert!(attempts.begin("0042", start));
        }
        assert!(!attempts.begin("0042", start));
        for number in 0..MAX_FOLLOWED {
            attempts.failed(&format!("another-{number}"), start);
        }
        assert!(attempts.locked("0042", start));
        assert_eq!(attempts.lock().len(), MAX_FOLLOWED);
        assert!(!attempts.locked("0042", start + WINDOW));
    }

    #[test]
    fn a_try_counts_before_its_answer() {
        let attempts = Attempts::default();
        let start = Instant::now();
        // None of them has an answer yet.
        let checked = (0..50).filter(|_| attempts.begin("0042", start)).count();
        assert_eq!(checked, 5);
        // One that had no answer about the password gives its place back.
        attempts.unjudged("0042");
        assert!(attempts.begin("0042", start));
        assert!(!attempts.begin("0042", start));
        attempts.succeeded_from("0042", Place::Network(None));
        attempts.unjudged("0042");
        assert!(attempts.lock().is_empty());
    }

    #[test]
    fn an_address_waits_after_a_hundred_refusals_in_one_window() {
        let addresses = Addresses::default();
        let start = Instant::now();
        let from = |address: &str| Some(address.parse().unwrap());
        let refused = |address: &str, times: u32, at: Instant| {
            (0..times)
                .filter(|_| addresses.begin(from(address), at))
                .count()
        };
        assert_eq!(refused("192.0.2.7", 150, start), 100);
        assert!(addresses.begin(from("192.0.2.8"), start));
        assert!(addresses.begin(from("192.0.2.7"), start + WINDOW));
        // Sign-ins that work take nothing.
        for _ in 0..150 {
            assert!(addresses.begin(from("192.0.2.9"), start));
            addresses.not_refused(from("192.0.2.9"));
        }
        // A few mistakes at a time never add up to a wait.
        for quarter in 0..12 {
            let at = start + WINDOW * quarter;
            assert_eq!(refused("198.51.100.1", 40, at), 40);
        }
        // One home, one count; the next home, another.
        assert_eq!(refused("2001:db8:0:1::1", 60, start), 60);
        assert_eq!(refused("2001:db8:0:1:ffff::2", 60, start), 40);
        assert_eq!(refused("2001:db8:0:2::1", 60, start), 60);
        // A visitor whose address is not known is not counted.
        assert_eq!(
            (0..150).filter(|_| addresses.begin(None, start)).count(),
            150
        );
    }
}
