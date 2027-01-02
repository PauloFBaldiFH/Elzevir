// SPDX-License-Identifier: GPL-3.0-or-later
//! Authorities that no Work names, and deleting them (docs/specs/catalog/authority-merge.md,
//! items 20 and 23 to 27).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::authority_duplicates::folded;
use crate::authority_unlink::LinkedAuthority;

/// Rows shown on one page of the list (item 23).
pub const ROWS_PER_PAGE: usize = 100;

/// Most authorities one delete command names (item 25).
pub const MAX_DELETED: usize = 200;

/// An agent or a subject that no Work names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedAuthority {
    /// The authority.
    pub authority: LinkedAuthority,
    /// Its kind's stable code ([`elzevir_domain::catalog::AgentKind::code`] or
    /// [`elzevir_domain::catalog::SubjectKind::code`]).
    pub kind: u8,
    /// Its heading.
    pub heading: String,
    /// Its `row_version`, which the delete command sends back.
    pub version: i64,
    /// A subject's vocabulary code, when it has one.
    pub source: Option<String>,
    /// How many variant forms it keeps.
    pub variants: u64,
}

/// What the list shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnusedAuthorities {
    /// The unused authorities, in the list's order ([`sorted`]).
    pub rows: Vec<UnusedAuthority>,
    /// Those that have an authority record, each once, in a list of their own (items 24 and
    /// 77).
    pub recorded: Vec<UnusedAuthority>,
}

/// Puts the rows in the list's order: heading with accents and case folded, agents before
/// subjects of the same heading, then id (item 23).
#[must_use]
pub fn sorted(mut rows: Vec<UnusedAuthority>) -> Vec<UnusedAuthority> {
    rows.sort_by_cached_key(|row| {
        let (class, id) = match row.authority {
            LinkedAuthority::Agent(id) => (0, id.0),
            LinkedAuthority::Subject(id) => (1, id.0),
        };
        (folded(&row.heading), class, id)
    });
    rows
}

/// One authority to delete, as the page showed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedAuthority {
    /// The authority.
    pub authority: LinkedAuthority,
    /// The `row_version` the page read.
    pub version: i64,
    /// The heading the page showed, kept by the audit log.
    pub heading: String,
}

/// `catalog.delete_authorities`: unused authorities to delete, all or nothing (item 25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityDeletion {
    /// The authorities, each once.
    pub authorities: Vec<DeletedAuthority>,
    /// Whether their authority records go too, with the other authority each describes
    /// (item 77); without it, one that has a record is refused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with_records: bool,
}

impl AuthorityDeletion {
    /// A command for 1 to [`MAX_DELETED`] different authorities, or `None`.
    #[must_use]
    pub fn new(authorities: Vec<DeletedAuthority>) -> Option<Self> {
        let distinct: BTreeSet<_> = authorities
            .iter()
            .map(|deleted| match deleted.authority {
                LinkedAuthority::Agent(id) => (0, id.0),
                LinkedAuthority::Subject(id) => (1, id.0),
            })
            .collect();
        (!authorities.is_empty()
            && authorities.len() <= MAX_DELETED
            && distinct.len() == authorities.len())
        .then_some(Self {
            authorities,
            with_records: false,
        })
    }
}

impl AuthorityDeletion {
    /// The same, with the authority records of those that have one (item 77).
    #[must_use]
    pub fn and_records(self) -> Self {
        Self {
            with_records: true,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentId, SubjectId};

    use super::*;

    fn row(authority: LinkedAuthority, heading: &str) -> UnusedAuthority {
        UnusedAuthority {
            authority,
            kind: 1,
            heading: heading.to_owned(),
            version: 1,
            source: None,
            variants: 0,
        }
    }

    fn deleted(authority: LinkedAuthority) -> DeletedAuthority {
        DeletedAuthority {
            authority,
            version: 1,
            heading: "x".to_owned(),
        }
    }

    #[test]
    fn the_list_reads_by_heading_without_accents_or_case() {
        let rows = sorted(vec![
            row(LinkedAuthority::Subject(SubjectId(1)), "Zoologia"),
            row(LinkedAuthority::Subject(SubjectId(2)), "ávila, Rosa"),
            row(LinkedAuthority::Agent(AgentId(9)), "Ávila, Rosa"),
            row(LinkedAuthority::Agent(AgentId(3)), "Botelho, Ana"),
        ]);
        let order: Vec<_> = rows.iter().map(|row| row.authority).collect();
        assert_eq!(
            order,
            vec![
                LinkedAuthority::Agent(AgentId(9)),
                LinkedAuthority::Subject(SubjectId(2)),
                LinkedAuthority::Agent(AgentId(3)),
                LinkedAuthority::Subject(SubjectId(1)),
            ]
        );
    }

    #[test]
    fn a_delete_names_one_to_two_hundred_different_authorities() {
        assert!(AuthorityDeletion::new(Vec::new()).is_none());
        let agent = LinkedAuthority::Agent(AgentId(1));
        // An agent and a subject may share an id: they are different authorities.
        let subject = LinkedAuthority::Subject(SubjectId(1));
        assert!(AuthorityDeletion::new(vec![deleted(agent), deleted(subject)]).is_some());
        assert!(AuthorityDeletion::new(vec![deleted(agent), deleted(agent)]).is_none());
        let most: Vec<_> = (1..=200)
            .map(|id| deleted(LinkedAuthority::Agent(AgentId(id))))
            .collect();
        assert!(AuthorityDeletion::new(most.clone()).is_some());
        let mut too_many = most;
        too_many.push(deleted(LinkedAuthority::Agent(AgentId(201))));
        assert!(AuthorityDeletion::new(too_many).is_none());
    }
}
