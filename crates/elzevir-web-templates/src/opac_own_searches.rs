// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a visitor's own searches (docs/specs/opac/own-searches.md).

use askama::Template;

use crate::I18n;

/// `GET /my-searches` (item 5): the same page for everybody, which the browser fills.
#[derive(Template)]
#[template(path = "opac_own_searches.html")]
pub struct OpacOwnSearches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
}
