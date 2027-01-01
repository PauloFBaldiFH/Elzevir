// SPDX-License-Identifier: GPL-3.0-or-later
//! The pieces of a kit, counted at the desk, and the kits with one missing
//! (docs/specs/circulation/kits.md).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The page.
#[derive(Template)]
#[template(path = "staff_kit_pieces.html")]
pub struct StaffKitPieces<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// The Item asked for, when there is one.
    pub kit: Option<KitView>,
    /// The branches of the list; none selected means every one.
    pub branches: Vec<DeskOption>,
    /// How many kits have a piece missing.
    pub total: String,
    /// The kits with a piece missing, by title.
    pub rows: Vec<IncompleteKitRow>,
    /// The page before, if any.
    pub previous_url: Option<String>,
    /// The page after, if any.
    pub next_url: Option<String>,
}

/// An Item and its pieces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitView {
    /// Its barcode.
    pub barcode: String,
    /// The title of its record.
    pub title: String,
    /// Where it is.
    pub holding: String,
    /// The page of the Item's status, for who may open it.
    pub status_url: Option<String>,
    /// Its pieces, in order.
    pub pieces: Vec<PieceRow>,
    /// The Items kept in it.
    pub items: Vec<KitItemRow>,
    /// The kit it is in itself, and its page.
    pub within: Option<(String, String)>,
    /// Whether whoever reads the page counts them.
    pub counts: bool,
    /// The list as text, for who writes it.
    pub list: Option<String>,
    /// Whether the list opens by itself: there is none yet, or it was refused.
    pub list_open: bool,
    /// The version of the Item the list was read from.
    pub version: i64,
}

/// An Item kept in the kit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitItemRow {
    /// The Item.
    pub item: i64,
    /// Its barcode.
    pub barcode: String,
    /// The title of its record.
    pub title: String,
    /// Whether it is here, as last counted or as just marked.
    pub here: bool,
    /// Since when it is missing; empty when it is not.
    pub missing: String,
    /// The name of its box.
    pub label: String,
    /// The name of the button that takes it out.
    pub take_out: String,
}

/// A piece of the kit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceRow {
    /// Its name.
    pub name: String,
    /// How many the kit has.
    pub count: u32,
    /// How many are here, as last counted or as just typed.
    pub here: String,
    /// What is missing and since when; empty when nothing is.
    pub missing: String,
    /// The name of its field.
    pub label: String,
}

/// A kit with a piece missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteKitRow {
    /// Its title.
    pub title: String,
    /// Its barcode.
    pub barcode: String,
    /// Its page, when it has a barcode to open it with.
    pub url: Option<String>,
    /// The branch where it is.
    pub branch: String,
    /// Each piece missing, with since when.
    pub missing: Vec<String>,
}
