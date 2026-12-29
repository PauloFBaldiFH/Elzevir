// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing a patron's enrolment, replacing their card and merging a duplicate record into
//! theirs (docs/specs/circulation/patrons.md, items 27 to 36), and accepting the
//! registration a person made on the OPAC (docs/specs/opac/patron-account.md, item 40c).

use elzevir_domain::catalog::Money;
use elzevir_domain::patron::{EnrolmentRenewalBase, PatronCategoryId, PatronId};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patrons::{MAX_CARDNUMBER, PatronField, PatronRefusal};

/// A write on a patron's enrolment, card or record.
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
    /// The patron renews their own enrolment, while the rule of their category lets them
    /// (docs/specs/circulation/self-renewal.md, item 8).
    RenewOwn {
        /// The patron.
        patron: PatronId,
        /// Now, in the library's time zone.
        at: Zoned,
        /// Where the new period starts.
        base: EnrolmentRenewalBase,
        /// The library has a channel to phones.
        phone: bool,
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
    /// Moves what another record of the same person holds into `keeper` and deletes that
    /// record (items 32 to 36).
    ///
    /// Koha: `Koha::Patron::merge_with`.
    Merge {
        /// The record that stays.
        keeper: PatronId,
        /// The card number, current or former, of the record that goes.
        cardnumber: String,
        /// Today, in the library's time zone: the day its number became a former one.
        today: Date,
    },
    /// Moves a patron who registered on the OPAC out of the category new patrons wait in
    /// (docs/specs/opac/patron-account.md, item 40c).
    AcceptRegistration {
        /// The patron.
        patron: PatronId,
        /// The category new patrons wait in.
        waiting: PatronCategoryId,
        /// The category the staff chose.
        category: PatronCategoryId,
    },
}

impl EnrolmentCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Renew { .. } => "patrons.renew_enrolment",
            Self::RenewOwn { .. } => "patrons.renew_own_enrolment",
            Self::ReplaceCard { .. } => "patrons.replace_card",
            Self::Merge { .. } => "patrons.merge",
            Self::AcceptRegistration { .. } => "patrons.accept_registration",
        }
    }
}

/// What a write on the enrolment, the card or the record did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnrolmentOutput {
    /// The enrolment now ends on `expires`.
    Renewed {
        /// The patron.
        patron: PatronId,
        /// The new last day of the enrolment.
        expires: Date,
        /// The fee added to the account, when the category has one
        /// (docs/specs/circulation/enrolment-fee.md, item 5).
        fee: Option<Money>,
    },
    /// The patron's card now has `cardnumber`.
    CardReplaced {
        /// The patron.
        patron: PatronId,
        /// The new card number.
        cardnumber: String,
    },
    /// Another record went into `patron` (item 34).
    Merged(Merged),
    /// The registration of `patron` was accepted; the enrolment now ends on `expires`.
    RegistrationAccepted {
        /// The patron.
        patron: PatronId,
        /// The last day of the enrolment, by the category chosen.
        expires: Date,
    },
}

/// What a merge moved into the record kept (item 34).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merged {
    /// The record kept.
    pub patron: PatronId,
    /// The record deleted.
    pub merged: PatronId,
    /// Its card number, now a former number of the record kept.
    pub cardnumber: String,
    /// The loans moved.
    pub loans: u32,
    /// The holds moved.
    pub holds: u32,
    /// The account lines moved (debts, payments and the rest).
    pub account_lines: u32,
    /// What did not come as it was.
    pub changed: MergeChanges,
}

/// What of the other record did not come as it was, for the screen to say (items 33a to
/// 33c).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeChanges {
    /// The returned loans that came in without a name: the record kept keeps no reading
    /// history.
    pub unnamed_loans: u32,
    /// The ended holds that came in without a name, for the same reason.
    pub unnamed_holds: u32,
    /// The titles both records had the same hold on, of which one hold ended.
    pub ended_holds: Vec<String>,
    /// Who had the other record as guarantor and cannot have this one.
    pub guarantees_left: LinksLeft,
    /// The guarantors of the other record that this one cannot have.
    pub guarantors_left: LinksLeft,
}

/// The people at the other end of guarantor links, as an account may see them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinksLeft {
    /// Those the account may see, by name.
    pub names: Vec<String>,
    /// How many are patrons of branches it does not see.
    pub elsewhere: u32,
}

impl LinksLeft {
    /// Whether there is nobody.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.elsewhere == 0
    }
}

/// The card number typed to merge, trimmed (item 32).
///
/// # Errors
/// [`PatronRefusal::BadField`] for an empty number or one longer than [`MAX_CARDNUMBER`].
pub fn merged_cardnumber(text: &str) -> Result<String, PatronRefusal> {
    typed_cardnumber(text)?.ok_or(PatronRefusal::BadField(PatronField::Cardnumber))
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
        assert_eq!(merged_cardnumber(" 000200 "), Ok("000200".to_owned()));
        assert_eq!(
            merged_cardnumber(" "),
            Err(PatronRefusal::BadField(PatronField::Cardnumber))
        );
    }
}
