// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of the library's appearance (docs/specs/interface/appearance.md,
//! item 6).

use askama::Template;

use crate::{ContentChoice, DiscoveryGroup, FullTextGroup, I18n};

/// `GET /equipe/admin/aparencia`: the name, the accent, the logo, the background and
/// the browser icon.
#[derive(Template)]
#[template(path = "staff_appearance.html")]
pub struct StaffAppearance<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The name as typed or stored.
    pub name: String,
    /// The accents, with the chosen one selected; the value is the accent's name.
    pub accents: Vec<ContentChoice>,
    /// The chosen accent's name, for the preview.
    pub accent: String,
    /// The current logo's address, if any.
    pub logo: Option<String>,
    /// The backgrounds the library picks from, with the chosen one selected; the value is
    /// the drawing's name, or `own` for the library's image.
    pub backgrounds: Vec<ContentChoice>,
    /// The address of the library's background image, if it keeps one.
    pub background_image: Option<String>,
    /// The browser icon's address, if set.
    pub icon: Option<String>,
    /// The languages of the OPAC (docs/specs/opac/language.md, item 15).
    pub languages: LanguagesGroup,
    /// How dates, times and amounts are written (docs/specs/opac/written-forms.md, item 6).
    pub forms: FormsGroup,
    /// What the library tells search engines
    /// (docs/specs/opac/found-by-search-engines.md, item 12).
    pub discovery: DiscoveryGroup,
    /// The ways to the full text (docs/specs/opac/full-text.md, item 10).
    pub full_text: FullTextGroup,
    /// The other catalogs a record may lead to (docs/specs/opac/title-elsewhere.md, item 5).
    pub elsewhere: Vec<ContentChoice>,
    /// The version the form edits.
    pub row_version: i64,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
    /// The home carousel's group (docs/specs/opac/cover-carousel.md, item 14).
    pub carousel: CarouselGroup,
}

/// The "Languages of the OPAC" group of the appearance page
/// (docs/specs/opac/language.md, item 15). Each value is the tag of a language, and each
/// label its own name.
pub struct LanguagesGroup {
    /// The languages of the interface, with the library's preferred selected.
    pub first: Vec<ContentChoice>,
    /// The languages of the interface, with the offered ones selected.
    pub offered: Vec<ContentChoice>,
    /// Where the pages show the choice, with the chosen place selected.
    pub places: Vec<ContentChoice>,
}

/// The "Dates, times and amounts" group of the appearance page
/// (docs/specs/opac/written-forms.md, item 6). Each label is an example, and the chosen form
/// is selected.
pub struct FormsGroup {
    /// The forms of a date.
    pub dates: Vec<ContentChoice>,
    /// The forms of a time.
    pub times: Vec<ContentChoice>,
    /// The forms of an amount.
    pub amounts: Vec<ContentChoice>,
}

/// The "Home carousel" group of the appearance page (docs/specs/opac/cover-carousel.md,
/// item 14).
pub struct CarouselGroup {
    /// The models, with the chosen one selected.
    pub models: Vec<ContentChoice>,
    /// The new titles, then each published library list by name, with the chosen one
    /// selected.
    pub sources: Vec<ContentChoice>,
    /// How many titles.
    pub count: u8,
    /// Whether it turns by itself.
    pub moves: bool,
    /// How many titles it shows now, as a sentence; `None` when they cannot be read.
    pub titles: Option<String>,
    /// How many covers came from each source and which sources are off, in sentences;
    /// empty when they cannot be read (docs/specs/catalog/covers.md, item 36).
    pub covers: Vec<String>,
    /// Why the home shows the text strip or the new titles in place of the choice.
    pub warning: Option<String>,
}
