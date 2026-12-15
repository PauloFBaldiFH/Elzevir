// SPDX-License-Identifier: GPL-3.0-or-later
//! The expiry worklist of serial subscriptions, with renewing several at once
//! (docs/specs/serials/renewal-and-expiry.md, items 9 and 18).

use askama::Template;

use crate::{ContentChoice, I18n};

/// A subscription of the worklist (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiryRow {
    /// The tick box's value: the subscription and the version read, `id:version`.
    pub tick: String,
    /// The tick box's accessible name.
    pub tick_label: String,
    /// Its page.
    pub url: String,
    /// Its Instance's title.
    pub title: String,
    /// Its Instance's ISSNs, joined.
    pub issn: String,
    /// Its branch's name.
    pub branch: String,
    /// The OPAC note.
    pub public_note: String,
    /// The staff note.
    pub staff_note: String,
    /// The end date, as shown.
    pub end_date: String,
    /// The renewal form, linked for staff who may renew.
    pub renew_url: String,
}

/// The expiry worklist (items 9 and 18).
#[derive(Template)]
#[template(path = "staff_expiry_worklist.html")]
pub struct StaffExpiryWorklist<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session token of the renewal of several.
    pub csrf: &'a str,
    /// The worklist's address, where the form goes.
    pub action: &'static str,
    /// "Expiring before", as typed.
    pub before: String,
    /// Why the date was refused, if it was.
    pub before_error: Option<String>,
    /// The search box's text.
    pub search: String,
    /// The branches of the filter, the chosen one selected.
    pub branches: Vec<ContentChoice>,
    /// "Also show expired".
    pub expired_too: bool,
    /// Whether a date was asked, so the list was read.
    pub asked: bool,
    /// The subscriptions found.
    pub rows: Vec<ExpiryRow>,
    /// How many match, in words.
    pub total: String,
    /// Said when more match than the page shows.
    pub more: Option<String>,
    /// Whether the staff member may renew, so the tick boxes and the button show.
    pub renews: bool,
    /// How many were renewed, after "Renew selected".
    pub done: Option<String>,
    /// The subscriptions left alone, with why.
    pub skipped: Vec<String>,
}
