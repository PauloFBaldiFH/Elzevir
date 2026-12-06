// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of an Instance's covers (docs/specs/catalog/covers.md, item 4).

use askama::Template;

use crate::I18n;

/// One cover as the staff page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverRow {
    /// The cover's number, for its buttons.
    pub id: i64,
    /// The address of its thumbnail.
    pub thumbnail: String,
    /// The address of its image.
    pub image: String,
    /// Where it came from, as shown.
    pub source: String,
    /// The size of its image, as shown.
    pub size: String,
    /// Whether it is the main cover.
    pub main: bool,
}

/// `GET /equipe/acervo/instancia/{id}/capas`.
#[derive(Template)]
#[template(path = "staff_covers.html")]
pub struct StaffCovers<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Instance.
    pub instance: i64,
    /// Its title.
    pub title: String,
    /// The form token.
    pub csrf: String,
    /// Its covers, main cover first.
    pub covers: Vec<CoverRow>,
    /// Whether another cover may be added.
    pub room: bool,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last cover sent was refused, as shown.
    pub refused: Option<String>,
}
