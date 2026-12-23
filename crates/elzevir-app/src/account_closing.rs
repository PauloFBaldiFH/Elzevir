// SPDX-License-Identifier: GPL-3.0-or-later
//! Closing the account of a patron who refused the library's privacy policy, or whose request
//! to erase their data waits, once the days to change their mind are over
//! (docs/specs/opac/privacy-policy-consent.md, items 14 to 18).
//!
//! Koha: `Koha::Patrons::search_unsubscribed` and `Koha::Patron::lock`, run by
//! `misc/cronjobs/cleanup_database.pl`.

use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

use crate::holds::HoldId;

/// What the patron did, whose days are over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClosingCause {
    /// They refused the privacy policy.
    PolicyRefused,
    /// They asked for their data to be erased, and the request waits.
    ErasureAsked,
}

/// Closes one account: the enrolment ends and the holds are cancelled, once for each answer
/// or request (item 15). The writer checks that the days are over and that the patron did not
/// change their mind (edge case 5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseAccount {
    /// The patron.
    pub patron: PatronId,
    /// Why.
    pub cause: ClosingCause,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What closing an account did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountClosed {
    /// The patron.
    pub patron: PatronId,
    /// The holds cancelled.
    pub holds: Vec<HoldId>,
}
