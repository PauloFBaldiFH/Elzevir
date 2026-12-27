// SPDX-License-Identifier: GPL-3.0-or-later
//! What waits at each branch of a network, side by side
//! (docs/specs/operations/branch-groups.md, items 13 to 17).

use askama::Template;

use crate::{DeskOption, I18n};

/// How many lines a list has at a branch, and its address when the account opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkNumber {
    /// How many.
    pub count: u64,
    /// The list at the branch.
    pub href: Option<String>,
}

/// A branch and its numbers, one for each heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkLine {
    /// The name of the branch.
    pub name: String,
    /// Its numbers.
    pub numbers: Vec<NetworkNumber>,
}

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffNetwork {
    /// The groups of branches that may be chosen, the one shown selected.
    pub groups: Vec<DeskOption>,
    /// The headings of the numbers.
    pub headings: Vec<String>,
    /// The branches.
    pub lines: Vec<NetworkLine>,
    /// The sum of each heading.
    pub totals: Vec<u64>,
    /// Why no branch shows, when the account has no report branch.
    pub scope: Option<String>,
}

impl StaffNetwork {
    /// The page, in the texts of `t`.
    #[must_use]
    pub const fn with<'a>(&'a self, t: &'a I18n) -> StaffNetworkPage<'a> {
        StaffNetworkPage { t, page: self }
    }
}

/// The page of the branches side by side.
#[derive(Template)]
#[template(path = "staff_network.html")]
pub struct StaffNetworkPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What it shows.
    pub page: &'a StaffNetwork,
}
