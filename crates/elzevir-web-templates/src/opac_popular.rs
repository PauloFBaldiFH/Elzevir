// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the most borrowed and most held titles (docs/specs/opac/showcases-of-use.md).

use askama::Template;

use crate::{ContentChoice, I18n, ResultLine};

/// `GET /popular` (items 5 to 7).
#[derive(Template)]
#[template(path = "opac_popular.html")]
pub struct OpacPopular<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Loans or holds, the one shown chosen.
    pub uses: Vec<ContentChoice>,
    /// The periods.
    pub periods: Vec<ContentChoice>,
    /// The branches, after "every branch"; empty when there is only one.
    pub branches: Vec<ContentChoice>,
    /// The titles, the most used first, as on the results page.
    pub rows: Vec<ResultLine>,
}
