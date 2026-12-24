// SPDX-License-Identifier: GPL-3.0-or-later
//! Who is outside the ages of their category
//! (docs/specs/circulation/category-ages.md, items 10 and 11).

use askama::Template;

use crate::I18n;

/// The page of the patrons outside the ages of their category.
#[derive(Template)]
#[template(path = "staff_outside_ages.html")]
pub struct StaffOutsideAges<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Whose ages are compared, and at which branch.
    pub intro: String,
    /// Whether Elzevir changes who is over the ages by itself, so that only who it leaves
    /// is here.
    pub by_itself: bool,
    /// One line for each category that names an age.
    pub rows: Vec<OutsideAgesRow>,
}

/// A category that names an age.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideAgesRow {
    /// Its name.
    pub category: String,
    /// Its ages in words.
    pub ages: String,
    /// The patrons over the greatest age.
    pub over: OutsideAgesCount,
    /// The patrons under the least age.
    pub under: OutsideAgesCount,
    /// How many have no date of birth.
    pub unknown: u64,
}

/// The patrons on one side of the ages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideAgesCount {
    /// How many.
    pub count: u64,
    /// The change of many patrons with these filled in, when there is any.
    pub change: Option<String>,
    /// What the link does.
    pub text: String,
}
