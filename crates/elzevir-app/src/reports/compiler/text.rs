// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of Elzevir a statement applies to a text: how it is searched, how it is sorted,
//! and the year it names. The database has none of them, so the store lends it each one as a
//! function of one text, and the same rule reads what the text is compared with.

use elzevir_domain::inventory::shelf_key;
use elzevir_domain::labels::dewey_main_class;

use crate::listing::sort_key;
use crate::reports::search_text;
use crate::search::year_of;

/// A rule that makes one text of another.
pub type Rule = fn(&str) -> String;

/// A function that finds a number in a text, by its name in a statement.
pub type NumberRule = (&'static str, fn(&str) -> Option<i64>);

/// Each function of a text the database must have, by its name in a statement. One that is
/// given no text gives back what it got.
pub const FUNCTIONS: [(&str, Rule); 3] =
    [(FOLDED, search_text), (FILED, sort_key), (SHELF, shelf_key)];

/// The function that finds the year in a date as a publication writes it, if there is one.
pub const YEAR: NumberRule = ("year_of", |date| year_of(date)?.parse().ok());

/// The function that finds the Dewey main class of a call number, if it begins with one.
pub const MAIN_CLASS: NumberRule = ("main_class", |text| Some(dewey_main_class(text)?.into()));

/// Without accents, upper case, or repeated spaces, to look for part of a text.
const FOLDED: &str = "folded";
const FILED: &str = "filed";
const SHELF: &str = "shelf";

/// The order of the texts of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextOrder {
    /// As the catalog lists titles: no accent, case, or punctuation.
    Filed,
    /// As call numbers stand on the shelf.
    Shelf,
}

impl TextOrder {
    /// The key of an expression.
    pub(super) fn of(self, expression: &str) -> String {
        let name = match self {
            Self::Filed => FILED,
            Self::Shelf => SHELF,
        };
        format!("{name}({expression})")
    }

    /// The key of a value compared with it.
    pub(super) fn key(self, text: &str) -> String {
        match self {
            Self::Filed => sort_key(text),
            Self::Shelf => shelf_key(text),
        }
    }
}

/// Where a text starts inside an expression, from 1, or 0 when it is not there. `text` is a
/// parameter made with [`search_text`].
pub(super) fn place(text: &str, expression: &str) -> String {
    format!("instr({FOLDED}({expression}), {text})")
}
