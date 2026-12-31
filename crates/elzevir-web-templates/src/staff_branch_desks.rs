// SPDX-License-Identifier: GPL-3.0-or-later
//! The desks of each branch (docs/specs/circulation/branch-desks.md, items 1 to 3).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The register of the desks.
#[derive(Template)]
#[template(path = "staff_branch_desks.html")]
pub struct StaffBranchDesks<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The desks on record, by branch and name.
    pub desks: Vec<BranchDeskForm>,
    /// The branches a new desk may be of, the likely one marked.
    pub branches: Vec<DeskOption>,
    /// What a refused form of a new desk had typed.
    pub new_name: Option<String>,
    /// What the last change did.
    pub notices: Vec<Notice>,
}

/// A desk on record and its form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchDeskForm {
    /// The desk.
    pub id: i64,
    /// Its branch's name.
    pub branch: String,
    /// Its name.
    pub name: String,
    /// The name in the field: its own, or what a refused form had typed.
    pub typed: String,
    /// How many holds wait there.
    pub waiting: u64,
    /// Whether the form is open, as after a refusal.
    pub open: bool,
}
