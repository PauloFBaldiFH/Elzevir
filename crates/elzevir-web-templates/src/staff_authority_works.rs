// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works dialog of an agent or a subject (docs/specs/catalog/authorities.md, items 28
//! to 32).

use askama::Template;

use crate::{I18n, UnlinkEditionView};

/// The body of the Works dialog: the authority, the Works that name it, each a link to its
/// family, and a catalog search for the rest.
#[derive(Template)]
#[template(path = "staff_authority_works.html")]
pub struct AuthorityWorksDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Message key of its kind: agent or subject.
    pub kind_key: &'static str,
    /// Its heading.
    pub heading: String,
    /// How many Works name it, shown or not.
    pub total: u64,
    /// The Works shown.
    pub works: Vec<AuthorityWorkView>,
    /// The catalog filtered by its heading (item 30).
    pub search: String,
}

/// A Work as the Works dialog lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityWorkView {
    /// Title.
    pub title: String,
    /// Its family on the catalog screen.
    pub family: String,
    /// The publication date of its first Instance that has one.
    pub date: Option<String>,
    /// How it names the authority: its roles, "main entry", or "subject"; `None` when only
    /// an edition of it does.
    pub how: Option<String>,
    /// Its editions that name it themselves (item 94).
    pub editions: Vec<UnlinkEditionView>,
    /// How many records it has.
    pub instances: u64,
}

impl AuthorityWorksDialog<'_> {
    /// "Named by 3 Works".
    #[must_use]
    pub fn total_text(&self) -> String {
        self.t
            .get_numbers("works-dialog-total", &[("count", self.total)])
    }

    /// Whether the list shows fewer Works than name the authority.
    #[must_use]
    pub fn more(&self) -> bool {
        u64::try_from(self.works.len()).unwrap_or(u64::MAX) < self.total
    }

    /// "3 records".
    #[must_use]
    pub fn records_text(&self, work: &AuthorityWorkView) -> String {
        self.t
            .get_numbers("unlink-records", &[("count", work.instances)])
    }
}
