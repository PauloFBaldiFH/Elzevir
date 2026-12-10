// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of an Instance's covers (docs/specs/catalog/covers.md, items 4 and 24).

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

/// The outside address an Instance shows while it has no kept cover (covers.md,
/// item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRow {
    /// The address lists show.
    pub thumbnail: String,
    /// The address the record shows, which the page names.
    pub image: String,
    /// The source, as shown.
    pub source: String,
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
    /// Its outside address, when it has no kept cover.
    pub link: Option<LinkRow>,
    /// Whether another cover may be added.
    pub room: bool,
    /// Whether "Look for covers" is on (covers.md, item 33).
    pub can_look: bool,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last cover sent was refused, as shown.
    pub refused: Option<String>,
}

/// One cover to choose on "Look for covers" (covers.md, item 33).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceRow {
    /// What the form sends back to keep it.
    pub value: String,
    /// The address of its picture, which the staff member's browser loads.
    pub picture: String,
    /// The edition's title.
    pub title: String,
    /// Its publisher and year, as shown.
    pub detail: String,
    /// Its source, as shown.
    pub source: String,
}

/// `GET /equipe/acervo/instancia/{id}/capas/procurar`.
#[derive(Template)]
#[template(path = "staff_cover_choices.html")]
pub struct StaffCoverChoices<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Instance.
    pub instance: i64,
    /// Its title.
    pub title: String,
    /// The form token.
    pub csrf: String,
    /// The covers to choose.
    pub choices: Vec<ChoiceRow>,
    /// Why there is nothing to choose, when the search failed, as shown.
    pub failed: Option<String>,
}
