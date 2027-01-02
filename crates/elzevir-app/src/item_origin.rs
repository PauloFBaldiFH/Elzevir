// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item came from, when its replacement price was set, and its own address
//! (docs/specs/catalog/items.md, items 49 to 55), as the `952` of a record says them.

use elzevir_domain::statement::{Statement, Value};
use serde::{Deserialize, Serialize};

/// The property of an Item's own address.
pub const ADDRESS: &str = "electronicLocator";

/// What a `952` says in `$e`, `$w` and `$u`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemOrigin {
    /// Who it came from, in the library's words (Koha `booksellerid`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came_from: Option<String>,
    /// The day the replacement price was set, as written (Koha `replacementpricedate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement_price_on: Option<String>,
    /// Its web address (Koha `uri`), a `bf:electronicLocator` of the Item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

impl ItemOrigin {
    /// Whether nothing is said.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.came_from.is_none() && self.replacement_price_on.is_none() && self.address.is_none()
    }
}

/// The first address among an Item's own statements.
#[must_use]
pub fn address_of(statements: &[Statement]) -> Option<&str> {
    statements
        .iter()
        .find_map(|statement| match &statement.value {
            Value::Iri(address) if statement.property == ADDRESS => Some(address.as_str()),
            _ => None,
        })
}

/// The addresses of an Item once `address` came for it: it takes the place of the first
/// one, and the others stay.
#[must_use]
pub fn with_address(statements: &[Statement], address: &str) -> Vec<Statement> {
    let mut all: Vec<Statement> = statements
        .iter()
        .filter(|statement| statement.property == ADDRESS)
        .cloned()
        .collect();
    let value = Value::Iri(address.to_owned());
    match all.first_mut() {
        Some(first) => first.value = value,
        None => all.push(Statement {
            property: ADDRESS.to_owned(),
            value,
        }),
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iri(address: &str) -> Statement {
        Statement {
            property: ADDRESS.to_owned(),
            value: Value::Iri(address.to_owned()),
        }
    }

    #[test]
    fn an_address_that_comes_takes_the_place_of_the_first_only() {
        let (one, two) = (iri("https://a.example/1"), iri("https://a.example/2"));
        assert_eq!(
            with_address(&[], "https://b.example"),
            [iri("https://b.example")]
        );
        let after = with_address(&[one, two.clone()], "https://b.example");
        assert_eq!(after, [iri("https://b.example"), two]);
        assert_eq!(address_of(&after), Some("https://b.example"));
    }
}
