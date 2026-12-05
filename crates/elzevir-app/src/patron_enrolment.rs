// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing a patron's enrolment and replacing their card
//! (docs/specs/circulation/patrons.md, items 27 to 31).

use elzevir_domain::patron::{EnrolmentRenewalBase, PatronId};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patrons::{MAX_CARDNUMBER, PatronField, PatronRefusal};

/// A write on a patron's enrolment or card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnrolmentCommand {
    /// Renews the enrolment from `base` (item 27).
    Renew {
        /// The patron.
        patron: PatronId,
        /// Today, in the library's time zone.
        today: Date,
        /// Where the new period starts.
        base: EnrolmentRenewalBase,
    },
    /// Gives the patron a new card number (item 29).
    ReplaceCard {
        /// The patron.
        patron: PatronId,
        /// The number typed; `None` takes the next one.
        cardnumber: Option<String>,
        /// Today, in the library's time zone: the day the former number was replaced.
        today: Date,
    },
}

impl EnrolmentCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Renew { .. } => "patrons.renew_enrolment",
            Self::ReplaceCard { .. } => "patrons.replace_card",
        }
    }
}

/// What a write on the enrolment or the card did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnrolmentOutput {
    /// The enrolment now ends on `expires`.
    Renewed {
        /// The patron.
        patron: PatronId,
        /// The new last day of the enrolment.
        expires: Date,
    },
    /// The patron's card now has `cardnumber`.
    CardReplaced {
        /// The patron.
        patron: PatronId,
        /// The new card number.
        cardnumber: String,
    },
}

/// The card number typed, trimmed; `None` when the field was left empty.
///
/// # Errors
/// [`PatronRefusal::BadField`] for a number longer than [`MAX_CARDNUMBER`].
pub fn typed_cardnumber(text: &str) -> Result<Option<String>, PatronRefusal> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > MAX_CARDNUMBER {
        return Err(PatronRefusal::BadField(PatronField::Cardnumber));
    }
    Ok(Some(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_number_is_trimmed_and_limited() {
        assert_eq!(typed_cardnumber("  "), Ok(None));
        assert_eq!(typed_cardnumber(" 00042 "), Ok(Some("00042".to_owned())));
        assert_eq!(
            typed_cardnumber(&"9".repeat(MAX_CARDNUMBER + 1)),
            Err(PatronRefusal::BadField(PatronField::Cardnumber))
        );
        let renew = EnrolmentCommand::Renew {
            patron: PatronId(1),
            today: jiff::civil::date(2026, 12, 5),
            base: EnrolmentRenewalBase::Now,
        };
        assert_eq!(renew.kind(), "patrons.renew_enrolment");
    }
}
