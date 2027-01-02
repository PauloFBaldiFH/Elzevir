// SPDX-License-Identifier: GPL-3.0-or-later
//! The merge dialog of an authority (docs/specs/catalog/authority-merge.md, items 13 to
//! 16).

use askama::Template;

use crate::{I18n, MoveChoice};

/// The body of the merge dialog: the authority removed, the one kept once chosen, the
/// search that suggests it, and what the merge does.
#[derive(Template)]
#[template(path = "staff_authority_merge.html")]
pub struct AuthorityMergeDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the command goes: the dialog's own path, named by the authority removed.
    pub endpoint: String,
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Message key of its class: agent or subject.
    pub kind_key: &'static str,
    /// The authority removed.
    pub from: MergeSide,
    /// How the Works name it and what else shows it (authorities.md, item 48).
    pub impact: crate::ImpactNote,
    /// The authority kept, once chosen and allowed.
    pub into: Option<MergeSide>,
    /// What was typed in the search field.
    pub query: String,
    /// The authorities of the same class the search suggests; before a search, the likely
    /// duplicates of the one removed.
    pub choices: Vec<MoveChoice>,
    /// Before a search, how many likely duplicates there are, or that there is none.
    pub likely: Option<String>,
    /// Message key of why the chosen authority cannot be kept, or why none was found.
    pub problem: Option<&'static str>,
    /// How many Works name both.
    pub both: u64,
    /// When both have an authority record (item 75), how many Works name the other authority
    /// of the record set aside.
    pub other_half: Option<u64>,
    /// The dialog that keeps the authority removed here instead, and what it chooses.
    pub swap: Option<MergeSwap>,
}

/// One authority of a merge as the dialog shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeSide {
    /// Its id.
    pub id: i64,
    /// Its heading.
    pub heading: String,
    /// Its version, which the command names.
    pub version: i64,
    /// How many Works name it.
    pub works: u64,
    /// How many records those Works have.
    pub records: u64,
}

/// The other way round: the dialog of the authority kept, with this one chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeSwap {
    /// That dialog's path.
    pub endpoint: String,
    /// What it chooses, such as `bf:Agent/12`.
    pub choose: String,
}

impl AuthorityMergeDialog<'_> {
    /// "3 Works · 4 records".
    #[must_use]
    pub fn usage_text(&self, side: &MergeSide) -> String {
        self.t.get_numbers(
            "merge-usage",
            &[("works", side.works), ("records", side.records)],
        )
    }

    /// What changes: the Works and records of the authority removed (item 14).
    #[must_use]
    pub fn moves_text(&self) -> String {
        self.t.get_numbers(
            "merge-moves",
            &[("works", self.from.works), ("records", self.from.records)],
        )
    }

    /// "2 Works name both: each keeps one link."
    #[must_use]
    pub fn both_text(&self) -> String {
        self.t.get_numbers("merge-both", &[("count", self.both)])
    }

    /// What happens to the two records, when both have one (item 75).
    #[must_use]
    pub fn records_text(&self) -> Option<String> {
        self.other_half
            .map(|works| self.t.get_numbers("merge-two-records", &[("works", works)]))
    }

    /// The heading removed becomes a variant of the one kept (item 5).
    #[must_use]
    pub fn variant_text(&self, into: &MergeSide) -> String {
        self.t.get_texts(
            "merge-variant",
            &[("removed", &self.from.heading), ("kept", &into.heading)],
        )
    }
}
