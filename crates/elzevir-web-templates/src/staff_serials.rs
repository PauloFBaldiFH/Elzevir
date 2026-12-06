// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the serial frequencies (docs/specs/serials/frequencies-and-patterns.md,
//! items 16, 17 and 19).

use askama::Template;

use crate::{ContentChoice, I18n};

/// One frequency of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialRowLine {
    /// The row's id.
    pub id: i64,
    /// Where its form opens.
    pub url: String,
    /// Its name, the library's or the factory one in the reader's language.
    pub name: String,
    /// Its rule in words.
    pub rule: String,
    /// Whether it is retired (item 13).
    pub retired: bool,
    /// Whether it is first of the list, so it cannot move up.
    pub first: bool,
    /// Whether it is last of the list, so it cannot move down.
    pub last: bool,
}

/// `GET /equipe/periodicos/frequencias`: the frequencies in the library's order.
#[derive(Template)]
#[template(path = "staff_serial_frequencies.html")]
pub struct StaffSerialFrequencies<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The frequencies, in order.
    pub rows: Vec<SerialRowLine>,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// The form of a new or a stored frequency (item 17).
#[derive(Template)]
#[template(path = "staff_serial_frequency_form.html")]
pub struct StaffSerialFrequencyForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Message key of the heading.
    pub heading_key: &'static str,
    /// Where the form posts.
    pub action: String,
    /// Where the delete button posts, for a stored row.
    pub delete: Option<String>,
    /// The version the form edits, 0 for a new row.
    pub row_version: i64,
    /// The name as typed or stored.
    pub name: String,
    /// Hint under the name: the factory name a factory row keeps when the field is cleared.
    pub name_hint: Option<String>,
    /// The chosen kind of rule: `irregular`, `per-unit` or `every`.
    pub rule: &'static str,
    /// Issues per unit, as typed.
    pub per_unit: String,
    /// Units between issues, as typed.
    pub every: String,
    /// The units of time, with the chosen one selected.
    pub units: Vec<ContentChoice>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}
