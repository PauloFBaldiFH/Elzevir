// SPDX-License-Identifier: GPL-3.0-or-later
//! What an update changed (docs/specs/operations/what-changed.md, items 10 to 14).

use askama::Template;

use crate::I18n;

/// The screens and choices that differ between two versions.
#[derive(Template)]
#[template(path = "staff_what_changed.html")]
pub struct StaffWhatChanged<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The version that runs.
    pub version: String,
    /// The version compared with it; `None` when there is none.
    pub since: Option<String>,
    /// Every version before it that the installation remembers, newest first.
    pub earlier: Vec<String>,
    /// New screens.
    pub new_screens: Vec<ChangeRow>,
    /// New choices, with the value they were born with.
    pub new_choices: Vec<ChangeRow>,
    /// Screens that are gone.
    pub gone_screens: Vec<ChangeRow>,
    /// Choices that are gone.
    pub gone_choices: Vec<ChangeRow>,
    /// Choices with another factory value now.
    pub other_factory: Vec<ChangeRow>,
}

impl StaffWhatChanged<'_> {
    /// Whether the two versions have the same screens and choices.
    #[must_use]
    pub const fn same(&self) -> bool {
        self.new_screens.is_empty()
            && self.new_choices.is_empty()
            && self.gone_screens.is_empty()
            && self.gone_choices.is_empty()
            && self.other_factory.is_empty()
    }
}

/// One screen or choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRow {
    /// Its name.
    pub name: String,
    /// Its module, or the group of the choice; empty for what is gone.
    pub place: String,
    /// The factory value of a choice; empty for a screen and for what is gone.
    pub factory: String,
    /// Where it is, when this operator can open it.
    pub href: Option<String>,
}

/// The notice of an update on the staff home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangesNotice {
    /// The version that runs.
    pub version: String,
    /// The version from which this account has something to see.
    pub since: String,
    /// How many screens and choices are new or gone.
    pub lines: Vec<String>,
}
