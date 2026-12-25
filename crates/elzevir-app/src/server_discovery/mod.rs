// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding servers to copy records from (docs/specs/catalog/copy-cataloging.md, items 36 to
//! 40): the addresses that directories publish, joined so that each server is there once,
//! and the few questions that tell whether one can be used.
//!
//! Nothing here opens a connection. An address that nobody published is never made up.

mod check;
mod directory;
mod latest;
mod refresh;
mod robots;
mod run;
mod starting;

use std::collections::{BTreeMap, BTreeSet};

pub use check::{MOST_SEARCHES, Reservation, Useless, Verdict, check};
pub use directory::{MAX_PAGE_SERVERS, read_directory};
pub use latest::{LATEST_LIST, LatestList, LatestProblem, newcomers};
pub use refresh::{Asked, MOST_MISSED, Refreshed, RoundDoubtful, refresh};
pub use robots::may_read;
pub use run::{
    Discovered, Discoveries, DiscoveryCommand, MAX_COUNTRIES, NextStep, Outcome, PAUSE, Progress,
    RunState, read_countries, take_step,
};
pub use starting::{
    Evidence, StartingList, read_starting_list, starting_list, write_starting_list,
};

use serde::{Deserialize, Serialize};

use crate::source_servers::{MAX_NAME_CHARS, ServerAccess, ServerEntry};

/// The pages of the directories that let a program read them: Z-BRARY, which keeps one page
/// for each letter.
#[must_use]
pub fn directory_pages() -> Vec<String> {
    ('b'..='w')
        .map(|letter| letter.to_string())
        .chain([String::new(), "x-z".to_owned()])
        .map(|page| format!("https://www.z-brary.com/{page}"))
        .collect()
}

/// Why the page of a directory was not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageProblem {
    /// Its site asks programs not to read it, or did not say whether they may.
    NotAllowed,
    /// The site did not answer.
    NoResponse,
    /// The site answered with this HTTP status.
    Status(u16),
}

/// Port: reads the page of a directory.
pub trait ServerDirectory: Send + Sync {
    /// The servers the page at `address` publishes.
    ///
    /// # Errors
    ///
    /// [`PageProblem`] when it was not read.
    fn published_at(&self, address: &str) -> Result<Vec<Published>, PageProblem>;
}

/// A server as one place publishes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    /// The server, listed and not in use, by the name that place gives it.
    pub entry: ServerEntry,
    /// The address of the page, or the name of the list.
    pub place: String,
}

/// A server, whatever the names and the places it was published under (item 37).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    /// The server.
    pub entry: ServerEntry,
    /// The names of the libraries it was published for.
    pub names: BTreeSet<String>,
    /// Where it was published.
    pub places: BTreeSet<String>,
}

/// What tells one server from another: the protocol, the kind of records, the host, the
/// port and the databases. The name does not, and neither does the case of a host or of a
/// database.
#[must_use]
pub fn server_key(entry: &ServerEntry) -> String {
    let (kind, records) = (entry.access.kind(), entry.records.as_str());
    format!("{kind} {records} {}", address_of(entry).to_lowercase())
}

/// The address of a server, as it is written.
fn address_of(entry: &ServerEntry) -> String {
    match &entry.access {
        ServerAccess::Sru(sru) => {
            let url = sru.url.trim_end_matches('/');
            url.split_once("://").map_or(url, |(_, rest)| rest).into()
        }
        ServerAccess::Z3950(z3950) => format!(
            "{}:{}/{}",
            z3950.host.trim_end_matches('.'),
            z3950.port,
            z3950.databases.join("+")
        ),
    }
}

/// The servers of `published`, each once and in the order of their addresses, without those
/// `known` already. The same servers in another order give the same answer.
#[must_use]
pub fn gather(published: Vec<Published>, known: &[ServerEntry]) -> Vec<Candidate> {
    let known: BTreeSet<String> = known.iter().map(server_key).collect();
    let mut found: BTreeMap<String, Candidate> = BTreeMap::new();
    for Published { entry, place } in published {
        let key = server_key(&entry);
        if known.contains(&key) {
            continue;
        }
        let candidate = found.entry(key).or_insert_with(|| Candidate {
            entry: entry.clone(),
            names: BTreeSet::new(),
            places: BTreeSet::new(),
        });
        // Of two ways of writing one address, the first of the alphabet stays.
        if address_of(&entry) < address_of(&candidate.entry) {
            candidate.entry = entry.clone();
        }
        candidate.names.insert(entry.name);
        candidate.places.insert(place);
    }
    found.into_values().map(named).collect()
}

/// `candidate` with the name of its library, or with its host when it is of several.
fn named(mut candidate: Candidate) -> Candidate {
    let mut names = candidate.names.iter();
    let name = match (names.next(), names.next()) {
        (Some(name), None) => name.chars().take(MAX_NAME_CHARS).collect(),
        _ => shared_name(&candidate.entry),
    };
    candidate.entry.name = name;
    candidate
}

/// The name of a server that several libraries share: its host.
#[must_use]
pub fn shared_name(entry: &ServerEntry) -> String {
    let host = match &entry.access {
        ServerAccess::Z3950(z3950) => &z3950.host,
        ServerAccess::Sru(sru) => host_of(&sru.url),
    };
    host.chars().take(MAX_NAME_CHARS).collect()
}

/// The host of an address, with its port.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

/// The country a host says it is in, by the end of its name: two capital letters.
#[must_use]
pub fn country_of(host: &str) -> Option<String> {
    let end = host.trim_end_matches('.').rsplit('.').next()?;
    match end.to_ascii_lowercase().as_str() {
        "uk" => Some("GB".to_owned()),
        // Names of the United States only, by their registries' rules.
        "edu" | "gov" | "mil" => Some("US".to_owned()),
        // Sold to anyone, wherever they are, or not a country.
        "io" | "co" | "tv" | "me" | "ai" | "eu" | "su" => None,
        letters if letters.len() == 2 && letters.bytes().all(|byte| byte.is_ascii_lowercase()) => {
            Some(letters.to_ascii_uppercase())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::directory::z3950;
    use super::*;

    fn published(name: &str, host: &str, base: &str, place: &str) -> Published {
        Published {
            entry: z3950(name, host, 210, base).unwrap(),
            place: place.to_owned(),
        }
    }

    /// Item 37.
    #[test]
    fn one_server_with_many_names_is_there_once() {
        let mut all = vec![
            published(
                "Kåge bibliotek",
                "z3950.example.se",
                "libr",
                "https://a.example/k",
            ),
            published(
                "Älmhults bibliotek",
                "Z3950.example.SE",
                "LIBR",
                "https://a.example/a",
            ),
            published(
                "Town Library",
                "opac.example.org",
                "innopac",
                "https://a.example/t",
            ),
            published(
                "Town Library",
                "opac.example.org",
                "maps",
                "https://a.example/t",
            ),
            published(
                "Already here",
                "here.example.org",
                "biblios",
                "https://a.example/a",
            ),
        ];
        let known = [z3950("Ours", "HERE.example.org", 210, "Biblios").unwrap()];
        let found = gather(all.clone(), &known);
        let names: Vec<_> = found.iter().map(|one| one.entry.name.as_str()).collect();
        assert_eq!(names, ["Town Library", "Town Library", "Z3950.example.SE"]);
        assert_eq!((found[2].names.len(), found[2].places.len()), (2, 2));
        all.reverse();
        assert_eq!(gather(all, &known), found, "the order does not matter");
    }

    #[test]
    fn a_host_says_its_country_only_when_its_name_does() {
        for (host, country) in [
            ("z3950.libris.kb.se", Some("SE")),
            ("library.example.ac.uk", Some("GB")),
            ("library.example.edu", Some("US")),
            ("biblioteca.example.gov.br", Some("BR")),
            ("nekls.example.io", None),
            ("catalog.example.org", None),
            ("192.0.2.7", None),
        ] {
            assert_eq!(country_of(host).as_deref(), country, "{host}");
        }
    }
}
