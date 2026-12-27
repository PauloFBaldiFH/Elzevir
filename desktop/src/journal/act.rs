// SPDX-License-Identifier: GPL-3.0-or-later
//! The three acts of a desk, with the limits of the file the server reads
//! (`docs/specs/circulation/offline.md`, items 1, 13, and 16).

use serde::{Deserialize, Serialize};

/// Most characters of a card number.
const MOST_CARD: usize = 32;
/// Most characters of a barcode.
const MOST_BARCODE: usize = 64;
/// Most digits of the whole part of an amount.
const MOST_DIGITS: usize = 9;

/// What was done. Whether the library has the card and the barcode is known only by the
/// server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
pub(crate) enum Act {
    /// The patron took the Item.
    Checkout {
        /// The card number.
        card: String,
        /// The Item's barcode.
        barcode: String,
    },
    /// The Item came back.
    Return {
        /// The Item's barcode.
        barcode: String,
    },
    /// The patron paid.
    Payment {
        /// The card number.
        card: String,
        /// How much, in cents, always more than zero.
        cents: u64,
    },
}

/// What the screen sends, as it was typed or read.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
pub(crate) enum Typed {
    /// A checkout.
    Checkout {
        /// The card number.
        card: String,
        /// The barcode.
        barcode: String,
    },
    /// A return.
    Return {
        /// The barcode.
        barcode: String,
    },
    /// A payment.
    Payment {
        /// The card number.
        card: String,
        /// The amount, with a point or a comma.
        amount: String,
    },
}

/// The field that is missing or that the server would not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Fault {
    /// The card number.
    #[error("no card number, or one too long")]
    Card,
    /// The barcode.
    #[error("no barcode, or one too long")]
    Barcode,
    /// The amount.
    #[error("no amount that can be read")]
    Amount,
}

fn bounded(text: &str, most: usize, fault: Fault) -> Result<String, Fault> {
    let text = text.trim();
    let fits =
        !text.is_empty() && text.chars().count() <= most && !text.chars().any(char::is_control);
    fits.then(|| text.to_owned()).ok_or(fault)
}

/// `10`, `10.5`, or `10,50`, in cents. `1,234` is not read: it may be one thousand.
fn cents(text: &str) -> Option<u64> {
    let text = text.trim();
    let (whole, part) = text.split_once(['.', ',']).unwrap_or((text, "0"));
    let digits = |text: &str, most: usize| {
        (1..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    if !digits(whole, MOST_DIGITS) || !digits(part, 2) {
        return None;
    }
    let tens = if part.len() == 1 { 10 } else { 1 };
    let part = part.parse::<u64>().ok()?.checked_mul(tens)?;
    whole
        .parse::<u64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(part)
}

impl Typed {
    /// The act, when each of its fields can be read.
    pub(crate) fn read(&self) -> Result<Act, Fault> {
        let card = |text: &str| bounded(text, MOST_CARD, Fault::Card);
        let barcode = |text: &str| bounded(text, MOST_BARCODE, Fault::Barcode);
        Ok(match self {
            Self::Checkout {
                card: who,
                barcode: what,
            } => Act::Checkout {
                card: card(who)?,
                barcode: barcode(what)?,
            },
            Self::Return { barcode: what } => Act::Return {
                barcode: barcode(what)?,
            },
            Self::Payment { card: who, amount } => Act::Payment {
                card: card(who)?,
                cents: cents(amount)
                    .filter(|cents| *cents > 0)
                    .ok_or(Fault::Amount)?,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_is_read_as_the_server_reads_it() {
        let read = |text: &str| cents(text);
        assert_eq!(read("10"), Some(1000));
        assert_eq!(read(" 10,5 "), Some(1050));
        assert_eq!(read("10.05"), Some(1005));
        for refused in [
            "",
            ",50",
            "10,",
            "1,234",
            "1.000,00",
            "-3",
            "R$ 3",
            "9999999999",
        ] {
            assert_eq!(read(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_field_missing_or_too_long_is_named() {
        let checkout = |card: &str, barcode: &str| {
            let (card, barcode) = (card.to_owned(), barcode.to_owned());
            Typed::Checkout { card, barcode }.read()
        };
        let read = checkout(" 0042 ", "39001\r\n").unwrap();
        let (card, barcode) = ("0042".to_owned(), "39001".to_owned());
        assert_eq!(read, Act::Checkout { card, barcode });
        assert_eq!(checkout(" ", "39001"), Err(Fault::Card));
        assert_eq!(checkout(&"9".repeat(33), "39001"), Err(Fault::Card));
        assert_eq!(checkout("0042", "39\t001"), Err(Fault::Barcode));
        assert_eq!(checkout("0042", &"9".repeat(65)), Err(Fault::Barcode));
        let payment = |amount: &str| {
            let (card, amount) = ("0042".to_owned(), amount.to_owned());
            Typed::Payment { card, amount }.read()
        };
        assert_eq!(payment("0,00"), Err(Fault::Amount));
        assert!(payment("0,01").is_ok());
    }
}
