// SPDX-License-Identifier: GPL-3.0-or-later
//! What a MARC export leaves out (docs/specs/catalog/marc-left-out.md).

use askama::Template;

use crate::{FieldValue, I18n};

/// A field that does not go.
#[derive(Debug, Clone)]
pub struct MarcLeftOutRow {
    /// Whether it is the Work's or the Instance's, in words.
    pub entity: String,
    /// The field's name.
    pub label: String,
    /// Its values that do not go.
    pub values: Vec<FieldValue>,
}

/// A record that loses something.
#[derive(Debug, Clone)]
pub struct MarcLeftOutRecord {
    /// Its title.
    pub title: String,
    /// Where the catalog shows it.
    pub href: Option<String>,
    /// What does not go.
    pub rows: Vec<MarcLeftOutRow>,
}

/// `GET /equipe/acervo/fora-do-marc`.
#[derive(Template)]
#[template(path = "staff_marc_left_out.html")]
pub struct MarcLeftOutPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The format's name.
    pub format: &'static str,
    /// Each format, its address and whether it is the one shown.
    pub others: Vec<(&'static str, String, bool)>,
    /// How many of the records checked lose something, in words.
    pub total: String,
    /// The records that cannot be written at all, in words.
    pub failed: Option<String>,
    /// How many go with no number of their own, in words.
    pub unnumbered: Option<String>,
    /// The records that lose something.
    pub records: Vec<MarcLeftOutRecord>,
}

/// `GET /equipe/acervo/instancia/{id}/fora-do-marc`: the note in the export menu.
#[derive(Template)]
#[template(path = "marc_left_out_note.html")]
pub struct MarcLeftOutNote<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// For each format: what it says, the page, and whether something is left out.
    pub lines: Vec<(String, String, bool)>,
    /// Whether the record goes with no number of its own.
    pub unnumbered: bool,
}
