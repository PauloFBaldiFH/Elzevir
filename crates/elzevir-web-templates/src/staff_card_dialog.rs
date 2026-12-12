// SPDX-License-Identifier: GPL-3.0-or-later
//! The dialog with an Instance's catalog card and ABNT reference
//! (docs/specs/catalog/catalog-card.md, items 1 to 3, 14 and 17).

use askama::Template;

use crate::I18n;

/// The catalog card as the dialog shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardView {
    /// The call number without its class, one part per line.
    pub call_number: Vec<String>,
    /// The main entry; none for a title main entry.
    pub heading: Option<String>,
    /// Title, statement of responsibility, edition and publication.
    pub body: String,
    /// The physical description, notes and standard numbers.
    pub paragraphs: Vec<String>,
    /// The numbered subjects and added entries.
    pub tracings: String,
    /// `CDD` and `CDU` with their numbers.
    pub classification: Vec<String>,
    /// The line naming the librarian who made the card, if the library names one, as
    /// the text before the registration number and the number (empty without one).
    pub prepared_by: Option<(String, String)>,
}

/// The dialog's content.
#[derive(Template)]
#[template(path = "staff_card_dialog.html")]
pub struct CardDialog<'a> {
    /// The interface's texts.
    pub t: &'a I18n,
    /// The Instance.
    pub id: i64,
    /// Whether the cataloguer's name or registration is missing from `elzevir.toml`
    /// (docs/specs/catalog/catalog-card.md, item 20).
    pub cataloguer_missing: bool,
    /// The card.
    pub card: CardView,
    /// The card as lines of text, for "Copy text".
    pub card_text: String,
    /// The reference up to its title in bold.
    pub before: String,
    /// The title in bold, possibly empty.
    pub title: String,
    /// The reference after the title.
    pub after: String,
    /// The reference as plain text.
    pub reference_text: String,
}
