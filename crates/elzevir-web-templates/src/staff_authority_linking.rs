// SPDX-License-Identifier: GPL-3.0-or-later
//! The plan of linking catalog headings to authority records, and its confirmation
//! (docs/specs/catalog/authority-merge.md, item 33).

use askama::Template;

use crate::{I18n, UnusedNotice};

/// The plan, as the page shows it before anything is written.
#[derive(Template)]
#[template(path = "staff_authority_linking.html")]
pub struct AuthorityLinkingPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The plan's counts, in the screen's language.
    pub summary: String,
    /// The links shown, the first of the plan.
    pub links: Vec<LinkView>,
    /// How many links the plan has beyond those shown.
    pub hidden: usize,
    /// The headings several records match.
    pub ambiguous: Vec<AmbiguousView>,
    /// The confirmation's stamp, or `None` when there is nothing to link.
    pub stamp: Option<String>,
    /// The confirmation button's text, such as "Link 3 headings".
    pub confirm: String,
    /// What the last confirmation did or why it did not run.
    pub notice: Option<UnusedNotice>,
}

/// One planned link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkView {
    /// Symbol of the class in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// The catalog heading.
    pub from: String,
    /// The record's heading.
    pub into: String,
    /// How many Works move, such as "3 Works".
    pub works: String,
}

/// A heading left as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbiguousView {
    /// Symbol of the class in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// The catalog heading.
    pub heading: String,
    /// The records' headings it matches, joined.
    pub records: String,
}

impl AuthorityLinkingPage<'_> {
    /// "12 more headings to link."
    #[must_use]
    pub fn hidden_text(&self) -> String {
        self.t.get_numbers(
            "authority-linking-hidden",
            &[("count", u64::try_from(self.hidden).unwrap_or(u64::MAX))],
        )
    }
}
