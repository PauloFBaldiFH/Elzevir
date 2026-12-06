// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the serial frequencies and numbering patterns
//! (docs/specs/serials/frequencies-and-patterns.md, items 16 to 19).

use askama::Template;

use crate::{ContentChoice, I18n};

/// One frequency or pattern of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialRowLine {
    /// The row's id.
    pub id: i64,
    /// Where its form opens.
    pub url: String,
    /// Its name, the library's or the factory one in the reader's language.
    pub name: String,
    /// A frequency's rule in words, or a pattern's formula.
    pub rule: String,
    /// A pattern's sample number (item 18); empty for a frequency.
    pub sample: String,
    /// Whether it is retired (item 13).
    pub retired: bool,
    /// Whether it is first of the list, so it cannot move up.
    pub first: bool,
    /// Whether it is last of the list, so it cannot move down.
    pub last: bool,
}

/// The message keys of one of the two lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SerialListKeys {
    /// The heading.
    pub title: &'static str,
    /// The text under the heading.
    pub intro: &'static str,
    /// What an empty list says.
    pub none: &'static str,
    /// The button that opens an empty form.
    pub new: &'static str,
    /// The heading of the rule or formula column.
    pub rule: &'static str,
}

/// `GET /equipe/periodicos/frequencias` or `/padroes`: the rows in the library's order.
#[derive(Template)]
#[template(path = "staff_serial_rows.html")]
pub struct StaffSerialRows<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The list's address; each row's lies under it.
    pub base: &'static str,
    /// The list's texts.
    pub keys: SerialListKeys,
    /// Whether the list has a sample column (patterns).
    pub has_sample: bool,
    /// The rows, in order.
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

/// One counter of the pattern form, as typed or stored (item 8).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CounterFields {
    /// `x`, `y` or `z`, for the field names.
    pub slot: &'static str,
    /// `X`, `Y` or `Z`, as the formula writes it.
    pub letter: &'static str,
    /// The label as typed.
    pub label: String,
    /// The factory label a factory row keeps when the field is empty.
    pub label_hint: Option<String>,
    /// The increment as typed.
    pub add: String,
    /// The step as typed.
    pub every: String,
    /// The ceiling as typed.
    pub ceiling: String,
    /// The reset value as typed.
    pub reset_to: String,
    /// The displays, with the chosen one selected.
    pub displays: Vec<ContentChoice>,
    /// Why this counter was refused, as shown next to it.
    pub refused: Option<String>,
}

/// The form of a new or a stored numbering pattern (item 18).
#[derive(Template)]
#[template(path = "staff_serial_pattern_form.html")]
pub struct StaffSerialPatternForm<'a> {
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
    /// The factory name a factory row keeps when the name is empty.
    pub name_hint: Option<String>,
    /// The description as typed or stored.
    pub description: String,
    /// The formula the parts make, as shown under them.
    pub formula: String,
    /// The parts of the formula: a text and what follows it (item 18).
    pub parts: Vec<FormulaPart>,
    /// The text after the last part.
    pub tail: String,
    /// The counters X, Y and Z.
    pub counters: Vec<CounterFields>,
    /// The sample number of the pattern as shown (item 18), when it is valid.
    pub sample: Option<String>,
    /// Why the last change was refused, as shown next to [`Self::refused_at`].
    pub refused: Option<String>,
    /// Where the refusal shows: `name`, `description`, `formula` or `form`; a counter's
    /// refusal is on the counter instead.
    pub refused_at: &'static str,
}

/// One part of the formula builder: a text and the value printed after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaPart {
    /// 1 and up, for the fields' names read aloud.
    pub number: String,
    /// The text before the value, as typed.
    pub text: String,
    /// The values, with the chosen one selected; the first is "nothing".
    pub choices: Vec<ContentChoice>,
}
