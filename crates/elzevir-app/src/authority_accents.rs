// SPDX-License-Identifier: GPL-3.0-or-later
//! Authorities that are one and were written twice because their accents came in two forms
//! (docs/specs/catalog/authority-merge.md, items 65 to 69): one letter with its accent, or the
//! letter followed by the accent. The two look the same on every screen.

use std::collections::{BTreeMap, BTreeSet};

use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::authority_duplicates::{AuthorityRow, DuplicateInput};
use crate::authority_merge::MergedPair;
use crate::authority_unlink::LinkedAuthority;

/// Two authorities with the same heading, letter by letter, in two forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccentPair {
    /// The one that goes.
    pub from: AuthorityRow,
    /// The one that stays.
    pub into: AuthorityRow,
}

impl AccentPair {
    /// The pair as the merge takes it; `None` for an agent and a subject, which are never
    /// paired.
    #[must_use]
    pub const fn merged(&self) -> Option<MergedPair> {
        match (self.from.authority, self.into.authority) {
            (LinkedAuthority::Agent(from), LinkedAuthority::Agent(into)) => {
                Some(MergedPair::Agents { from, into })
            }
            (LinkedAuthority::Subject(from), LinkedAuthority::Subject(into)) => {
                Some(MergedPair::Subjects { from, into })
            }
            _ => None,
        }
    }
}

/// What there is to join.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccentPlan {
    /// The pairs to join, by heading.
    pub joins: Vec<AccentPair>,
    /// The pairs something tells apart, a vocabulary or an identifier, which only a person
    /// can join.
    pub to_review: Vec<AccentPair>,
}

/// Finds the authorities of one class and kind whose headings are the same text once each
/// accent is joined to its letter. Case, punctuation and missing accents still tell two
/// headings apart, and so does the mark "Not the same".
#[must_use]
pub fn plan(input: &DuplicateInput) -> AccentPlan {
    let distinct: BTreeSet<_> = input.distinct.iter().map(|(a, b)| pair(*a, *b)).collect();
    let mut same: BTreeMap<(bool, u8, String), Vec<&AuthorityRow>> = BTreeMap::new();
    for row in &input.rows {
        let text = row.heading.nfc().collect();
        let (agent, _) = key(row.authority);
        same.entry((agent, row.kind, text)).or_default().push(row);
    }
    let mut plan = AccentPlan::default();
    for mut rows in same.into_values().filter(|rows| rows.len() > 1) {
        rows.sort_by_key(|row| {
            (
                !is_nfc(&row.heading),
                std::cmp::Reverse(row.works),
                key(row.authority),
            )
        });
        let mut kept: Vec<&AuthorityRow> = Vec::new();
        for row in rows {
            let others = || {
                kept.iter().filter(|other| {
                    other.heading != row.heading
                        && !distinct.contains(&pair(other.authority, row.authority))
                })
            };
            let found = |into: &AuthorityRow| AccentPair {
                from: row.clone(),
                into: into.clone(),
            };
            if let Some(into) = others().find(|other| alike(other, row)) {
                plan.joins.push(found(into));
                continue;
            }
            if let Some(into) = others().next() {
                plan.to_review.push(found(into));
            }
            kept.push(row);
        }
    }
    plan
}

/// Whether nothing but the heading tells the two apart: the vocabulary of a subject, or the
/// identifiers two agents carry.
fn alike(one: &AuthorityRow, other: &AuthorityRow) -> bool {
    match one.authority {
        LinkedAuthority::Subject(_) => one.source == other.source,
        LinkedAuthority::Agent(_) => {
            one.source.is_none() || other.source.is_none() || one.source == other.source
        }
    }
}

const fn key(authority: LinkedAuthority) -> (bool, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (true, id.0),
        LinkedAuthority::Subject(id) => (false, id.0),
    }
}

/// A pair in one order.
fn pair(one: LinkedAuthority, other: LinkedAuthority) -> ((bool, i64), (bool, i64)) {
    let (one, other) = (key(one), key(other));
    (one.min(other), one.max(other))
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentId, SubjectId};

    use super::*;

    const ONE: &str = "Araújo, Antônio Gonçalves";

    fn apart(text: &str) -> String {
        text.nfd().collect()
    }

    fn agent(id: i64, heading: &str, works: u64, source: Option<&str>) -> AuthorityRow {
        AuthorityRow {
            authority: LinkedAuthority::Agent(AgentId(id)),
            kind: 1,
            heading: heading.to_owned(),
            source: source.map(str::to_owned),
            works,
        }
    }

    fn subject(id: i64, heading: &str, source: Option<&str>) -> AuthorityRow {
        AuthorityRow {
            authority: LinkedAuthority::Subject(SubjectId(id)),
            ..agent(id, heading, 1, source)
        }
    }

    fn of(rows: Vec<AuthorityRow>) -> DuplicateInput {
        DuplicateInput {
            rows,
            ..DuplicateInput::default()
        }
    }

    fn ids(pairs: &[AccentPair]) -> Vec<(i64, i64)> {
        let id = |row: &AuthorityRow| key(row.authority).1;
        pairs.iter().map(|p| (id(&p.from), id(&p.into))).collect()
    }

    #[test]
    fn the_joined_form_stays_however_used_the_other_is() {
        let found = plan(&of(vec![
            agent(1, &apart(ONE), 9, None),
            agent(2, ONE, 1, Some("viaf:1")),
        ]));
        assert_eq!(ids(&found.joins), [(1, 2)]);
        assert!(found.to_review.is_empty());
        assert!(found.joins[0].merged().is_some());
    }

    #[test]
    fn three_forms_go_into_one() {
        let half = format!("{}ônio", "Arau\u{301}jo, Ant");
        let whole = "Araújo, Antônio";
        let rows = vec![
            agent(1, &apart(whole), 1, None),
            agent(2, &half, 5, None),
            agent(3, whole, 2, None),
        ];
        assert_eq!(ids(&plan(&of(rows)).joins), [(2, 3), (1, 3)]);
    }

    #[test]
    fn what_only_looks_alike_stays() {
        let mut other_kind = agent(6, &apart(ONE), 1, None);
        other_kind.kind = 2;
        let rows = vec![
            agent(1, ONE, 1, None),
            agent(2, "Araujo, Antonio Goncalves", 1, None),
            agent(3, &ONE.to_uppercase(), 1, None),
            agent(4, &format!("{ONE}."), 1, None),
            agent(5, &format!("{ONE}, 1950-"), 1, None),
            other_kind,
            subject(7, &apart(ONE), None),
        ];
        assert_eq!(plan(&of(rows)), AccentPlan::default());
    }

    #[test]
    fn what_tells_them_apart_waits_for_a_person() {
        let found = plan(&of(vec![
            agent(1, ONE, 1, Some("viaf:1")),
            agent(2, &apart(ONE), 1, Some("viaf:2")),
            subject(3, "História", Some("lcsh")),
            subject(4, &apart("História"), None),
        ]));
        assert!(found.joins.is_empty());
        assert_eq!(ids(&found.to_review), [(4, 3), (2, 1)]);
    }

    #[test]
    fn a_pair_marked_as_not_the_same_is_left_alone() {
        let mut input = of(vec![agent(1, ONE, 1, None), agent(2, &apart(ONE), 1, None)]);
        input.distinct = vec![(
            LinkedAuthority::Agent(AgentId(2)),
            LinkedAuthority::Agent(AgentId(1)),
        )];
        assert_eq!(plan(&input), AccentPlan::default());
    }
}
