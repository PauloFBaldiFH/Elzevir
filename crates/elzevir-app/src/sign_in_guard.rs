// SPDX-License-Identifier: GPL-3.0-or-later
//! Refused sign-ins with a staff password and the wait they earn, on the staff interface
//! (docs/specs/operations/staff-profiles.md, items 21 to 26) and at the self-check terminals
//! (docs/specs/circulation/sip2.md, item 18a), which count together.
//!
//! Koha: `Koha::Patron::account_locked` locks the account for good after
//! `FailedLoginAttempts` wrong passwords, which lets anyone lock a login they know. Here the
//! answer is a wait that grows and ends by itself, counted by account and by origin.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Refusals of one login from one origin that cost nothing, until the library's number is
/// read (spec, item 22).
const FREE_FOR_PAIR: u32 = 4;
/// Refusals of a login alone, or of an origin alone, that cost nothing; more when the
/// library's number for a pair is higher.
const FREE_FOR_ONE_SIDE: u32 = 19;
/// The wait the first refusal past the free ones starts; each further one doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(30);
/// The longest wait.
const LONGEST_WAIT: Duration = Duration::from_mins(15);
/// How long a count is remembered (spec, item 22).
const MEMORY: Duration = Duration::from_mins(15);
/// Most keys followed at once, so that random logins cannot fill memory: past it, the
/// smallest count makes room for the new one (spec, item 26).
const MAX_FOLLOWED: usize = 10_000;
/// The longest login an account can have (spec, item 13).
const MAX_LOGIN: usize = 64;

/// Where a sign-in comes from: the connection's address, when the listener knows it.
pub type Origin = Option<IpAddr>;

/// What refusals are counted under.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    /// One login from one origin.
    Pair(String, Origin),
    /// One login, from anywhere.
    Login(String),
    /// One origin, for any login.
    Origin(Origin),
}

impl Key {
    /// The refusals that cost nothing under this key, when `pair` are free for a pair.
    fn free(&self, pair: u32) -> u32 {
        match self {
            Self::Pair(..) => pair,
            Self::Login(_) | Self::Origin(_) => FREE_FOR_ONE_SIDE.max(pair),
        }
    }
}

/// The refusals counted under one key.
#[derive(Debug, Clone, Copy)]
struct Count {
    refusals: u32,
    first: Instant,
    last: Instant,
    /// The wait ends here; not after `last` when there is none.
    until: Instant,
    /// Attempts refused unchecked since the last counted one.
    unchecked: u32,
}

impl Count {
    fn forgotten(&self, key: &Key, now: Instant) -> bool {
        if now < self.until {
            return false;
        }
        let since = match key {
            Key::Pair(..) => self.last.max(self.until),
            Key::Login(_) | Key::Origin(_) => self.first,
        };
        now.saturating_duration_since(since) >= MEMORY
    }
}

/// The wait that the `refusals`th refusal starts, when `free` cost nothing.
fn wait_after(refusals: u32, free: u32) -> Option<Duration> {
    let doublings = refusals.checked_sub(free.saturating_add(1))?;
    // 2^5 half-minutes already pass the longest wait.
    let factor = 1_u32 << doublings.min(5);
    Some(FIRST_WAIT.saturating_mul(factor).min(LONGEST_WAIT))
}

/// An attempt that may have its password checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counted {
    /// Refusals of this login from this origin, this attempt included.
    pub refusals: u32,
    /// The wait this attempt starts if its password is refused.
    pub wait: Option<Duration>,
    /// Attempts refused unchecked during the wait before this one.
    pub unchecked: u32,
}

#[derive(Debug, Default)]
struct Counts {
    counts: HashMap<Key, Count>,
    /// Pairs that signed in since the server started (spec, item 23).
    proven: HashSet<(String, Origin)>,
}

/// Refused staff sign-ins by login and origin, in memory.
#[derive(Debug)]
pub struct SignInGuard {
    counts: Mutex<Counts>,
    /// Refusals that cost a pair nothing.
    free: AtomicU32,
    /// Held by a machine while its password is checked.
    turn: Mutex<()>,
}

impl Default for SignInGuard {
    fn default() -> Self {
        Self {
            counts: Mutex::default(),
            free: AtomicU32::new(FREE_FOR_PAIR),
            turn: Mutex::default(),
        }
    }
}

/// The login as a counting key: no account has an empty login or one past [`MAX_LOGIN`],
/// so those share one key and a long form field cannot fill memory.
fn counted_login(login: &str) -> &str {
    if login.len() <= MAX_LOGIN { login } else { "" }
}

/// What an origin is counted under: a home has a whole range of IPv6 addresses, which count
/// as one.
fn place(origin: Origin) -> Origin {
    origin.map(|address| match address {
        IpAddr::V6(address) => IpAddr::V6(Ipv6Addr::from(u128::from(address) >> 64 << 64)),
        address @ IpAddr::V4(_) => address,
    })
}

/// Leaves room in `counts` for those of `keys` that are new, when there are as many as are
/// followed: what is forgotten goes first, and then the smallest count, the oldest of its size.
fn make_room(counts: &mut HashMap<Key, Count>, keys: &[Key], now: Instant) {
    let over = |counts: &HashMap<Key, Count>| {
        let new = keys.iter().filter(|key| !counts.contains_key(key)).count();
        counts.len() + new > MAX_FOLLOWED
    };
    if !over(counts) {
        return;
    }
    counts.retain(|key, count| !count.forgotten(key, now));
    while over(counts) {
        let least = counts
            .iter()
            .filter(|(key, _)| !keys.contains(key))
            .min_by_key(|(_, count)| (count.refusals, count.last))
            .map(|(key, _)| key.clone());
        let Some(least) = least else { return };
        counts.remove(&least);
    }
}

fn keys(login: &str, origin: Origin, proven: bool) -> Vec<Key> {
    let login = counted_login(login).to_owned();
    if proven {
        return vec![Key::Pair(login, origin)];
    }
    vec![
        Key::Origin(origin),
        Key::Login(login.clone()),
        Key::Pair(login, origin),
    ]
}

impl SignInGuard {
    /// Starts the waits where `other` does.
    pub fn wait_as(&self, other: &Self) {
        self.free
            .store(other.free.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    /// Starts a wait at the `wrong`th refusal of a pair (spec, item 22). The counts already
    /// kept go on under the new number.
    pub fn wait_after(&self, wrong: u32) {
        self.free.store(wrong.saturating_sub(1), Ordering::Relaxed);
    }

    fn free(&self, key: &Key) -> u32 {
        key.free(self.free.load(Ordering::Relaxed))
    }

    fn lock(&self) -> MutexGuard<'_, Counts> {
        // A poisoned lock only means a request panicked mid-update of one count.
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn of a machine, to be held from its attempt to its answer. An attempt counts
    /// before its password is checked, so many machines of one login that come back at the
    /// same moment would earn a wait with the right password; one after the other, each takes
    /// its count back before the next one counts.
    pub fn turn(&self) -> MutexGuard<'_, ()> {
        // The lock protects no data, so a panic of the one before leaves nothing broken.
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts an attempt for `login` from `origin` at `now`, before its password is checked,
    /// so that parallel attempts cannot all be checked before the first refusal counts.
    ///
    /// # Errors
    ///
    /// The time left to wait, when the attempt must be refused unchecked.
    pub fn attempt(&self, login: &str, origin: Origin, now: Instant) -> Result<Counted, Duration> {
        let mut guard = self.lock();
        let state = &mut *guard;
        let origin = place(origin);
        let pair = (counted_login(login).to_owned(), origin);
        let keys = keys(login, origin, state.proven.contains(&pair));
        let pair = Key::Pair(pair.0, pair.1);

        let left = keys
            .iter()
            .filter_map(|key| state.counts.get(key))
            .map(|count| count.until.saturating_duration_since(now))
            .max()
            .unwrap_or_default();
        if !left.is_zero() {
            if let Some(count) = state.counts.get_mut(&pair) {
                count.unchecked = count.unchecked.saturating_add(1);
            }
            return Err(left);
        }

        make_room(&mut state.counts, &keys, now);
        let mut counted = Counted {
            refusals: 1,
            wait: None,
            unchecked: 0,
        };
        for key in keys {
            let free = self.free(&key);
            let is_pair = key == pair;
            let fresh = Count {
                refusals: 0,
                first: now,
                last: now,
                until: now,
                unchecked: 0,
            };
            let count = state.counts.entry(key.clone()).or_insert(fresh);
            if count.forgotten(&key, now) {
                *count = fresh;
            }
            count.refusals = count.refusals.saturating_add(1);
            count.last = now;
            let wait = wait_after(count.refusals, free);
            if let Some(wait) = wait {
                count.until = now + wait;
            }
            counted.wait = counted.wait.max(wait);
            if is_pair {
                counted.refusals = count.refusals;
                counted.unchecked = std::mem::take(&mut count.unchecked);
            }
        }
        Ok(counted)
    }

    /// Takes back the count of an attempt whose password was not refused: a sign-in, a
    /// disabled account, or storage that could not answer (spec, item 21).
    fn uncount(&self, state: &mut Counts, login: &str, origin: Origin, now: Instant) {
        let origin = place(origin);
        let pair = (counted_login(login).to_owned(), origin);
        for key in keys(login, origin, state.proven.contains(&pair)) {
            let free = self.free(&key);
            if let Some(count) = state.counts.get_mut(&key) {
                count.refusals = count.refusals.saturating_sub(1);
                // The wait this attempt started goes with it; an earlier one had ended,
                // or the attempt would not have been checked.
                if wait_after(count.refusals.saturating_add(1), free).is_some() {
                    count.until = now;
                }
                if count.refusals == 0 {
                    state.counts.remove(&key);
                }
            }
        }
    }

    /// The attempt counted for `login` from `origin` was not a refused password.
    pub fn not_refused(&self, login: &str, origin: Origin, now: Instant) {
        self.uncount(&mut self.lock(), login, origin, now);
    }

    /// `login` signed in from `origin`: the pair starts again from nothing and, from now
    /// on, answers only for its own count (spec, item 23).
    pub fn signed_in(&self, login: &str, origin: Origin, now: Instant) {
        let mut guard = self.lock();
        let state = &mut *guard;
        self.uncount(state, login, origin, now);
        let pair = (counted_login(login).to_owned(), place(origin));
        state.counts.remove(&Key::Pair(pair.0.clone(), pair.1));
        if state.proven.len() < MAX_FOLLOWED {
            state.proven.insert(pair);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the guard takes an origin, which a listener may not know"
    )]
    fn origin(last: u8) -> Origin {
        Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, last)))
    }

    const fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Refuses `login` from `origin` until a wait starts, and returns that wait.
    fn refuse_until_wait(guard: &SignInGuard, login: &str, from: Origin, now: Instant) -> Duration {
        loop {
            match guard.attempt(login, from, now) {
                Ok(Counted {
                    wait: Some(wait), ..
                }) => return wait,
                Ok(_) => {}
                Err(left) => panic!("already waiting {left:?}"),
            }
        }
    }

    #[test]
    fn four_refusals_are_free_and_the_fifth_starts_half_a_minute() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        for nth in 1..=4 {
            let counted = guard.attempt("ana", origin(1), start).unwrap();
            assert_eq!((counted.refusals, counted.wait), (nth, None));
        }
        let fifth = guard.attempt("ana", origin(1), start).unwrap();
        assert_eq!((fifth.refusals, fifth.wait), (5, Some(seconds(30))));
        assert_eq!(guard.attempt("ana", origin(1), start), Err(seconds(30)));
        assert_eq!(
            guard.attempt("ana", origin(1), start + seconds(29)),
            Err(seconds(1))
        );
    }

    #[test]
    fn the_library_chooses_how_many_refusals_start_a_wait() {
        let start = Instant::now();
        for (wrong, from) in [(1, 1), (3, 2), (30, 3)] {
            let guard = SignInGuard::default();
            guard.wait_after(wrong);
            for _ in 1..wrong {
                let counted = guard.attempt("ana", origin(from), start).unwrap();
                assert_eq!(counted.wait, None, "{wrong}");
            }
            let last = guard.attempt("ana", origin(from), start).unwrap();
            assert_eq!((last.refusals, last.wait), (wrong, Some(seconds(30))));
        }
    }

    #[test]
    fn the_wait_doubles_up_to_fifteen_minutes() {
        let guard = SignInGuard::default();
        let mut now = Instant::now();
        let mut waits = vec![refuse_until_wait(&guard, "ana", origin(1), now)];
        for _ in 0..7 {
            now += *waits.last().unwrap();
            waits.push(guard.attempt("ana", origin(1), now).unwrap().wait.unwrap());
        }
        let expected = [30, 60, 120, 240, 480, 900, 900, 900].map(seconds);
        assert_eq!(waits, expected);
    }

    #[test]
    fn an_attempt_during_a_wait_neither_counts_nor_extends_it() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        refuse_until_wait(&guard, "ana", origin(1), start);
        for second in 1..30 {
            assert!(
                guard
                    .attempt("ana", origin(1), start + seconds(second))
                    .is_err()
            );
        }
        let next = guard
            .attempt("ana", origin(1), start + seconds(30))
            .unwrap();
        assert_eq!((next.refusals, next.unchecked), (6, 29));
        assert_eq!(next.wait, Some(seconds(60)));
    }

    #[test]
    fn a_sign_in_after_the_wait_starts_the_pair_again() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        refuse_until_wait(&guard, "ana", origin(1), start);
        let after = start + seconds(30);
        guard.attempt("ana", origin(1), after).unwrap();
        guard.signed_in("ana", origin(1), after);
        let counted = guard.attempt("ana", origin(1), after).unwrap();
        assert_eq!((counted.refusals, counted.wait), (1, None));
    }

    #[test]
    fn an_attempt_that_was_not_a_refused_password_is_taken_back() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        for _ in 0..4 {
            guard.attempt("ana", origin(1), start).unwrap();
        }
        // The fifth would start a wait, but storage could not answer.
        guard.attempt("ana", origin(1), start).unwrap();
        guard.not_refused("ana", origin(1), start);
        let again = guard.attempt("ana", origin(1), start).unwrap();
        assert_eq!((again.refusals, again.wait), (5, Some(seconds(30))));
    }

    #[test]
    fn a_pair_is_forgotten_after_fifteen_quiet_minutes() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        refuse_until_wait(&guard, "ana", origin(1), start);
        let quiet = start + seconds(30) + MEMORY;
        let counted = guard.attempt("ana", origin(1), quiet).unwrap();
        assert_eq!((counted.refusals, counted.wait), (1, None));
    }

    #[test]
    fn other_logins_and_origins_do_not_share_a_pair() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        refuse_until_wait(&guard, "ana", origin(1), start);
        assert!(guard.attempt("ana", origin(2), start).is_ok());
        assert!(guard.attempt("leo", origin(1), start).is_ok());
    }

    #[test]
    fn many_origins_guessing_one_login_make_new_origins_wait() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        // Four free refusals from each of five origins: twenty for the login alone.
        for from in 1..=5 {
            for _ in 0..4 {
                guard.attempt("ana", origin(from), start).unwrap();
            }
        }
        assert_eq!(guard.attempt("ana", origin(9), start), Err(seconds(30)));
        assert!(guard.attempt("leo", origin(9), start).is_ok());
    }

    #[test]
    fn one_origin_guessing_many_logins_waits_for_every_login() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        for login in ["a", "b", "c", "d", "e"] {
            for _ in 0..4 {
                guard.attempt(login, origin(1), start).unwrap();
            }
        }
        assert_eq!(guard.attempt("ana", origin(1), start), Err(seconds(30)));
        assert!(guard.attempt("ana", origin(2), start).is_ok());
    }

    #[test]
    fn guessing_from_elsewhere_does_not_keep_a_proven_desk_out() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        guard.attempt("ana", origin(1), start).unwrap();
        guard.signed_in("ana", origin(1), start);
        for from in 2..=6 {
            for _ in 0..4 {
                guard.attempt("ana", origin(from), start).unwrap();
            }
        }
        assert!(guard.attempt("ana", origin(7), start).is_err());
        let own = guard.attempt("ana", origin(1), start).unwrap();
        assert_eq!((own.refusals, own.wait), (1, None));
    }

    #[test]
    fn the_counts_of_one_side_are_forgotten_fifteen_minutes_after_the_first() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        for from in 1..=5 {
            for _ in 0..4 {
                guard.attempt("ana", origin(from), start).unwrap();
            }
        }
        assert!(guard.attempt("ana", origin(9), start + MEMORY).is_ok());
    }

    #[test]
    fn logins_no_account_can_have_share_one_key() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        let long = "x".repeat(MAX_LOGIN + 1);
        let longer = "y".repeat(MAX_LOGIN + 2);
        for _ in 0..5 {
            guard.attempt(&long, origin(1), start).unwrap();
        }
        assert!(guard.attempt(&longer, origin(1), start).is_err());
        assert!(guard.attempt("", origin(1), start).is_err());
    }

    #[test]
    fn a_full_table_keeps_counting_the_keys_it_follows() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        let mut followed = 0_usize;
        let mut from = 0_u32;
        while followed < MAX_FOLLOWED {
            let address = Some(IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + from)));
            guard
                .attempt(&format!("login-{from}"), address, start)
                .unwrap();
            from += 1;
            followed = guard.lock().counts.len();
        }
        guard.attempt("new", origin(1), start).unwrap();
        assert_eq!(guard.lock().counts.len(), MAX_FOLLOWED);
        // Once the old keys are forgotten, new ones are followed again.
        let later = start + MEMORY;
        refuse_until_wait(&guard, "new", origin(1), later);
        assert!(guard.attempt("new", origin(1), later).is_err());
    }

    /// As many keys as are followed, each refused `times`.
    fn full(times: u32, start: Instant) -> SignInGuard {
        let guard = SignInGuard::default();
        for login in 0..u32::try_from(MAX_FOLLOWED / 3 + 1).unwrap() {
            let address = Some(IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + login)));
            for _ in 0..times {
                guard
                    .attempt(&format!("login-{login}"), address, start)
                    .unwrap();
            }
        }
        assert!(guard.lock().counts.len() >= MAX_FOLLOWED - 1);
        guard
    }

    #[test]
    fn a_full_table_follows_whoever_comes_next() {
        let start = Instant::now();
        for times in [1, 2] {
            let guard = full(times, start);
            let next = start + seconds(1);
            for _ in 0..FREE_FOR_PAIR {
                assert_eq!(guard.attempt("ana", origin(1), next).unwrap().wait, None);
            }
            let fifth = guard.attempt("ana", origin(1), next).unwrap();
            assert_eq!((fifth.refusals, fifth.wait), (5, Some(FIRST_WAIT)));

            // The login alone, from many places, and one place, for many logins.
            let guard = full(times, start);
            for from in 0..FREE_FOR_ONE_SIDE {
                let from = origin(u8::try_from(from).unwrap());
                assert_eq!(guard.attempt("rui", from, next).unwrap().wait, None);
            }
            assert!(
                guard
                    .attempt("rui", origin(200), next)
                    .unwrap()
                    .wait
                    .is_some()
            );
            for login in 0..FREE_FOR_ONE_SIDE {
                let login = format!("other-{login}");
                assert_eq!(guard.attempt(&login, origin(201), next).unwrap().wait, None);
            }
            assert!(
                guard
                    .attempt("last", origin(201), next)
                    .unwrap()
                    .wait
                    .is_some()
            );
            assert!(guard.lock().counts.len() <= MAX_FOLLOWED);
        }
    }

    #[test]
    fn the_addresses_of_one_ipv6_network_are_one_origin() {
        let guard = SignInGuard::default();
        let start = Instant::now();
        let from = |network: u16, host: u16| {
            let address = Ipv6Addr::new(0x2001, 0xdb8, 0, network, 0, 0, 0, host);
            Some(IpAddr::V6(address))
        };
        for host in 0..5 {
            guard.attempt("ana", from(1, host), start).unwrap();
        }
        assert!(guard.attempt("ana", from(1, 99), start).is_err());
        assert!(guard.attempt("ana", from(2, 1), start).is_ok());
        // A sign-in from one address answers for the network too.
        guard.signed_in("rui", from(3, 1), start);
        assert!(guard.attempt("rui", from(3, 2), start).is_ok());
    }
}
