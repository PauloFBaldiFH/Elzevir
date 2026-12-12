// SPDX-License-Identifier: GPL-3.0-or-later
//! The order a print gives its cards (docs/specs/circulation/patron-cards.md, item 40.5).

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// How a print orders its cards: Koha's `order_by`, with the batch's own order first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CardOrder {
    /// As the batch or the list holds them.
    #[default]
    AsListed,
    /// By card number.
    CardNumber,
    /// By given name.
    GivenName,
    /// By surname.
    Surname,
}

impl CardOrder {
    /// Every order, as the print form offers them.
    pub const ALL: [Self; 4] = [
        Self::AsListed,
        Self::CardNumber,
        Self::GivenName,
        Self::Surname,
    ];

    /// The code a form posts: Koha's `order_by` values, and `listed` for the batch order.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::AsListed => "listed",
            Self::CardNumber => "cardnumber",
            Self::GivenName => "firstname",
            Self::Surname => "surname",
        }
    }

    /// The order of `code`, if it names one.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|order| order.code() == code)
    }
}

/// What ordering reads of one card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderKey<'a> {
    /// The patron's card number.
    pub card_number: &'a str,
    /// The patron's given name, empty when they have none.
    pub given_name: &'a str,
    /// The patron's surname.
    pub surname: &'a str,
}

/// The indices of `keys` in `order`. Values compare ignoring case and accents, as Koha's
/// database collation does, and ties keep the order given, so a patron who stands twice
/// keeps both cards.
///
/// Koha: the `order_by` search of `patroncards/create-pdf.pl`, which also returns each
/// patron once (section 7).
#[must_use]
pub fn ordered(keys: &[OrderKey<'_>], order: CardOrder) -> Vec<usize> {
    let read = |key: &OrderKey<'_>| -> Option<String> {
        match order {
            CardOrder::AsListed => None,
            CardOrder::CardNumber => Some(folded(key.card_number)),
            CardOrder::GivenName => Some(folded(key.given_name)),
            CardOrder::Surname => Some(folded(key.surname)),
        }
    };
    let folded_keys: Vec<Option<String>> = keys.iter().map(read).collect();
    let mut indices: Vec<usize> = (0..keys.len()).collect();
    indices.sort_by(
        |left, right| match (folded_keys.get(*left), folded_keys.get(*right)) {
            (Some(left), Some(right)) => left.cmp(right),
            _ => Ordering::Equal,
        },
    );
    indices
}

/// `text` without accents, in lower case, trimmed.
fn folded(text: &str) -> String {
    text.trim()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}
