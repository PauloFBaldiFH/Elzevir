// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the next shelf and the form of its choice (docs/specs/opac/next-shelf.md).

use askama::Template;

use crate::{CarouselCover, I18n};

/// A title on the shelf, in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfStand {
    /// Its cover, title and author.
    pub cover: CarouselCover,
    /// Its call number.
    pub number: String,
    /// Whether it is the title the reader came from.
    pub here: bool,
}

/// `GET /record/{id}/shelf` (items 2 to 7).
#[derive(Template)]
#[template(path = "opac_shelf.html")]
pub struct OpacShelf<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The record in the middle.
    pub record: i64,
    /// Its title.
    pub title: String,
    /// Its call number.
    pub number: String,
    /// The library, the location and the collection of the shelf.
    pub place: String,
    /// The titles, in the order of the shelf.
    pub stands: Vec<ShelfStand>,
    /// The shelf around the first title, when it is not the one in the middle.
    pub earlier: Option<String>,
    /// The shelf around the last title, when it is not the one in the middle.
    pub later: Option<String>,
}

/// The form of the choice (item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextShelfView {
    /// The version of the settings it was read at.
    pub row_version: i64,
    /// Each part: its value, its text and whether it is ticked.
    pub parts: Vec<(&'static str, String, bool)>,
    /// The last change, in words.
    pub last: Option<String>,
}
