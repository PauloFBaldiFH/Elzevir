// SPDX-License-Identifier: GPL-3.0-or-later
//! The routing lists that name a patron (docs/specs/serials/routing-lists.md, items 17 and
//! 18): on the patron's OPAC account and on their staff page.

use askama::Template;

use crate::I18n;

/// `GET /conta/listas-de-circulacao`: the titles whose routing lists name the patron
/// (item 17). Koha: `opac-routing-lists.pl`.
#[derive(Template)]
#[template(path = "opac_routing_lists.html")]
pub struct OpacRoutingLists<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The lists, by title.
    pub rows: Vec<OpacRoutingRow>,
}

/// A list on the patron's account page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacRoutingRow {
    /// The record's title.
    pub title: String,
    /// The record's page; none when the record is hidden from the OPAC.
    pub record_url: Option<String>,
    /// The subscription's branch.
    pub library: String,
}

/// A list on the patron's staff page (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronRoutingRow {
    /// The record's title.
    pub title: String,
    /// The routing list page, for staff who may keep lists.
    pub href: Option<String>,
    /// The subscription's branch.
    pub library: String,
    /// The patron's place on the list.
    pub position: u32,
}
