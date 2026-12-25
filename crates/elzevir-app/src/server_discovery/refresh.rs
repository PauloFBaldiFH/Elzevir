// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeping the starting list up to date: what one round of checks makes of it
//! (docs/specs/catalog/copy-cataloging.md, items 40b to 40d).

use jiff::civil::Date;

use super::{Evidence, Verdict};
use crate::source_servers::ServerEntry;

/// A server leaves the list when it misses the checks of this many months, with none
/// answered between them.
pub const MOST_MISSED: usize = 3;

/// A server that was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The server.
    pub entry: ServerEntry,
    /// What was known of it before.
    pub evidence: Evidence,
    /// What its check said.
    pub verdict: Verdict,
}

/// The starting list after a round.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Refreshed {
    /// The servers of the new list, with what is known of each.
    pub servers: Vec<(ServerEntry, Evidence)>,
    /// The names of the candidates that entered.
    pub entered: Vec<String>,
    /// The servers of the list that were not usable and stay for now.
    pub missed: Vec<Asked>,
    /// The servers that left the list.
    pub left: Vec<Asked>,
}

/// Fewer than half of the servers of the list could be used, which says more about the
/// connection of who asked than about them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("only {usable} of the {asked} servers of the list answered: the list stays as it is")]
pub struct RoundDoubtful {
    /// The servers of the list that could be used.
    pub usable: usize,
    /// The servers of the list.
    pub asked: usize,
}

/// The list after the servers of `list` and the `candidates` were asked on `day`. A
/// candidate enters only when it can be used, under a name that no other has.
///
/// # Errors
///
/// [`RoundDoubtful`] when most of the list did not answer.
pub fn refresh(
    day: Date,
    list: Vec<Asked>,
    candidates: Vec<Asked>,
) -> Result<Refreshed, RoundDoubtful> {
    let asked = list.len();
    let usable = list.iter().filter(|one| one.verdict.is_usable()).count();
    if usable.saturating_mul(2) < asked {
        return Err(RoundDoubtful { usable, asked });
    }
    let mut new = Refreshed::default();
    for mut one in list {
        if one.verdict.is_usable() {
            new.servers.push((one.entry, answered(one.evidence, day)));
            continue;
        }
        miss(&mut one.evidence, day);
        if one.evidence.missed.len() >= MOST_MISSED {
            new.left.push(one);
        } else {
            new.servers.push((one.entry.clone(), one.evidence.clone()));
            new.missed.push(one);
        }
    }
    for one in candidates {
        if one.verdict.is_usable() {
            let taken = |name: &str| new.servers.iter().any(|(other, _)| other.name == name);
            let name = one.entry.free_name(taken);
            new.entered.push(name.clone());
            let entry = ServerEntry { name, ..one.entry };
            let evidence = Evidence {
                added: Some(day),
                ..answered(one.evidence, day)
            };
            new.servers.push((entry, evidence));
        }
    }
    Ok(new)
}

/// `evidence` of a server that sent a record on `day`.
fn answered(evidence: Evidence, day: Date) -> Evidence {
    Evidence {
        checked: Some(day),
        missed: Vec::new(),
        ..evidence
    }
}

/// Writes that a server was not usable on `day`. A second round of one month says nothing
/// new.
fn miss(evidence: &mut Evidence, day: Date) {
    let month = |date: Date| (date.year(), date.month());
    if evidence.missed.last().copied().map(month) != Some(month(day)) {
        evidence.missed.push(day);
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::super::directory::z3950;
    use super::*;
    use crate::server_discovery::Useless;

    const GONE: Verdict = Verdict::Useless(Useless::FindsNothing);

    fn asked(name: &str, missed: &[Date], verdict: Verdict) -> Asked {
        Asked {
            entry: z3950(name, "z3950.example.org", 210, name).unwrap(),
            evidence: Evidence {
                published: "https://a.example/list".to_owned(),
                checked: Some(date(2026, 9, 5)),
                added: None,
                missed: missed.to_vec(),
            },
            verdict,
        }
    }

    /// Item 40c.
    #[test]
    fn a_server_leaves_after_three_months_without_an_answer() {
        let (october, november) = (date(2026, 10, 5), date(2026, 11, 5));
        let list = vec![
            asked("well", &[october, november], Verdict::Ready),
            asked("new to fail", &[], GONE),
            asked("gone", &[october, november], GONE),
        ];
        let new = refresh(date(2026, 12, 5), list, Vec::new());
        assert!(matches!(
            new,
            Err(RoundDoubtful {
                usable: 1,
                asked: 3
            })
        ));

        let list = vec![
            asked("well", &[october, november], Verdict::Ready),
            asked("well too", &[], Verdict::Ready),
            asked("new to fail", &[], GONE),
            asked("gone", &[october, november], GONE),
        ];
        let new = refresh(date(2026, 12, 5), list, Vec::new()).unwrap();
        let names: Vec<_> = new.servers.iter().map(|(one, _)| &*one.name).collect();
        assert_eq!(names, ["well", "well too", "new to fail"]);
        assert_eq!(new.servers[0].1.checked, Some(date(2026, 12, 5)));
        assert_eq!(
            new.servers[0].1.missed,
            [],
            "an answer starts the count again"
        );
        assert_eq!(new.servers[2].1.checked, Some(date(2026, 9, 5)));
        assert_eq!(new.servers[2].1.missed, [date(2026, 12, 5)]);
        assert_eq!(new.left[0].entry.name, "gone");
    }

    /// Item 40c: the round of a month may be repeated.
    #[test]
    fn two_rounds_of_one_month_count_once() {
        let list = vec![
            asked("well", &[], Verdict::Ready),
            asked("fails", &[date(2026, 11, 5), date(2026, 12, 5)], GONE),
        ];
        let new = refresh(date(2026, 12, 9), list, Vec::new()).unwrap();
        assert_eq!(new.servers[1].1.missed.len(), 2);
        assert!(new.left.is_empty());
    }

    /// Item 40b.
    #[test]
    fn only_a_candidate_that_can_be_used_enters() {
        let list = vec![asked("Library", &[], Verdict::Ready)];
        let candidates = vec![
            asked("Library", &[], Verdict::Ready),
            asked("Silent", &[], GONE),
        ];
        let new = refresh(date(2026, 12, 5), list, candidates).unwrap();
        assert_eq!(new.servers.len(), 2);
        assert_ne!(new.entered[0], "Library", "each has a name of its own");
        assert_eq!(new.servers[1].0.name, new.entered[0]);
        assert_eq!(new.servers[1].1.added, Some(date(2026, 12, 5)));
        assert_eq!(new.servers[0].1.added, None);
        assert!(new.missed.is_empty() && new.left.is_empty());
    }
}
