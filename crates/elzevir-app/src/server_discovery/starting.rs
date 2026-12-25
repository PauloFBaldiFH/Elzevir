// SPDX-License-Identifier: GPL-3.0-or-later
//! The starting list: public servers that come with Elzevir, none of them chosen, each with
//! where it was published and when it last answered
//! (docs/specs/catalog/copy-cataloging.md, items 40 and 40a).

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::server_key;
use crate::source_servers::{ListRead, ListUnreadable, ServerEntry, compact, read_list};

/// The list that comes with this version.
const FILE: &str = include_str!("../../../../data/elzevir/starting-servers.json");
/// What the file says of itself.
const ABOUT: &str = "Public servers offered to a new library, none of them chosen. Written by the command \
                     starting-servers: see docs/specs/catalog/copy-cataloging.md, item 40.";

/// What is known of a server of the starting list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Evidence {
    /// Where its address was published.
    pub published: String,
    /// The day it last found a record and sent it. Every server that comes with Elzevir has
    /// one; a server only collected has none yet.
    pub checked: Option<jiff::civil::Date>,
    /// The day it entered the list. Absent in the servers of the first list.
    pub added: Option<jiff::civil::Date>,
    /// The days it was asked since then and could not be used, one for each month
    /// (item 40c).
    #[serde(default)]
    pub missed: Vec<jiff::civil::Date>,
}

/// The starting list, as a file of servers with what is known of each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartingList {
    /// Its servers, read as those of any other file.
    pub read: ListRead,
    /// What is known of each line of `read`, in the same order.
    pub evidence: Vec<Evidence>,
}

#[derive(Deserialize)]
struct Lines {
    servers: Vec<Evidence>,
}

/// The starting list of this version.
///
/// # Errors
///
/// [`ListUnreadable`] when the file is no starting list, which a test rules out.
pub fn starting_list() -> Result<StartingList, ListUnreadable> {
    read_starting_list(FILE)
}

/// Reads a starting list written by [`write_starting_list`].
///
/// # Errors
///
/// [`ListUnreadable`] when `text` is no starting list.
pub fn read_starting_list(text: &str) -> Result<StartingList, ListUnreadable> {
    let mut read = read_list(text.as_bytes())?;
    // What is known of a server is no setting of it.
    read.unknown.clear();
    let lines: Lines = serde_json::from_str(text)
        .map_err(|error| ListUnreadable::Broken(u64::try_from(error.line()).unwrap_or(u64::MAX)))?;
    Ok(StartingList {
        read,
        evidence: lines.servers,
    })
}

/// `servers` as the file of the starting list, by country and then by name. The same
/// servers give the same file, whatever their order.
#[must_use]
pub fn write_starting_list(servers: &[(ServerEntry, Evidence)]) -> String {
    let mut servers: Vec<_> = servers.iter().collect();
    servers.sort_by_cached_key(|(entry, _)| {
        let country = entry.country.clone();
        (
            country.is_none(),
            country,
            entry.name.to_lowercase(),
            server_key(entry),
        )
    });
    let lines: Vec<Value> = servers
        .into_iter()
        .map(|(entry, evidence)| {
            let written: Vec<Map<String, Value>> =
                serde_json::from_str(&compact(&[entry])).unwrap_or_default();
            let mut line = written.into_iter().next().unwrap_or_default();
            line.insert("published".to_owned(), evidence.published.clone().into());
            for (key, day) in [("checked", evidence.checked), ("added", evidence.added)] {
                if let Some(day) = day {
                    line.insert(key.to_owned(), day.to_string().into());
                }
            }
            if !evidence.missed.is_empty() {
                let days: Vec<Value> = evidence
                    .missed
                    .iter()
                    .map(|day| day.to_string().into())
                    .collect();
                line.insert("missed".to_owned(), days.into());
            }
            line.into()
        })
        .collect();
    format!("{:#}\n", json!({ "about": ABOUT, "servers": lines }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::source_servers::{ServerAccess, ServerState};

    /// Item 40.
    #[test]
    fn the_list_that_comes_with_elzevir_is_as_its_command_writes_it() {
        let list = starting_list().unwrap();
        assert_eq!(list.read.lines.len(), list.evidence.len());
        let mut servers: Vec<(ServerEntry, Evidence)> = Vec::new();
        for (line, evidence) in list.read.lines.iter().zip(&list.evidence) {
            let entry = line.entry.clone().unwrap();
            assert_eq!(
                entry.state,
                ServerState::Listed,
                "none is chosen: {}",
                line.name
            );
            assert!(
                !entry.needs_password() && !entry.own_network,
                "{}",
                line.name
            );
            assert!(evidence.published.starts_with("https://"), "{}", line.name);
            assert!(evidence.checked.is_some(), "{}", line.name);
            if let ServerAccess::Z3950(z3950) = &entry.access {
                assert!(z3950.host.contains('.'), "{}", line.name);
            }
            servers.push((entry, evidence.clone()));
        }
        let keys: BTreeSet<String> = servers.iter().map(|(entry, _)| server_key(entry)).collect();
        assert_eq!(keys.len(), servers.len(), "each server is there once");
        servers.reverse();
        assert_eq!(write_starting_list(&servers), FILE);
    }

    /// Item 40c.
    #[test]
    fn the_months_a_server_missed_are_kept_in_the_file() {
        let list = starting_list().unwrap();
        let entry = list.read.lines[0].entry.clone().unwrap();
        let evidence = Evidence {
            added: Some(jiff::civil::date(2026, 10, 5)),
            missed: vec![
                jiff::civil::date(2026, 11, 5),
                jiff::civil::date(2026, 12, 5),
            ],
            ..list.evidence[0].clone()
        };
        let written = write_starting_list(&[(entry.clone(), evidence.clone())]);
        let again = read_starting_list(&written).unwrap();
        assert_eq!(again.read.lines[0].entry, Ok(entry));
        assert_eq!(again.evidence, [evidence]);
    }
}
