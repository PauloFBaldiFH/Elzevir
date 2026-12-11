// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's lists in the OPAC (docs/specs/opac/lists.md, items 3, 5, 6 and 12).

use askama::Template;

use crate::{I18n, ListSortChoice, ResultLine};

/// One published list on the OPAC's page of lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacListLink {
    /// Where its page is.
    pub href: String,
    /// Its name.
    pub name: String,
    /// How many titles the OPAC shows, in words.
    pub titles: String,
}

/// `GET /listas`: the published lists, by name (item 12).
#[derive(Template)]
#[template(path = "opac_lists.html")]
pub struct OpacLists<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The published lists.
    pub lists: Vec<OpacListLink>,
}

/// `GET /listas/{id}`: one page of a published list (items 3, 6 and 12).
#[derive(Template)]
#[template(path = "opac_list.html")]
pub struct OpacList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The list's name.
    pub name: String,
    /// The list's address, without a sort or a page.
    pub href: String,
    /// How many titles it shows, in words.
    pub count: String,
    /// The sorts, the one shown chosen.
    pub sorts: Vec<ListSortChoice>,
    /// The rows of this page, as on the results page.
    pub rows: Vec<ResultLine>,
    /// The previous page, if any.
    pub previous: Option<String>,
    /// The next page, if any.
    pub next: Option<String>,
}
