// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of authorities that no Work names, with Delete
//! (docs/specs/catalog/authority-merge.md, items 23 to 27 and 77).

use askama::Template;

use crate::I18n;

/// One page of unused authorities.
#[derive(Template)]
#[template(path = "staff_authority_unused.html")]
pub struct UnusedAuthoritiesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The rows of this page.
    pub rows: Vec<UnusedAuthorityView>,
    /// This page, from 1.
    pub page: usize,
    /// How many unused authorities there are in all.
    pub total: usize,
    /// Whether a later page exists.
    pub more: bool,
    /// Whether these are the ones with an authority record (item 77).
    pub records: bool,
    /// How many unused authorities an authority record keeps (item 24).
    pub with_records: u64,
    /// What the last delete did or why it was refused, in the screen's language.
    pub notice: Option<UnusedNotice>,
}

/// The answer to the last delete, shown above the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnusedNotice {
    /// Authorities were deleted.
    Done(String),
    /// Nothing was deleted, for this reason.
    Refused(String),
}

/// One unused authority as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedAuthorityView {
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Its heading.
    pub heading: String,
    /// Its class, vocabulary and variant forms, such as "Subject · lcsh · 2 variant forms".
    pub detail: String,
    /// The page of the authority (docs/specs/catalog/authorities.md, item 106).
    pub page: String,
    /// How the form names it with the version read, such as `a12.3`.
    pub key: String,
}

impl UnusedAuthoritiesPage<'_> {
    /// "12 unused authorities".
    #[must_use]
    pub fn total_text(&self) -> String {
        self.t.get_numbers(
            "unused-authorities-total",
            &[("count", u64::try_from(self.total).unwrap_or(u64::MAX))],
        )
    }

    /// The sentence on authorities left out because a record keeps them, if any.
    #[must_use]
    pub fn records_text(&self) -> Option<String> {
        (!self.records && self.with_records > 0).then(|| {
            self.t.get_numbers(
                "unused-authorities-records",
                &[("count", self.with_records)],
            )
        })
    }

    /// The path of page `page` of this list.
    fn path(&self, page: usize) -> String {
        let records = if self.records { "registro=sim&" } else { "" };
        format!("/equipe/acervo/autoridades/sem-uso?{records}pagina={page}")
    }

    /// The path of the previous page, if any.
    #[must_use]
    pub fn previous(&self) -> Option<String> {
        (self.page > 1).then(|| self.path(self.page - 1))
    }

    /// The path of the next page, if any.
    #[must_use]
    pub fn next(&self) -> Option<String> {
        self.more.then(|| self.path(self.page + 1))
    }

    /// The checkbox's label for one row.
    #[must_use]
    pub fn select_label(&self, row: &UnusedAuthorityView) -> String {
        self.t
            .get_with("unused-authorities-select", "heading", &row.heading)
    }
}
