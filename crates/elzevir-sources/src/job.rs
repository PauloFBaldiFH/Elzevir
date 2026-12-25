// SPDX-License-Identifier: GPL-3.0-or-later
//! Whose turn it is in a search (docs/specs/catalog/copy-cataloging.md, items 13 and 13a):
//! at most [`AT_ONCE`] servers at the same time, one of each host, and at most
//! [`AT_ONCE_OF_A_PROVIDER`] of each provider; and a [`Pace`] for all the searches together
//! (item 13b).

use std::net::IpAddr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use elzevir_app::source_search::{
    AT_ONCE, AT_ONCE_OF_A_PROVIDER, Stop, TOGETHER_TO_A_HOST, TOGETHER_TO_A_PROVIDER,
};

use crate::last_resort;

/// What the searches of the whole program are asking now, so that several people searching
/// at the same time are still courteous to each server (item 13b).
#[derive(Default)]
pub struct Pace {
    asked: Mutex<Vec<Place>>,
    ended: Condvar,
    /// The turns of the services asked last.
    pub(crate) last_resorts: last_resort::Turns,
}

impl Pace {
    fn asked(&self) -> MutexGuard<'_, Vec<Place>> {
        // Each change is one step, so a panic leaves the list whole.
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The places of a search, and the providers asked one server at a time.
pub(crate) struct Places {
    /// Where each server is, by its position.
    pub(crate) each: Vec<Place>,
    /// The places whose providers asked for less (item 18).
    pub(crate) slower: Vec<Place>,
}

impl Places {
    /// Whether the provider of `place` asked for less.
    fn is_slower(&self, place: &Place) -> bool {
        self.slower
            .iter()
            .any(|other| other.provider == place.provider)
    }
}

/// Second-level names that countries keep for registering others under, as `edu.br`. A name
/// under one of them belongs to whoever registered it, not to the one beside it.
const SHARED_SECOND_LEVELS: [&str; 16] = [
    "ac", "co", "com", "edu", "go", "gob", "gouv", "gov", "gv", "leg", "mil", "ne", "net", "nom",
    "or", "org",
];

/// Where a server is, for the sake of not asking the same computer twice at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    host: String,
    provider: String,
}

impl Place {
    /// The place of `host`.
    pub(crate) fn of(host: &str) -> Self {
        let host = host.trim_end_matches('.').to_lowercase();
        let provider = provider(&host);
        Self { host, provider }
    }
}

/// Who runs `host`, by its name: `z3950.example.edu` and `sru.example.edu` are one provider.
fn provider(host: &str) -> String {
    if host.parse::<IpAddr>().is_ok() {
        return host.to_owned();
    }
    let labels: Vec<&str> = host.split('.').collect();
    let kept = match labels.as_slice() {
        [.., second, country] if country.len() == 2 && SHARED_SECOND_LEVELS.contains(second) => 3,
        _ => 2,
    };
    let first = labels.len().saturating_sub(kept);
    labels.get(first..).unwrap_or(&labels).join(".")
}

/// What a worker does next.
enum Turn {
    /// Asks the server at this position.
    Ask(usize),
    /// Waits for another to end.
    Wait,
    /// Nothing is left to start.
    Over,
}

/// The servers still to ask and the ones being asked, by their position.
struct Turns<'a> {
    places: &'a Places,
    waiting: Vec<usize>,
    asked: Vec<usize>,
}

impl<'a> Turns<'a> {
    /// Nobody asked yet.
    fn of(places: &'a Places) -> Self {
        Self {
            places,
            waiting: (0..places.each.len()).collect(),
            asked: Vec::new(),
        }
    }

    /// The first server in the order of the list that may start now, while all the searches
    /// ask `together`.
    fn next(&mut self, together: &[Place]) -> Turn {
        if self.waiting.is_empty() {
            return Turn::Over;
        }
        let free = self
            .waiting
            .iter()
            .position(|server| self.may_start(*server, together));
        match free {
            Some(place) => {
                let server = self.waiting.remove(place);
                self.asked.push(server);
                Turn::Ask(server)
            }
            None => Turn::Wait,
        }
    }

    fn may_start(&self, server: usize, together: &[Place]) -> bool {
        let Some(place) = self.places.each.get(server) else {
            return true;
        };
        let own: Vec<&Place> = self
            .asked
            .iter()
            .filter_map(|other| self.places.each.get(*other))
            .collect();
        let of_provider = |other: &&Place| other.provider == place.provider;
        let provider = together.iter().filter(of_provider).count();
        let host = together.iter().filter(|other| other.host == place.host);
        self.asked.len() < AT_ONCE
            && own.iter().all(|other| other.host != place.host)
            && own.iter().copied().filter(of_provider).count() < AT_ONCE_OF_A_PROVIDER
            && host.count() < TOGETHER_TO_A_HOST
            && provider < TOGETHER_TO_A_PROVIDER
            && (provider == 0 || !self.places.is_slower(place))
    }
}

/// Calls `ask` for each of `places`, by its position, when its turn comes at the `pace` of
/// all the searches, until the last one or `stop`. Returns when nothing is being asked any
/// more.
pub(crate) fn each_in_turn(
    places: &Places,
    pace: &Arc<Pace>,
    stop: &Stop,
    ask: &(dyn Fn(usize) + Sync),
) {
    // Changed only by who holds the pace.
    let turns = Mutex::new(Turns::of(places));
    let turns = || turns.lock().unwrap_or_else(PoisonError::into_inner);
    let waiting = Arc::clone(pace);
    // Those that wait for another search hear of the stop at once.
    let _woken = stop.on_stop(move || {
        drop(waiting.asked());
        waiting.ended.notify_all();
    });
    let work = || {
        let mut together = pace.asked();
        loop {
            if stop.is_stopped() {
                return;
            }
            let turn = turns().next(&together);
            match turn {
                Turn::Over => return,
                Turn::Wait => {
                    together = pace
                        .ended
                        .wait(together)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                Turn::Ask(server) => {
                    let host = places.each.get(server);
                    together.extend(host.cloned());
                    drop(together);
                    // A panic would be a bug, and must not hold the turn of the servers after
                    // this one.
                    catch_unwind(AssertUnwindSafe(|| ask(server))).unwrap_or_default();
                    together = pace.asked();
                    if let Some(ended) = together.iter().position(|other| Some(other) == host) {
                        together.swap_remove(ended);
                    }
                    turns().asked.retain(|other| *other != server);
                    pace.ended.notify_all();
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..places.each.len().min(AT_ONCE) {
            scope.spawn(work);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_is_known_by_the_name_it_registered() {
        for (host, expected) in [
            ("z3950.example.edu", "example.edu"),
            ("Catalog.Example.EDU.", "example.edu"),
            ("example.edu", "example.edu"),
            ("sru.lib.example.ac.uk", "example.ac.uk"),
            ("z3950.example.edu.br", "example.edu.br"),
            ("z3950.example.br", "example.br"),
            ("localhost", "localhost"),
            ("192.0.2.7", "192.0.2.7"),
            ("2001:db8::7", "2001:db8::7"),
        ] {
            assert_eq!(Place::of(host).provider, expected, "{host}");
        }
    }

    /// Everything that may start, in order, with `ended` taken out first.
    fn start(turns: &mut Turns<'_>, ended: &[usize]) -> Vec<usize> {
        start_beside(turns, ended, &[])
    }

    /// As [`start`], while other searches ask `others`.
    fn start_beside(turns: &mut Turns<'_>, ended: &[usize], others: &[Place]) -> Vec<usize> {
        turns.asked.retain(|server| !ended.contains(server));
        let mut started = Vec::new();
        loop {
            let own = turns.asked.iter().map(|server| &turns.places.each[*server]);
            let together: Vec<Place> = own.chain(others).cloned().collect();
            match turns.next(&together) {
                Turn::Ask(server) => started.push(server),
                Turn::Wait | Turn::Over => return started,
            }
        }
    }

    #[test]
    fn a_server_waits_for_its_host_and_its_provider_and_no_other_waits_for_it() {
        let each: Vec<Place> = [
            "a.one.org",
            "a.one.org",
            "b.one.org",
            "c.one.org",
            "z.two.org",
            "z.three.org",
            "z.four.org",
            "z.five.org",
            "z.six.org",
        ]
        .into_iter()
        .map(Place::of)
        .collect();
        let mut places = Places {
            each,
            slower: Vec::new(),
        };
        let mut turns = Turns::of(&places);
        // 1 waits for the host of 0, and 3 for the provider of 0 and 2.
        assert_eq!(start(&mut turns, &[]), [0, 2, 4, 5, 6, 7]);
        assert_eq!(start(&mut turns, &[4]), [8]);
        assert_eq!(start(&mut turns, &[0]), [1]);
        assert_eq!(start(&mut turns, &[1, 2]), [3]);
        assert!(matches!(turns.next(&[]), Turn::Over));

        // Once one of its servers asked for less, a provider is asked one at a time (item 18).
        places.slower.push(Place::of("d.one.org"));
        assert_eq!(start(&mut Turns::of(&places), &[]), [0, 4, 5, 6, 7, 8]);
    }

    /// Item 13b.
    #[test]
    fn all_the_searches_together_keep_to_the_pace_of_each_server() {
        let place = Place::of;
        let mut places = Places {
            each: ["a.one.org", "b.one.org", "z.two.org"].map(place).to_vec(),
            slower: Vec::new(),
        };
        let beside = |places: &Places, others: &[&str]| {
            let others: Vec<Place> = others.iter().map(|host| Place::of(host)).collect();
            start_beside(&mut Turns::of(places), &[], &others)
        };
        assert_eq!(beside(&places, &["a.one.org"]), [0, 1, 2]);
        assert_eq!(beside(&places, &["a.one.org", "a.one.org"]), [1, 2]);
        let three = ["c.one.org", "d.one.org", "e.one.org"];
        assert_eq!(beside(&places, &three), [0, 2]);
        places.slower.push(place("a.one.org"));
        assert_eq!(beside(&places, &["c.one.org"]), [2]);
    }

    #[test]
    fn a_search_waits_for_another_one_and_a_stop_ends_the_wait() {
        let one = |host: &str| Places {
            each: vec![Place::of(host)],
            slower: vec![Place::of(host)],
        };
        let (first, second) = (one("a.one.org"), one("b.one.org"));
        let (pace, stop) = (Arc::new(Pace::default()), Stop::default());
        let asked = Mutex::new(Vec::new());
        each_in_turn(&first, &pace, &Stop::default(), &|_| {
            std::thread::scope(|scope| {
                let waiting = scope.spawn(|| {
                    each_in_turn(&second, &pace, &stop, &|_| asked.lock().unwrap().push("b"));
                });
                stop.stop();
                waiting.join().unwrap();
            });
        });
        assert!(asked.lock().unwrap().is_empty());
        // Nothing is left of either, so the next search starts.
        let go = Stop::default();
        each_in_turn(&second, &pace, &go, &|_| asked.lock().unwrap().push("b"));
        assert_eq!(asked.into_inner().unwrap(), ["b"]);
    }

    #[test]
    fn one_that_panics_holds_nobody() {
        let places = Places {
            each: vec![Place::of("a.example.org"); 3],
            slower: Vec::new(),
        };
        let asked = Mutex::new(Vec::new());
        each_in_turn(&places, &Arc::default(), &Stop::default(), &|server| {
            asked.lock().unwrap().push(server);
            assert_ne!(server, 0, "the simulated bug");
        });
        assert_eq!(asked.into_inner().unwrap(), [0, 1, 2]);
    }
}
