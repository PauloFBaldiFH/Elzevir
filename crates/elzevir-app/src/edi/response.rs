// SPDX-License-Identifier: GPL-3.0-or-later
//! What the response of a vendor does to the lines of the library's orders
//! (docs/specs/acquisitions/edifact.md, items 49 to 56).
//!
//! Koha: `Koha::EDI::process_ordrsp`.

use elzevir_domain::acquisitions::order_line::LineStatus;
use jiff::civil::Date;

use crate::baskets::BasketId;

/// The code of a line that the vendor cancelled (Koha: `action_notification`, `cancelled`).
pub const CANCELLED: &str = "2";

/// Most characters kept of what a vendor says of a line.
pub const MAX_SAID: usize = 2000;

/// What a line of a response does (item 49).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFate {
    /// It cancels the line of this basket.
    Cancels(BasketId),
    /// What it says is kept in the line of this basket.
    Says(BasketId),
    /// Nothing.
    Nothing(WhyNothing),
}

/// Why a line of a response does nothing (item 50).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNothing {
    /// It names no line of an order, or none there is.
    NoSuchLine,
    /// The number is of a line ordered here and of one ordered from Koha (item 105).
    TwoLines,
    /// The line is of another vendor.
    OtherVendor,
    /// The line was cancelled before.
    CancelledBefore,
    /// The line was received whole.
    Received,
}

impl LineFate {
    /// What a line of a response with this `action` does to an order line of `basket` that
    /// stands so, when the basket is of the vendor.
    #[must_use]
    pub fn of(action: &str, basket: BasketId, status: LineStatus, same_vendor: bool) -> Self {
        if !same_vendor {
            return Self::Nothing(WhyNothing::OtherVendor);
        }
        match status {
            LineStatus::Cancelled => Self::Nothing(WhyNothing::CancelledBefore),
            LineStatus::Complete => Self::Nothing(WhyNothing::Received),
            LineStatus::New | LineStatus::Ordered | LineStatus::PartlyReceived => {
                if action == CANCELLED {
                    Self::Cancels(basket)
                } else {
                    Self::Says(basket)
                }
            }
        }
    }

    /// The basket it changes.
    #[must_use]
    pub const fn basket(self) -> Option<BasketId> {
        match self {
            Self::Cancels(basket) | Self::Says(basket) => Some(basket),
            Self::Nothing(_) => None,
        }
    }
}

/// What the vendor last said of an order line (item 53).
///
/// Koha: `aqorders.suppliers_report`
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VendorSaid {
    /// What was done with it, by the code of the standard; empty when it did not say.
    pub action: String,
    /// The rest, in words.
    pub text: String,
    /// The day it will be there.
    pub available_on: Option<Date>,
}

impl VendorSaid {
    /// What came from Koha, which keeps it all in words.
    #[must_use]
    pub fn from_words(text: &str) -> Self {
        Self {
            text: kept(text),
            ..Self::default()
        }
    }
}

/// What is kept of `text`: in one line, and no longer than there is room for.
#[must_use]
pub fn kept(text: &str) -> String {
    let one_line = |one: char| if one.is_control() { ' ' } else { one };
    (text.trim().chars()).map(one_line).take(MAX_SAID).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_line_that_still_waits_is_cancelled_or_told_of() {
        let basket = BasketId(3);
        let fate = |action, status| LineFate::of(action, basket, status, true);
        for waits in [
            LineStatus::New,
            LineStatus::Ordered,
            LineStatus::PartlyReceived,
        ] {
            assert_eq!(fate("2", waits), LineFate::Cancels(basket));
            for other in ["", "3", "4", "5", "10", "24", "99"] {
                assert_eq!(fate(other, waits), LineFate::Says(basket), "{other}");
            }
        }
        for (status, why) in [
            (LineStatus::Cancelled, WhyNothing::CancelledBefore),
            (LineStatus::Complete, WhyNothing::Received),
        ] {
            assert_eq!(fate("2", status), LineFate::Nothing(why));
            assert_eq!(fate("5", status), LineFate::Nothing(why));
        }
        let other = LineFate::of("2", basket, LineStatus::Ordered, false);
        assert_eq!(other, LineFate::Nothing(WhyNothing::OtherVendor));
        assert_eq!(
            (other.basket(), fate("2", LineStatus::New).basket()),
            (None, Some(basket))
        );
    }

    #[test]
    fn what_is_kept_is_one_line_with_an_end() {
        assert_eq!(kept("  Fora\nde linha "), "Fora de linha");
        assert_eq!(kept(&"é".repeat(MAX_SAID + 5)).chars().count(), MAX_SAID);
    }
}
