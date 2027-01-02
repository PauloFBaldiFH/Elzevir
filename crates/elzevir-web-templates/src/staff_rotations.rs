// SPDX-License-Identifier: GPL-3.0-or-later
//! The rotations, each with its stages and Items, and what a branch sends
//! (docs/specs/circulation/rotation.md).

use askama::Template;

use crate::{BarBranch, I18n, Notice};

/// A rotation on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationRow {
    /// Its page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// The branches of its stages, in order.
    pub stages: String,
    /// How many Items are on it.
    pub items: u64,
    /// Whether it is on.
    pub on: bool,
}

/// The rotations (item 2).
#[derive(Template)]
#[template(path = "staff_rotations.html")]
pub struct RotationsPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was done.
    pub notice: Option<Notice>,
    /// How many there are.
    pub total: String,
    /// The rotations, by name.
    pub rows: Vec<RotationRow>,
    /// Whether the account adds one.
    pub plans: bool,
}

/// A stage in the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageFields {
    /// The stage; empty in a line that adds one.
    pub id: String,
    /// Its place, from 1.
    pub place: usize,
    /// The branches, with its own chosen.
    pub branches: Vec<BarBranch>,
    /// Its days, as typed.
    pub days: String,
    /// How many Items are at it, or on their way to it.
    pub items: u64,
}

/// An Item on a rotation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotatingRow {
    /// The Item.
    pub id: i64,
    /// Its page at the desk.
    pub href: String,
    /// Its barcode.
    pub barcode: String,
    /// The title of its Instance.
    pub title: String,
    /// Its call number.
    pub call_number: String,
    /// The branch of its stage.
    pub stage: String,
    /// Where it is, when that is not at its stage.
    pub place: Option<String>,
    /// The day it leaves the stage, or that its days did not start.
    pub leaves: String,
    /// It stays for the same days once more.
    pub longer: bool,
}

/// What the library says of a rotation, as the form holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RotationFields {
    /// Its name.
    pub name: String,
    /// Its note.
    pub note: String,
    /// It starts again after the last stage.
    pub starts_again: bool,
    /// Each stage becomes the home branch.
    pub changes_home: bool,
}

/// The stages and the Items of a rotation that exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationKept {
    /// Its version.
    pub row_version: i64,
    /// Whether it is on.
    pub on: bool,
    /// How many stages it has, in words.
    pub stage_total: String,
    /// Its stages, and the lines that add one.
    pub stages: Vec<StageFields>,
    /// The barcodes typed and not added.
    pub barcodes: String,
    /// How many Items are on it, in words.
    pub total: String,
    /// What removing it does, in words.
    pub removing: String,
    /// The Items of the page.
    pub rows: Vec<RotatingRow>,
    /// The number of the page.
    pub page: usize,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// A rotation, or the form that adds one (items 2 to 5, 14 and 15).
#[derive(Template)]
#[template(path = "staff_rotation.html")]
pub struct RotationPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// The heading.
    pub heading: String,
    /// Where the forms go.
    pub action: String,
    /// What was refused, or done.
    pub notice: Option<Notice>,
    /// Whether the account keeps the rotations.
    pub plans: bool,
    /// Whether the account moves their Items.
    pub moves: bool,
    /// What is said of it.
    pub fields: RotationFields,
    /// What a rotation that exists has.
    pub kept: Option<RotationKept>,
    /// Whether something typed was not saved.
    pub warns: bool,
}

/// An Item a branch sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueRow {
    /// The Item.
    pub id: i64,
    /// Its page at the desk.
    pub href: String,
    /// Its barcode.
    pub barcode: String,
    /// The title of its Instance.
    pub title: String,
    /// Its shelf and call number.
    pub shelf: String,
    /// Where it goes.
    pub goes: String,
    /// Why.
    pub why: String,
    /// The name of its rotation.
    pub rotation: String,
    /// A limit between branches does not let it go.
    pub barred: bool,
}

/// What a branch sends (items 10 and 11).
#[derive(Template)]
#[template(path = "staff_rotation_due.html")]
pub struct RotationDuePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// What was refused, or done.
    pub notices: Vec<Notice>,
    /// The branches where the account works.
    pub branches: Vec<BarBranch>,
    /// The branch shown.
    pub branch: i64,
    /// How many Items are due.
    pub total: String,
    /// The Items of the page.
    pub rows: Vec<DueRow>,
    /// The number of the page.
    pub page: usize,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
    /// Whether the account opens the rotations.
    pub keeps: bool,
}
