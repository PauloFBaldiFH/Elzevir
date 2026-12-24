// SPDX-License-Identifier: GPL-3.0-or-later
//! Who gives or exchanges material with the library, and the rules of one donor
//! (docs/specs/acquisitions/gifts.md, items 1 to 5). A donor is an entity of its own, since
//! the LC ontology has none, and it is not a vendor.

use serde::{Deserialize, Serialize};

use super::vendor::{MAX_CONTACT_TEXT, MAX_EMAIL, MAX_NAME, MAX_NOTES, is_email};

/// The most characters of the postal address.
pub const MAX_ADDRESS: usize = 1_000;

/// Whether the donor is a person or an institution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DonorKind {
    /// A person, whose data is personal data.
    #[default]
    Person,
    /// An institution.
    Institution,
}

impl DonorKind {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Institution => "institution",
        }
    }

    /// Reads a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Person, Self::Institution]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

/// A donor as typed. With a card number the donor is the patron who has it, and nothing of
/// the patron's record is copied (item 4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DonorForm {
    /// Person or institution.
    pub kind: DonorKind,
    /// The card number of the patron the donor is, when they are one.
    pub cardnumber: String,
    /// The name.
    pub name: String,
    /// The postal address, on several lines.
    pub address: String,
    /// The e-mail address.
    pub email: String,
    /// The phone.
    pub phone: String,
    /// The notes.
    pub notes: String,
}

/// What the library knows of a donor who is not a patron; empty texts are none.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DonorDetails {
    /// Person or institution.
    pub kind: DonorKind,
    /// The name.
    pub name: String,
    /// The postal address.
    pub address: String,
    /// The e-mail address.
    pub email: String,
    /// The phone.
    pub phone: String,
}

/// Who the donor is, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DonorIdentity {
    /// Someone the library knows only as a donor.
    Own(DonorDetails),
    /// The patron with this card number.
    Cardholder(String),
}

/// A donor that passed the rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Donor {
    /// Who they are.
    pub identity: DonorIdentity,
    /// The library's notes about them.
    pub notes: String,
}

/// Which text is too long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DonorField {
    /// The name.
    Name,
    /// The address.
    Address,
    /// The e-mail address.
    Email,
    /// The phone.
    Phone,
    /// The notes.
    Notes,
}

impl DonorField {
    /// The most characters it takes.
    #[must_use]
    pub const fn limit(self) -> usize {
        match self {
            Self::Name => MAX_NAME,
            Self::Address => MAX_ADDRESS,
            Self::Email => MAX_EMAIL,
            Self::Phone => MAX_CONTACT_TEXT,
            Self::Notes => MAX_NOTES,
        }
    }
}

/// Why a donor is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DonorRefusal {
    /// There is neither a name nor a card number.
    #[error("a donor needs a name")]
    NameMissing,
    /// A text is over its limit.
    #[error("{0:?} is too long")]
    TooLong(DonorField),
    /// The e-mail address is not one.
    #[error("the e-mail address is not valid")]
    BadEmail,
    /// An institution was given a patron's card number.
    #[error("an institution is not a patron")]
    InstitutionWithCard,
    /// A name, address or contact was typed beside a card number.
    #[error("the patron's record has these data")]
    DataBesidesCard,
}

/// `typed` trimmed, within the limit of `field`.
fn text(typed: &str, field: DonorField) -> Result<String, DonorRefusal> {
    let text = typed.trim();
    if text.chars().count() > field.limit() {
        Err(DonorRefusal::TooLong(field))
    } else {
        Ok(text.to_owned())
    }
}

impl DonorForm {
    /// The notes alone, trimmed and checked, for a donor whose other data the operator may
    /// not see (item 9).
    ///
    /// # Errors
    /// [`DonorRefusal::TooLong`].
    pub fn checked_notes(self) -> Result<String, DonorRefusal> {
        text(&self.notes, DonorField::Notes)
    }

    /// The donor typed, trimmed and checked (items 1 to 4).
    ///
    /// # Errors
    /// [`DonorRefusal`], the first problem in the order of the form.
    pub fn checked(self) -> Result<Donor, DonorRefusal> {
        let details = DonorDetails {
            kind: self.kind,
            name: text(&self.name, DonorField::Name)?,
            address: text(&self.address, DonorField::Address)?,
            email: text(&self.email, DonorField::Email)?,
            phone: text(&self.phone, DonorField::Phone)?,
        };
        let notes = text(&self.notes, DonorField::Notes)?;
        let cardnumber = self.cardnumber.trim();
        let identity = if cardnumber.is_empty() {
            if details.name.is_empty() {
                return Err(DonorRefusal::NameMissing);
            }
            if !details.email.is_empty() && !is_email(&details.email) {
                return Err(DonorRefusal::BadEmail);
            }
            DonorIdentity::Own(details)
        } else {
            if details.kind == DonorKind::Institution {
                return Err(DonorRefusal::InstitutionWithCard);
            }
            if details != DonorDetails::default() {
                return Err(DonorRefusal::DataBesidesCard);
            }
            DonorIdentity::Cardholder(cardnumber.to_owned())
        };
        Ok(Donor { identity, notes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> DonorForm {
        DonorForm {
            name: name.to_owned(),
            ..DonorForm::default()
        }
    }

    #[test]
    fn a_donor_needs_only_a_name_and_texts_are_trimmed() {
        let donor = DonorForm {
            address: " Rua Fictícia, 1\nCentro ".to_owned(),
            notes: "  ".to_owned(),
            ..named("  Ana Fictícia ")
        }
        .checked()
        .unwrap();
        assert_eq!(
            donor,
            Donor {
                identity: DonorIdentity::Own(DonorDetails {
                    name: "Ana Fictícia".to_owned(),
                    address: "Rua Fictícia, 1\nCentro".to_owned(),
                    ..DonorDetails::default()
                }),
                notes: String::new(),
            }
        );
        assert_eq!(named(" ").checked(), Err(DonorRefusal::NameMissing));
    }

    #[test]
    fn each_text_has_its_limit() {
        let fill = |field: DonorField, length: usize| {
            let text = "é".repeat(length);
            let mut form = named("Ana");
            *match field {
                DonorField::Name => &mut form.name,
                DonorField::Address => &mut form.address,
                DonorField::Email => &mut form.email,
                DonorField::Phone => &mut form.phone,
                DonorField::Notes => &mut form.notes,
            } = text;
            form.checked()
        };
        for field in [
            DonorField::Name,
            DonorField::Address,
            DonorField::Phone,
            DonorField::Notes,
        ] {
            assert!(fill(field, field.limit()).is_ok(), "{field:?}");
            assert_eq!(
                fill(field, field.limit() + 1),
                Err(DonorRefusal::TooLong(field))
            );
        }
        assert_eq!(
            fill(DonorField::Email, MAX_EMAIL + 1),
            Err(DonorRefusal::TooLong(DonorField::Email))
        );
        assert_eq!(fill(DonorField::Email, 9), Err(DonorRefusal::BadEmail));
    }

    #[test]
    fn a_patron_is_named_by_the_card_alone() {
        let card = |form: DonorForm| {
            DonorForm {
                cardnumber: " FIC0001 ".to_owned(),
                ..form
            }
            .checked()
        };
        let donor = card(DonorForm {
            notes: "Gives to the children's room".to_owned(),
            ..DonorForm::default()
        });
        assert_eq!(
            donor.unwrap().identity,
            DonorIdentity::Cardholder("FIC0001".to_owned())
        );
        // What was typed beside the card is refused, never dropped in silence.
        assert_eq!(card(named("Ana")), Err(DonorRefusal::DataBesidesCard));
        assert_eq!(
            card(DonorForm {
                kind: DonorKind::Institution,
                ..DonorForm::default()
            }),
            Err(DonorRefusal::InstitutionWithCard)
        );
    }

    #[test]
    fn the_stored_names_read_back() {
        for kind in [DonorKind::Person, DonorKind::Institution] {
            assert_eq!(DonorKind::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(DonorKind::from_name("vendor"), None);
    }
}
