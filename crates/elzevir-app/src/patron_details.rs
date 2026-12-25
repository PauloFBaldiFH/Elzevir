// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron asking from the OPAC to change their own details, and the staff approving or
//! denying it (docs/specs/opac/patron-account.md, items 47 to 53).

use std::collections::BTreeMap;

use elzevir_domain::patron::PatronId;
use elzevir_domain::patron_form::PatronForm;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron_account::PatronAccountError;
use crate::patrons::{PatronField, PatronFields, PatronRefusal};
use crate::staff::StaffId;

/// The fields a patron may ask to change, in the order the form shows them (item 48).
pub const OPAC_FIELDS: [PatronField; 8] = [
    PatronField::Surname,
    PatronField::FirstName,
    PatronField::PreferredName,
    PatronField::DateOfBirth,
    PatronField::Email,
    PatronField::SecondEmail,
    PatronField::Phone,
    PatronField::Address,
];

/// The name of `field` in the OPAC form and in `audit_log`; `None` for a field the
/// patron may not change.
#[must_use]
pub const fn field_name(field: PatronField) -> Option<&'static str> {
    match field {
        PatronField::Surname => Some("surname"),
        PatronField::FirstName => Some("first_name"),
        PatronField::PreferredName => Some("preferred_name"),
        PatronField::DateOfBirth => Some("date_of_birth"),
        PatronField::Email => Some("email"),
        PatronField::SecondEmail => Some("second_email"),
        PatronField::Phone => Some("phone"),
        PatronField::Address => Some("address"),
        _ => None,
    }
}

/// What a patron asks: each field changed and its new text, `None` to clear it.
pub type DetailChanges = BTreeMap<String, Option<String>>;

/// The text of `field` in `fields`, as the form shows it; empty when there is none.
#[must_use]
pub fn shown(fields: &PatronFields, field: PatronField) -> String {
    match field {
        PatronField::Surname => fields.surname.clone(),
        PatronField::FirstName => fields.first_name.clone().unwrap_or_default(),
        PatronField::PreferredName => fields.preferred_name.clone().unwrap_or_default(),
        PatronField::DateOfBirth => fields
            .date_of_birth
            .map(|day| day.to_string())
            .unwrap_or_default(),
        PatronField::Email => fields.email.clone().unwrap_or_default(),
        PatronField::SecondEmail => fields.second_email.clone().unwrap_or_default(),
        PatronField::Phone => fields.phone.clone().unwrap_or_default(),
        PatronField::Address => fields.address.clone().unwrap_or_default(),
        _ => String::new(),
    }
}

/// The fields the patron typed that differ from the record, trimmed; an emptied field is
/// `None` (item 49). Fields that are not in [`OPAC_FIELDS`] are not read.
///
/// Koha: `DelUnchangedFields` in `opac/opac-memberentry.pl`.
#[must_use]
pub fn changes(current: &PatronFields, typed: &[(String, String)]) -> DetailChanges {
    let mut changes = DetailChanges::new();
    for field in OPAC_FIELDS {
        let Some(name) = field_name(field) else {
            continue;
        };
        let Some((_, text)) = typed.iter().find(|(key, _)| key == name) else {
            continue;
        };
        let text = text.trim();
        if text != shown(current, field) {
            changes.insert(name.to_owned(), (!text.is_empty()).then(|| text.to_owned()));
        }
    }
    changes
}

/// `current` with `changes` applied, before the rules of the patron form check it.
///
/// # Errors
/// [`PatronRefusal::BadField`] for a date of birth that is not a date and for an emptied
/// surname.
pub fn applied(
    mut current: PatronFields,
    changes: &DetailChanges,
) -> Result<PatronFields, PatronRefusal> {
    for (name, text) in changes {
        let text = text.clone();
        match name.as_str() {
            "surname" => {
                current.surname = text.ok_or(PatronRefusal::BadField(PatronField::Surname))?;
            }
            "first_name" => current.first_name = text,
            "preferred_name" => current.preferred_name = text,
            "date_of_birth" => {
                current.date_of_birth = text
                    .map(|text| text.parse::<Date>())
                    .transpose()
                    .map_err(|_| PatronRefusal::BadField(PatronField::DateOfBirth))?;
            }
            "email" => current.email = text,
            "second_email" => current.second_email = text,
            "phone" => current.phone = text,
            "address" => current.address = text,
            _ => {}
        }
    }
    Ok(current)
}

/// Refuses `changes` that empty a field the library requires
/// (docs/specs/circulation/patron-form.md, item 6); a field that was empty before does not
/// stop the patron from changing another.
///
/// # Errors
/// [`PatronRefusal::RequiredField`] naming the first one, in the order of the form.
pub fn check_required(changes: &DetailChanges, form: PatronForm) -> Result<(), PatronRefusal> {
    let emptied = |field| {
        field_name(PatronField::of_form(field))
            .is_some_and(|name| matches!(changes.get(name), Some(None)))
    };
    match form.missing(|field| !emptied(field)) {
        Some(field) => Err(PatronRefusal::RequiredField(PatronField::of_form(field))),
        None => Ok(()),
    }
}

/// A write on a patron's request to change their details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetailsCommand {
    /// The patron asks for `changes`, replacing a request that waits (item 49).
    Ask {
        /// The patron.
        patron: PatronId,
        /// The fields changed.
        changes: DetailChanges,
        /// When they asked.
        at: Timestamp,
        /// Whether the library applies them at once (item 50).
        approve: bool,
    },
    /// The staff apply the request to the record (item 51).
    Approve(PatronId),
    /// The staff delete the request (item 51).
    Deny(PatronId),
}

impl DetailsCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Ask { .. } => "patrons.ask_details",
            Self::Approve(_) => "patrons.approve_details",
            Self::Deny(_) => "patrons.deny_details",
        }
    }

    /// The patron and the names of the fields asked: what `audit_log` keeps (item 52).
    #[must_use]
    pub fn audited(&self) -> (PatronId, Vec<&str>) {
        match self {
            Self::Ask {
                patron, changes, ..
            } => (*patron, changes.keys().map(String::as_str).collect()),
            Self::Approve(patron) | Self::Deny(patron) => (*patron, Vec::new()),
        }
    }
}

/// What a write on a request did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetailsOutput {
    /// The request waits for the staff.
    Asked(PatronId),
    /// The changes are on the record.
    Applied(PatronId),
    /// The request was deleted.
    Denied(PatronId),
}

/// A request that waits, as the patron and the staff see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailRequest {
    /// The patron.
    pub patron: PatronId,
    /// Their name, first name first.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
    /// When they asked.
    pub asked_at: Timestamp,
    /// Each field asked: the field, its text on the record and the text asked, empty to
    /// clear it.
    pub lines: Vec<(PatronField, String, String)>,
}

/// The patron's details as the OPAC form shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnDetails {
    /// The record's fields.
    pub fields: PatronFields,
    /// The request that waits, if any.
    pub waiting: Option<DetailRequest>,
}

/// The requests to change details, as the OPAC and the staff list read and write them.
pub trait DetailRequests: Send + Sync {
    /// The patron's details and their request that waits.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn own(&self, patron: PatronId) -> Result<Option<OwnDetails>, PatronAccountError>;

    /// Keeps the patron's request, or applies it with `approve`; no staff member acts.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the refusal inside when a field breaks
    /// its rule.
    fn ask(
        &self,
        patron: PatronId,
        changes: DetailChanges,
        at: Timestamp,
        approve: bool,
    ) -> Result<Result<DetailsOutput, PatronRefusal>, PatronAccountError>;

    /// Every request that waits, oldest first,
    /// among the patrons `actor` sees (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn waiting(&self, actor: StaffId) -> Result<Vec<DetailRequest>, PatronAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patrons::ReadingHistory;
    use elzevir_domain::catalog::BranchId;
    use elzevir_domain::patron::PatronCategoryId;
    use jiff::civil::date;

    fn ana() -> PatronFields {
        PatronFields {
            cardnumber: "1".to_owned(),
            surname: "Ávila".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: Some(date(1990, 4, 2)),
            email: None,
            phone: Some("44 3555-0000".to_owned()),
            mobile_number: None,
            address: None,
            branch: BranchId(1),
            category: PatronCategoryId(1),
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: Some("note".to_owned()),
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }

    fn typed(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn only_the_fields_changed_are_asked() {
        let typed = typed(&[
            ("surname", " Ávila "),
            ("first_name", "Ana"),
            ("date_of_birth", "1990-04-02"),
            ("email", "ana@example.org"),
            ("phone", ""),
            ("staff_note", "mine"),
            ("cardnumber", "9"),
        ]);
        let changes = changes(&ana(), &typed);
        assert_eq!(
            changes,
            DetailChanges::from([
                ("email".to_owned(), Some("ana@example.org".to_owned())),
                ("phone".to_owned(), None),
            ])
        );
        let fields = applied(ana(), &changes).unwrap();
        assert_eq!(fields.email.as_deref(), Some("ana@example.org"));
        assert_eq!(fields.phone, None);
        assert_eq!(fields.staff_note.as_deref(), Some("note"));
        let ask = DetailsCommand::Ask {
            patron: PatronId(3),
            changes,
            at: Timestamp::UNIX_EPOCH,
            approve: false,
        };
        assert_eq!(ask.audited(), (PatronId(3), vec!["email", "phone"]));
        assert_eq!(ask.kind(), "patrons.ask_details");
    }

    #[test]
    fn a_surname_stays_and_a_date_is_a_date() {
        let empty = changes(&ana(), &typed(&[("surname", " ")]));
        assert_eq!(
            applied(ana(), &empty),
            Err(PatronRefusal::BadField(PatronField::Surname))
        );
        let bad = changes(&ana(), &typed(&[("date_of_birth", "02/04/1990")]));
        assert_eq!(
            applied(ana(), &bad),
            Err(PatronRefusal::BadField(PatronField::DateOfBirth))
        );
        assert_eq!(field_name(PatronField::Cpf), None);
    }
}
