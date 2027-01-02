// SPDX-License-Identifier: GPL-3.0-or-later
//! The unlink dialog of an authority (docs/specs/catalog/authorities.md, items 17 to 19).

use askama::Template;

use crate::I18n;

/// The body of the unlink dialog: the authority, the Works of the family that name it,
/// each with a checkbox, and what unlinking does.
#[derive(Template)]
#[template(path = "staff_authority_unlink.html")]
pub struct AuthorityUnlinkDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the command goes: the dialog's own path.
    pub endpoint: String,
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Message key of its kind: agent or subject.
    pub kind_key: &'static str,
    /// Its heading.
    pub heading: String,
    /// The Works that name it.
    pub works: Vec<UnlinkWorkView>,
}

/// A Work as the unlink dialog lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkWorkView {
    /// Work id.
    pub id: i64,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Title.
    pub title: String,
    /// How it names the authority: its roles, "main entry", or "subject".
    pub how: String,
    /// Whether the authority is its main entry.
    pub main: bool,
    /// How many records it has.
    pub instances: u64,
    /// Whether the Work itself names it, and not only an edition.
    pub named: bool,
    /// Its editions that name it (item 95).
    pub editions: Vec<UnlinkEditionView>,
}

/// An edition as the dialogs list it, under its Work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkEditionView {
    /// Instance id.
    pub id: i64,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its edition statement and date, or its title without them.
    pub name: String,
    /// The roles the agent has in it.
    pub how: String,
}

impl AuthorityUnlinkDialog<'_> {
    /// Whether the only choice, a Work or an edition, is checked from the start (items 18
    /// and 95).
    #[must_use]
    pub fn single(&self) -> bool {
        let choices = self
            .works
            .iter()
            .map(|work| usize::from(work.named) + work.editions.len());
        choices.sum::<usize>() == 1
    }

    /// Whether a Work checked from the start loses its main entry (item 19).
    #[must_use]
    pub fn main_checked(&self) -> bool {
        self.single() && self.works.iter().any(|work| work.main)
    }

    /// "Work 12".
    #[must_use]
    pub fn work_text(&self, work: &UnlinkWorkView) -> String {
        self.t.get_numbers(
            "move-work-number",
            &[("id", u64::try_from(work.id).unwrap_or_default())],
        )
    }

    /// "3 records".
    #[must_use]
    pub fn records_text(&self, work: &UnlinkWorkView) -> String {
        self.t
            .get_numbers("unlink-records", &[("count", work.instances)])
    }
}
