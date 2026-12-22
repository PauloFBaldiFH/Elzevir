// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of authorities that are likely one (docs/specs/catalog/authority-merge.md,
//! items 17 and 18).

use askama::Template;

use crate::I18n;

/// One page of groups of likely duplicates.
#[derive(Template)]
#[template(path = "staff_authority_duplicates.html")]
pub struct AuthorityDuplicatesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The groups of this page.
    pub groups: Vec<DuplicateGroupView>,
    /// This page, from 1.
    pub page: usize,
    /// How many groups there are in all.
    pub total: usize,
    /// Whether the list holds only the authorities that carry one identifier.
    pub by_identifier: bool,
    /// The previous page's address, if any.
    pub previous: Option<String>,
    /// The next page's address, if any.
    pub next: Option<String>,
}

/// A group as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroupView {
    /// Why its members are grouped, in the screen's language.
    pub why: String,
    /// The members, the most used first.
    pub members: Vec<DuplicateMemberView>,
}

/// One authority of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateMemberView {
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Its heading.
    pub heading: String,
    /// Its class and usage, such as "Agent · 3 Works".
    pub detail: String,
    /// Its merge dialog, with the group's most used authority chosen; `None` for that
    /// one.
    pub merge: Option<(String, String)>,
    /// Its Works dialog (authorities.md, item 31).
    pub works: String,
    /// How "Not the same" names it, such as `a12`.
    pub key: String,
    /// How "Not the same" names the rest of the group, joined by commas.
    pub others: String,
}

impl AuthorityDuplicatesPage<'_> {
    /// "12 groups".
    #[must_use]
    pub fn total_text(&self) -> String {
        self.t.get_numbers(
            "authority-duplicates-total",
            &[("count", u64::try_from(self.total).unwrap_or(u64::MAX))],
        )
    }
}
