// SPDX-License-Identifier: GPL-3.0-or-later
//! The dialog that corrects a name in one Work only (docs/specs/catalog/authorities.md,
//! items 49 to 54).

use askama::Template;

use crate::{I18n, UnlinkWorkView};

/// The authority, the Works of the family that name it, and the name to use.
#[derive(Template)]
#[template(path = "staff_authority_in_work.html")]
pub struct NameInWorkDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the command goes: the dialog's own path.
    pub endpoint: String,
    /// Symbol of its kind in `/static/elzevir-icons.svg`.
    pub icon: &'static str,
    /// Message key of its kind: agent or subject.
    pub kind_key: &'static str,
    /// Its heading, which stays.
    pub heading: String,
    /// The name as the block had it typed, or the heading.
    pub typed: String,
    /// The Works that name it.
    pub works: Vec<UnlinkWorkView>,
}

impl NameInWorkDialog<'_> {
    /// Whether the only Work is chosen from the start.
    #[must_use]
    pub fn single(&self) -> bool {
        self.works.len() == 1
    }

    /// "Work 12".
    #[must_use]
    pub fn work_text(&self, work: &UnlinkWorkView) -> String {
        self.t.get_numbers(
            "move-work-number",
            &[("id", u64::try_from(work.id).unwrap_or_default())],
        )
    }
}
