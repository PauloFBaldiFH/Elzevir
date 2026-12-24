// SPDX-License-Identifier: GPL-3.0-or-later
//! The books patrons say they already returned, as a work list
//! (docs/specs/circulation/return-claims.md, items 27 to 29).

use askama::Template;

use crate::I18n;

/// The page of the books to look for.
#[derive(Template)]
#[template(path = "staff_claims_to_look_for.html")]
pub struct StaffClaimsToLookFor<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The active branch the list is of; `None` for an institution without branches.
    pub branch: Option<String>,
    /// "Books 1 to 50 of 120", or that there is none.
    pub status: String,
    /// The books of this page.
    pub rows: Vec<ClaimLookedFor>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// A book to look for: the Item, and never whose loan it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimLookedFor {
    /// Its shelving location, or that it has none.
    pub location: String,
    /// Its call number, or that it has none.
    pub call_number: String,
    /// The title.
    pub title: String,
    /// The barcode, or that it has none.
    pub barcode: String,
    /// The Item's page, for who may open it.
    pub item_url: Option<String>,
    /// The day of the claim.
    pub made: String,
}
