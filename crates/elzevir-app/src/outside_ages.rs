// SPDX-License-Identifier: GPL-3.0-or-later
//! Who is outside the ages of their category
//! (docs/specs/circulation/category-ages.md, items 10 to 14).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::AgeRange;
use elzevir_domain::patron::PatronCategoryId;
use jiff::civil::Date;

use crate::pending::PendingError;

/// Whose ages are compared, and on which day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgesFilter {
    /// The day the ages are of.
    pub day: Date,
    /// The patrons of a branch, or of every branch.
    pub branch: Option<BranchId>,
    /// The category registrations wait in, whose patrons are not patrons yet (item 14).
    pub waiting: Option<PatronCategoryId>,
}

/// A category that names an age, with the patrons outside its ages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryOutside {
    /// The category.
    pub category: PatronCategoryId,
    /// Its name.
    pub name: String,
    /// Its ages.
    pub range: AgeRange,
    /// The category of who grows past it, and its name.
    pub next: Option<(PatronCategoryId, String)>,
    /// How many are over the greatest age.
    pub over: u64,
    /// How many are under the least age.
    pub under: u64,
    /// How many have no date of birth, whom no age reaches.
    pub unknown: u64,
}

/// Reads who is outside the ages of their category.
pub trait OutsideAgesReader: Send + Sync {
    /// One line for each category that names an age, by name.
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn outside_ages(&self, filter: AgesFilter) -> Result<Vec<CategoryOutside>, PendingError>;

    /// How many patrons are over the greatest age of a category that has a next one: the
    /// work the hub and the home tell of (item 13).
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn grown_patrons(&self, filter: AgesFilter) -> Result<u64, PendingError>;
}
