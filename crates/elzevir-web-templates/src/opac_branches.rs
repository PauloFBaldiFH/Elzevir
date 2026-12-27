// SPDX-License-Identifier: GPL-3.0-or-later
//! The branches in the OPAC (docs/specs/opac/branches.md, items 10 to 12).

use askama::Template;

use crate::{I18n, ReadContent};

/// A branch as the public reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchLine {
    /// Which.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its postal address.
    pub address: Option<String>,
    /// Its phone as written.
    pub phone: Option<String>,
    /// Its phone as a telephone dials it.
    pub dial: Option<String>,
    /// Its e-mail.
    pub email: Option<String>,
    /// Its web page.
    pub site: Option<String>,
}

/// `GET /unidades`.
#[derive(Template)]
#[template(path = "opac_branches.html")]
pub struct OpacBranches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The branches the public sees, in name order.
    pub branches: Vec<BranchLine>,
}

/// `GET /unidades/{id}`.
#[derive(Template)]
#[template(path = "opac_branch.html")]
pub struct OpacBranch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The branch.
    pub branch: BranchLine,
    /// Whether it is the only one the public sees.
    pub alone: bool,
    /// The news, those of the branch among them where the library shows them to everyone.
    pub news: Vec<ReadContent>,
}
