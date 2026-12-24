// SPDX-License-Identifier: GPL-3.0-or-later
//! Whose turn it is in a search (docs/specs/catalog/copy-cataloging.md, items 13 and 13a):
//! at most [`AT_ONCE`] servers at the same time, one of each host, and at most
//! [`AT_ONCE_OF_A_PROVIDER`] of each provider.

use std::net::IpAddr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Condvar, Mutex, PoisonError};

use elzevir_app::source_search::{AT_ONCE, AT_ONCE_OF_A_PROVIDER, Stop};

/// The places of a search, and the providers asked one server at a time.
pub(crate) struct Places {
    /// Where each server is, by its position.
    pub(crate) each: Vec<Place>,
    /// The places whose providers asked for less (item 18).
    pub(crate) slower: Vec<Place>,
}

impl Places {
    /// The most servers of the provider of `place` that may be asked at the same time.
    fn at_once(&self, place: &Place) -> usize {
        let slower = |other: &Place| other.provider == place.provider;
        if self.slower.iter().any(slower) {
            1
        } else {
            AT_ONCE_OF_A_PROVIDER
        }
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

    /// The first server in the order of the list that may start now.
    fn next(&mut self) -> Turn {
        if self.waiting.is_empty() {
            return Turn::Over;
        }
        let free = self
            .waiting
            .iter()
            .position(|server| self.may_start(*server));
        match free {
            Some(place) => {
                let server = self.waiting.remove(place);
                self.asked.push(server);
                Turn::Ask(server)
            }
            None => Turn::Wait,
        }
    }

    fn may_start(&self, server: usize) -> bool {
        let Some(place) = self.places.each.get(server) else {
            return true;
        };
        let now = || {
            self.asked
                .iter()
                .filter_map(|other| self.places.each.get(*other))
        };
        self.asked.len() < AT_ONCE
            && now().all(|other| other.host != place.host)
            && now()
                .filter(|other| other.provider == place.provider)
                .count()
                < self.places.at_once(place)
    }
}

/// Calls `ask` for each of `places`, by its position, when its turn comes, until the last
/// one or `stop`. Returns when nothing is being asked any more.
pub(crate) fn each_in_turn(places: &Places, stop: &Stop, ask: &(dyn Fn(usize) + Sync)) {
    let turns = Mutex::new(Turns::of(places));
    let ended = Condvar::new();
    let work = || {
        // Each change of the turns is one step, so a panic leaves them whole.
        let mut held = turns.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if stop.is_stopped() {
                return;
            }
            match held.next() {
                Turn::Over => return,
                Turn::Wait => held = ended.wait(held).unwrap_or_else(PoisonError::into_inner),
                Turn::Ask(server) => {
                    drop(held);
                    // A panic would be a bug, and must not hold the turn of the servers after
                    // this one.
                    catch_unwind(AssertUnwindSafe(|| ask(server))).unwrap_or_default();
                    held = turns.lock().unwrap_or_else(PoisonError::into_inner);
                    held.asked.retain(|other| *other != server);
                    ended.notify_all();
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
        turns.asked.retain(|server| !ended.contains(server));
        let mut started = Vec::new();
        while let Turn::Ask(server) = turns.next() {
            started.push(server);
        }
        started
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
        assert!(matches!(turns.next(), Turn::Over));

        // Once one of its servers asked for less, a provider is asked one at a time (item 18).
        places.slower.push(Place::of("d.one.org"));
        assert_eq!(start(&mut Turns::of(&places), &[]), [0, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn one_that_panics_holds_nobody() {
        let places = Places {
            each: vec![Place::of("a.example.org"); 3],
            slower: Vec::new(),
        };
        let asked = Mutex::new(Vec::new());
        each_in_turn(&places, &Stop::default(), &|server| {
            asked.lock().unwrap().push(server);
            assert_ne!(server, 0, "the simulated bug");
        });
        assert_eq!(asked.into_inner().unwrap(), [0, 1, 2]);
    }
}
