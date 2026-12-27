// SPDX-License-Identifier: GPL-3.0-or-later
//! A person creating their own patron account in the OPAC
//! (docs/specs/opac/patron-account.md, items 35 to 40).
//!
//! Koha: `opac/opac-memberentry.pl` and `Koha::Patron::fixup_cardnumber`.

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron_account::PatronAccountError;
use crate::patrons::{PatronFields, PatronRefusal, ReadingHistory};
use crate::staff::StaffId;

/// What the person typed, with where the library puts them (item 36).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfRegistration {
    /// Surname.
    pub surname: String,
    /// Given name.
    pub first_name: String,
    /// The name the person uses in place of the given name (patrons.md, item 68).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_name: Option<String>,
    /// Date of birth.
    pub date_of_birth: Option<Date>,
    /// E-mail address.
    pub email: Option<String>,
    /// Phone number.
    pub phone: Option<String>,
    /// Postal address.
    pub address: Option<String>,
    /// The branch chosen among those offered.
    pub branch: BranchId,
    /// The category new patrons wait in.
    pub category: PatronCategoryId,
    /// Today in the library's time zone.
    pub enrolled: Date,
    /// The Argon2id hash of the password.
    pub password_hash: String,
    /// The privacy policy the person accepted: when, and its address then; `None` when the
    /// library did not ask (privacy-policy-consent.md, item 8).
    #[serde(default)]
    pub accepted_policy: Option<(Timestamp, String)>,
}

impl SelfRegistration {
    /// The patron's fields with the card number the writer chose (item 38).
    #[must_use]
    pub fn fields(&self, cardnumber: String) -> PatronFields {
        PatronFields {
            cardnumber,
            surname: self.surname.clone(),
            first_name: Some(self.first_name.clone()),
            preferred_name: self.preferred_name.clone(),
            external_id: None,
            cpf: None,
            date_of_birth: self.date_of_birth,
            email: self.email.clone(),
            // Asked in the patron's details, not here (patrons.md, item 75).
            second_email: None,
            phone: self.phone.clone(),
            mobile_number: None,
            address: self.address.clone(),
            branch: self.branch,
            category: self.category,
            enrolled: self.enrolled,
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }
}

/// The new patron and the card number they sign in with (item 39).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registered {
    /// The patron.
    pub patron: PatronId,
    /// Their card number.
    pub cardnumber: String,
}

/// A patron already on file, or what was typed, as the duplicate rule compares them
/// (item 37).
#[derive(Debug, Clone, Copy)]
pub struct Known<'a> {
    /// Surname.
    pub surname: &'a str,
    /// Given name.
    pub first_name: Option<&'a str>,
    /// Date of birth.
    pub date_of_birth: Option<Date>,
}

/// Whether `known` may be the person registering: the same surname and given name without
/// case and, when the person typed a date of birth, the same date or none on file.
///
/// Koha: `Koha::Patrons::check_for_existing_matches` with `PatronDuplicateMatchingAddFields`
/// at its default, `surname|firstname|dateofbirth`; a value missing on file is unknown,
/// not a difference.
#[must_use]
pub fn may_be(known: Known<'_>, registration: &SelfRegistration) -> bool {
    same_person(
        known,
        Known {
            surname: &registration.surname,
            first_name: Some(&registration.first_name),
            date_of_birth: registration.date_of_birth,
        },
    )
}

/// Whether the patron on file may be the person `typed` describes, by the rule of
/// [`may_be`]; a given name or date of birth that was not typed (`None`) is unknown, as
/// one missing on file is (docs/specs/circulation/patrons.md, item 18c).
///
/// Koha: `Koha::Patrons::check_for_existing_matches`
#[must_use]
pub fn same_person(on_file: Known<'_>, typed: Known<'_>) -> bool {
    let same =
        |on_file: &str, typed: &str| on_file.trim().to_lowercase() == typed.trim().to_lowercase();
    let first_name = match (on_file.first_name, typed.first_name) {
        (Some(name), Some(typed)) => name.trim().is_empty() || same(name, typed),
        _ => true,
    };
    let born = match (on_file.date_of_birth, typed.date_of_birth) {
        (Some(on_file), Some(typed)) => on_file == typed,
        _ => true,
    };
    same(on_file.surname, typed.surname) && first_name && born
}

/// The card number after `largest`, the largest one made only of digits; `1` without one,
/// `None` when no number is left (item 38).
///
/// Koha: `Koha::Patron::fixup_cardnumber`, with `autoMemberNum` on.
#[must_use]
pub fn next_cardnumber(largest: Option<i64>) -> Option<String> {
    Some(largest.unwrap_or(0).max(0).checked_add(1)?.to_string())
}

/// A write of a registration that waits for its e-mail to be verified (items 41 to 44).
/// None keeps the key: only its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistrationRequest {
    /// Keeps the request until the link is opened or its time ends (item 42).
    Keep {
        /// SHA-256 of the key, in hexadecimal.
        key_hash: String,
        /// What the person typed, with the password's hash.
        registration: Box<SelfRegistration>,
        /// When the person asked.
        at: Timestamp,
    },
    /// Enrols the person of a working key (item 43).
    Confirm {
        /// SHA-256 of the key, in hexadecimal.
        key_hash: String,
        /// When the person confirmed; a key past its time does nothing.
        at: Timestamp,
        /// The library's day then, the patron's enrolment.
        today: Date,
    },
    /// Takes back a request whose mail did not go (item 42).
    Withdraw {
        /// SHA-256 of the key, in hexadecimal.
        key_hash: String,
    },
}

impl RegistrationRequest {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Keep { .. } => "patrons.request_registration",
            Self::Confirm { .. } => "patrons.confirm_registration",
            Self::Withdraw { .. } => "patrons.withdraw_registration",
        }
    }
}

/// How long a request waits for its link to be opened (item 42).
pub const REQUEST_LIFE: jiff::SignedDuration = jiff::SignedDuration::from_hours(48);

/// Where the OPAC may put a new patron (item 35).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationOffer {
    /// The category new patrons wait in.
    pub category: PatronCategoryId,
    /// The branches a patron may choose, with their names, by name.
    pub branches: Vec<(BranchId, String)>,
}

/// How many registrations a page of the staff list shows (item 40a).
pub const WAITING_PAGE: usize = 50;

/// A patron in the category new patrons wait in, as the staff list shows them (item 40a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingPatron {
    /// The patron.
    pub patron: PatronId,
    /// Surname.
    pub surname: String,
    /// Given name.
    pub first_name: Option<String>,
    /// Card number.
    pub cardnumber: String,
    /// Home branch.
    pub branch: String,
    /// The day they registered.
    pub enrolled: Date,
}

/// One page of the registrations that wait, with how many there are in all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaitingPage {
    /// The page's patrons, the oldest registration first.
    pub rows: Vec<WaitingPatron>,
    /// How many wait in all.
    pub total: u64,
}

/// The people who registered themselves at a branch and the library is still to be told of by
/// e-mail (item 40e). It never says who they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationsToTell {
    /// The branch they chose.
    pub branch: BranchId,
    /// Its name.
    pub library: String,
    /// How many.
    pub people: u32,
    /// The address the library chose; its own when `None`.
    pub to: Option<String>,
}

/// Self-registration as the OPAC writes it and the staff read it.
pub trait SelfRegistrations: Send + Sync {
    /// The category the library marked for new patrons to wait in (item 35).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn waiting_category(&self) -> Result<Option<PatronCategoryId>, PatronAccountError>;

    /// Where new patrons go by the library's marks: the category and the branches marked,
    /// or every branch when none is; `None` when no category is marked (item 35).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn marked(&self) -> Result<Option<RegistrationOffer>, PatronAccountError>;

    /// Enrols the person through the writer, with no staff actor (item 38).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the inner [`PatronRefusal`] when a rule
    /// refuses the person, such as [`PatronRefusal::PossibleDuplicate`].
    fn register(
        &self,
        registration: SelfRegistration,
    ) -> Result<Result<Registered, PatronRefusal>, PatronAccountError>;

    /// Keeps a request that waits for its e-mail (item 42).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the inner [`PatronRefusal`] for a
    /// possible duplicate or a field a rule refuses.
    fn request(
        &self,
        key_hash: String,
        registration: SelfRegistration,
        at: Timestamp,
    ) -> Result<Result<(), PatronRefusal>, PatronAccountError>;

    /// Whether the key whose hash is `key_hash` still works at `now` (item 43).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn waiting(&self, key_hash: &str, now: Timestamp) -> Result<bool, PatronAccountError>;

    /// Enrols the person of a working key (item 43).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the inner [`PatronRefusal`] is
    /// [`PatronRefusal::RegistrationGone`] for a key that does not work.
    fn confirm(
        &self,
        key_hash: String,
        at: Timestamp,
        today: Date,
    ) -> Result<Result<Registered, PatronRefusal>, PatronAccountError>;

    /// Takes back a request whose mail did not go (item 42).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn withdraw(&self, key_hash: String) -> Result<(), PatronAccountError>;

    /// The patrons in `category`, the one new patrons wait in, at most [`WAITING_PAGE`]
    /// after skipping `offset`, the oldest registration first (item 40a),
    /// among the patrons `actor` sees (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn waiting_patrons(
        &self,
        actor: StaffId,
        category: PatronCategoryId,
        offset: usize,
    ) -> Result<WaitingPage, PatronAccountError>;

    /// How many patrons [`Self::waiting_patrons`] lists in all, for the counts that open
    /// the list (item 40b).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn waiting_count(
        &self,
        actor: StaffId,
        category: PatronCategoryId,
    ) -> Result<u64, PatronAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn typed(surname: &str, first_name: &str, born: Option<Date>) -> SelfRegistration {
        SelfRegistration {
            surname: surname.to_owned(),
            first_name: first_name.to_owned(),
            preferred_name: None,
            date_of_birth: born,
            email: None,
            phone: None,
            address: None,
            branch: BranchId(1),
            category: PatronCategoryId(1),
            enrolled: date(2026, 12, 5),
            password_hash: String::new(),
            accepted_policy: None,
        }
    }

    #[test]
    fn a_patron_on_file_may_be_the_person_by_name_and_date_of_birth() {
        let born = Some(date(2000, 1, 2));
        let ana = Known {
            surname: "Silva",
            first_name: Some("Ana"),
            date_of_birth: born,
        };
        assert!(may_be(ana, &typed("SILVA", "ana", born)));
        assert!(may_be(ana, &typed("Silva", "Ana", None)));
        assert!(!may_be(ana, &typed("Silva", "Ana", Some(date(2000, 1, 3)))));
        assert!(!may_be(ana, &typed("Silva", "Bia", born)));
        assert!(!may_be(ana, &typed("Souza", "Ana", born)));
        let unknown = Known {
            surname: "Ávila",
            first_name: None,
            date_of_birth: None,
        };
        assert!(may_be(unknown, &typed("ÁVILA", "Ana", born)));
    }

    #[test]
    fn at_the_desk_a_given_name_or_date_not_typed_is_unknown() {
        let ana = Known {
            surname: "Silva",
            first_name: Some("Ana"),
            date_of_birth: Some(date(2000, 1, 2)),
        };
        let typed = |first_name, date_of_birth| Known {
            surname: "silva ",
            first_name,
            date_of_birth,
        };
        assert!(same_person(ana, typed(None, None)));
        assert!(same_person(ana, typed(Some("ANA"), None)));
        assert!(!same_person(ana, typed(Some("Bia"), None)));
        assert!(!same_person(ana, typed(None, Some(date(2001, 1, 2)))));
    }

    #[test]
    fn the_card_number_follows_the_largest() {
        assert_eq!(next_cardnumber(None).as_deref(), Some("1"));
        assert_eq!(next_cardnumber(Some(123)).as_deref(), Some("124"));
        assert_eq!(next_cardnumber(Some(i64::MAX)), None);
    }
}
