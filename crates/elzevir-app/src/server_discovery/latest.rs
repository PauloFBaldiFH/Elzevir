// SPDX-License-Identifier: GPL-3.0-or-later
//! The starting list as the project keeps it now, for a library whose version came with an
//! older one (docs/specs/catalog/copy-cataloging.md, items 40e and 40f).

use std::collections::BTreeSet;

use jiff::ToSpan;
use jiff::civil::Date;

use super::{StartingList, server_key};
use crate::source_servers::ServerEntry;

/// Where the project publishes the list.
pub const LATEST_LIST: &str = "https://raw.githubusercontent.com/PauloFBaldiFH/Elzevir/main/data/elzevir/starting-servers.json";

/// How long a server of the list is called new, in days.
const NEW_FOR: i32 = 90;

/// Why the latest list was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatestProblem {
    /// The site did not answer.
    NoResponse,
    /// The site answered with this HTTP status.
    Status(u16),
    /// What came is no starting list.
    Unreadable,
}

/// Port: the starting list as the project publishes it.
pub trait LatestList: Send + Sync {
    /// Reads [`LATEST_LIST`].
    ///
    /// # Errors
    ///
    /// [`LatestProblem`] when it was not read.
    fn latest(&self) -> Result<StartingList, LatestProblem>;
}

/// How many servers entered `list` in the last three months before `today` and are not
/// among those the library has.
#[must_use]
pub fn newcomers<'a>(
    list: &StartingList,
    library: impl IntoIterator<Item = &'a ServerEntry>,
    today: Date,
) -> usize {
    let here: BTreeSet<String> = library.into_iter().map(server_key).collect();
    let since = today.saturating_sub(NEW_FOR.days());
    let lines = list.read.lines.iter().zip(&list.evidence);
    lines
        .filter(|(_, evidence)| evidence.added.is_some_and(|day| day >= since))
        .filter_map(|(line, _)| line.entry.as_ref().ok())
        .filter(|entry| !here.contains(&server_key(entry)))
        .count()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::super::directory::z3950;
    use super::super::{Evidence, read_starting_list, write_starting_list};
    use super::*;

    /// Item 40e.
    #[test]
    fn the_new_ones_entered_lately_and_are_not_here() {
        let server = |name: &str, added| {
            let evidence = Evidence {
                published: "https://a.example/list".to_owned(),
                checked: Some(date(2026, 12, 5)),
                added,
                missed: Vec::new(),
            };
            (
                z3950(name, "z3950.example.org", 210, name).unwrap(),
                evidence,
            )
        };
        let servers = [
            server("first", None),
            server("old", Some(date(2026, 8, 5))),
            server("new", Some(date(2026, 12, 5))),
            server("here", Some(date(2026, 12, 5))),
        ];
        let list = read_starting_list(&write_starting_list(&servers)).unwrap();
        let here = [&servers[3].0];
        assert_eq!(newcomers(&list, here, date(2026, 12, 25)), 1);
        assert_eq!(newcomers(&list, here, date(2027, 6, 1)), 0);
    }
}
