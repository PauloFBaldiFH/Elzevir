// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's routing list page (docs/specs/serials/routing-lists.md, items 8 to
//! 10).

use askama::Template;

use crate::{I18n, Notice};

/// One patron on the list, as the page shows them (item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingRow {
    /// The patron's number, sent back by the position box and "Remove".
    pub patron: i64,
    /// Their position, from 1.
    pub position: usize,
    /// Their name, given names first.
    pub name: String,
    /// Their card number.
    pub card: String,
    /// Their home branch's name.
    pub home_branch: String,
}

/// The routing list page (items 8 to 10).
#[derive(Template)]
#[template(path = "staff_routing_list.html")]
pub struct StaffRoutingList<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// "Routing list for {title}".
    pub heading: String,
    /// The subscription's page.
    pub back: String,
    /// Where the forms post.
    pub action: String,
    /// The list's version, sent back with each change (item 10).
    pub row_version: i64,
    /// What the last change did, or why it was refused.
    pub notices: Vec<Notice>,
    /// The patrons, in order.
    pub rows: Vec<RoutingRow>,
    /// The note, as kept or as typed.
    pub note: String,
    /// The card numbers to add, as typed, when some found no patron.
    pub cards: String,
    /// Whether "Delete the list" asks to confirm.
    pub confirm_delete: bool,
    /// The slip's address and the issues it may be printed for, newest first (item 11).
    pub slip: (String, Vec<SlipIssue>),
    /// Whether printing the slip places holds in the list's order (item 14), so the
    /// slip's form posts and says so.
    pub holds: bool,
}

/// An issue the routing slip may be printed for (item 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlipIssue {
    /// The issue's number, sent as `fasciculo`.
    pub id: i64,
    /// "number (published date)".
    pub label: String,
}

/// The routing slip of one issue, made for printing (item 12).
#[derive(Template)]
#[template(path = "staff_routing_slip.html")]
pub struct StaffRoutingSlip<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// "Routing slip for {title}".
    pub heading: String,
    /// The routing list page.
    pub back: String,
    /// The branch's name.
    pub branch: String,
    /// The subscription's title.
    pub title: String,
    /// "number (published date)".
    pub issue: String,
    /// The patrons' names, in list order.
    pub names: Vec<String>,
    /// The library's routing slip blocks, as safe HTML (item 13).
    pub blocks: Vec<String>,
    /// The list's note.
    pub note: Option<String>,
    /// What printing did to the holds, shown on screen only (item 15).
    pub done: Option<String>,
}
