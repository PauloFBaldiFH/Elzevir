// SPDX-License-Identifier: GPL-3.0-or-later
//! A vendor and its contacts, and the rules of one vendor (docs/specs/acquisitions/vendors.md,
//! items 1 to 4). Vendors are entities of their own: the LC ontology has none.

use serde::{Deserialize, Serialize};

/// The longest vendor name, in characters (item 1).
pub const MAX_NAME: usize = 200;

/// The longest notes of a vendor or a contact, in characters (items 1 and 2).
pub const MAX_NOTES: usize = 2_000;

/// The most contacts a vendor has (item 2).
pub const MAX_CONTACTS: usize = 50;

/// The longest name, position or phone of a contact, in characters, as Koha's
/// `aqcontacts` columns (item 2).
pub const MAX_CONTACT_TEXT: usize = 100;

/// The longest e-mail address, in characters (item 2).
pub const MAX_EMAIL: usize = 254;

/// A vendor as staff type it (item 1). Task 11.2 adds the acquisitions fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vendor {
    /// The vendor's name; required.
    pub name: String,
    /// Whether the vendor is offered for new subscriptions (item 6).
    pub active: bool,
    /// Notes for staff; empty when none.
    pub notes: String,
    /// The contacts, in the order staff keep them.
    pub contacts: Vec<Contact>,
}

/// A person or desk at the vendor (item 2). Empty texts mean "none".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    /// The contact's name.
    pub name: String,
    /// The contact's position.
    pub position: String,
    /// A phone number.
    pub phone: String,
    /// Another phone number.
    pub other_phone: String,
    /// The e-mail address claims and messages go to.
    pub email: String,
    /// Notes for staff.
    pub notes: String,
    /// Receives serial claims (Koha: `claimissues`).
    pub serial_claims: bool,
    /// The vendor's primary contact for serials (Koha: `serialsprimary`).
    pub serials_primary: bool,
}

impl Contact {
    /// Whether nothing was typed or ticked, so the row is dropped (item 3; Koha:
    /// `checkContactOrInterface`).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.texts().iter().all(|text| text.trim().is_empty())
            && !self.serial_claims
            && !self.serials_primary
    }

    /// Whether item 2 accepts the address: text before and after one `@`, with no space.
    #[must_use]
    pub fn accepts_email(text: &str) -> bool {
        is_email(text)
    }

    fn texts(&self) -> [&str; 6] {
        [
            &self.name,
            &self.position,
            &self.phone,
            &self.other_phone,
            &self.email,
            &self.notes,
        ]
    }

    fn checked(self) -> Result<Self, ContactProblem> {
        let short = |text: &str, field| within(text, MAX_CONTACT_TEXT, field);
        let contact = Self {
            name: short(&self.name, ContactField::Name)?,
            position: short(&self.position, ContactField::Position)?,
            phone: short(&self.phone, ContactField::Phone)?,
            other_phone: short(&self.other_phone, ContactField::OtherPhone)?,
            email: within(&self.email, MAX_EMAIL, ContactField::Email)?,
            notes: within(&self.notes, MAX_NOTES, ContactField::Notes)?,
            ..self
        };
        if !contact.email.is_empty() && !is_email(&contact.email) {
            return Err(ContactProblem::Email);
        }
        if contact.serial_claims && contact.email.is_empty() {
            return Err(ContactProblem::ClaimsWithoutEmail);
        }
        Ok(contact)
    }
}

impl Vendor {
    /// Who a claim of serial issues goes to: the primary contact for serials among those
    /// that receive claims, or else the first of them, and the others in copy; `None`
    /// when no contact receives claims with an address
    /// (docs/specs/serials/late-issues.md, item 12).
    ///
    /// Koha: `C4::Letters::SendAlerts` (`claimissues`: contacts with `claimissues`,
    /// ordered `serialsprimary DESC`, the first in `To` and the rest in `Cc`)
    #[must_use]
    pub fn claim_recipients(&self) -> Option<(&Contact, Vec<&Contact>)> {
        let mut claims: Vec<&Contact> = self
            .contacts
            .iter()
            .filter(|contact| contact.serial_claims && !contact.email.is_empty())
            .collect();
        // A stable sort keeps the staff's order among the others, as MySQL's order of
        // equal rows usually does.
        claims.sort_by_key(|contact| !contact.serials_primary);
        let mut claims = claims.into_iter();
        let to = claims.next()?;
        Some((to, claims.collect()))
    }

    /// The vendor as stored: texts trimmed and empty contact rows dropped (items 1 to 4).
    ///
    /// # Errors
    /// [`VendorRefusal`] naming the first rule broken; a contact's problem names its row,
    /// counted from 1 among the rows sent.
    pub fn checked(self) -> Result<Self, VendorRefusal> {
        let name = self.name.trim().to_owned();
        if name.is_empty() {
            return Err(VendorRefusal::NameMissing);
        }
        if name.chars().count() > MAX_NAME {
            return Err(VendorRefusal::NameTooLong);
        }
        let notes = self.notes.trim().to_owned();
        if notes.chars().count() > MAX_NOTES {
            return Err(VendorRefusal::NotesTooLong);
        }
        let mut contacts = Vec::new();
        let mut primary = false;
        for (index, contact) in self.contacts.into_iter().enumerate() {
            if contact.is_empty() {
                continue;
            }
            let row = index + 1;
            let contact = contact
                .checked()
                .map_err(|problem| VendorRefusal::Contact { row, problem })?;
            if contact.serials_primary {
                if primary {
                    return Err(VendorRefusal::Contact {
                        row,
                        problem: ContactProblem::SecondPrimary,
                    });
                }
                primary = true;
            }
            contacts.push(contact);
        }
        if contacts.len() > MAX_CONTACTS {
            return Err(VendorRefusal::TooManyContacts {
                count: contacts.len(),
            });
        }
        Ok(Self {
            name,
            active: self.active,
            notes,
            contacts,
        })
    }
}

fn within(text: &str, most: usize, field: ContactField) -> Result<String, ContactProblem> {
    let text = text.trim();
    if text.chars().count() > most {
        return Err(ContactProblem::TooLong(field));
    }
    Ok(text.to_owned())
}

/// Text before and after one `@`, with no space, as a patron's address is checked.
fn is_email(text: &str) -> bool {
    text.split_once('@')
        .is_some_and(|(user, host)| !user.is_empty() && !host.is_empty() && !host.contains('@'))
        && !text.chars().any(char::is_whitespace)
}

/// A field of a contact, for the refusal that names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContactField {
    /// The name.
    Name,
    /// The position.
    Position,
    /// The phone.
    Phone,
    /// The other phone.
    OtherPhone,
    /// The e-mail address.
    Email,
    /// The notes.
    Notes,
}

impl ContactField {
    /// The field's name in forms and messages.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Position => "position",
            Self::Phone => "phone",
            Self::OtherPhone => "other_phone",
            Self::Email => "email",
            Self::Notes => "notes",
        }
    }
}

/// What is wrong with one contact (items 2 and 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ContactProblem {
    /// A text is longer than its field takes.
    #[error("the {} is too long", .0.as_str())]
    TooLong(ContactField),
    /// The e-mail address lacks text before or after one `@`, or holds a space.
    #[error("the e-mail address is not valid")]
    Email,
    /// The contact receives serial claims but has no e-mail address to receive them.
    #[error("a contact that receives serial claims needs an e-mail address")]
    ClaimsWithoutEmail,
    /// Another contact is already primary for serials.
    #[error("only one contact can be primary for serials")]
    SecondPrimary,
}

impl ContactProblem {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::TooLong(_) => "vendor-error-contact-too-long",
            Self::Email => "vendor-error-contact-email",
            Self::ClaimsWithoutEmail => "vendor-error-contact-claims-email",
            Self::SecondPrimary => "vendor-error-contact-second-primary",
        }
    }
}

/// Why a vendor was refused (items 1 to 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VendorRefusal {
    /// The name is empty.
    #[error("the vendor needs a name")]
    NameMissing,
    /// The name is longer than 200 characters.
    #[error("the vendor's name takes at most 200 characters")]
    NameTooLong,
    /// The notes are longer than 2,000 characters.
    #[error("the vendor's notes take at most 2,000 characters")]
    NotesTooLong,
    /// More than 50 contacts remain once empty rows are dropped.
    #[error("{count} contacts; a vendor has at most 50")]
    TooManyContacts {
        /// Contacts sent that are not empty.
        count: usize,
    },
    /// A contact breaks its rule.
    #[error("contact {row}: {problem}")]
    Contact {
        /// The row, counted from 1 among the rows sent.
        row: usize,
        /// What is wrong.
        problem: ContactProblem,
    },
}

impl VendorRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NameMissing => "vendor-error-name-missing",
            Self::NameTooLong => "vendor-error-name-too-long",
            Self::NotesTooLong => "vendor-error-notes-too-long",
            Self::TooManyContacts { .. } => "vendor-error-too-many-contacts",
            Self::Contact { problem, .. } => problem.message_key(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vendor(contacts: Vec<Contact>) -> Vendor {
        Vendor {
            name: "  Agência Periódicos Sul ".into(),
            active: true,
            notes: String::new(),
            contacts,
        }
    }

    fn claims(email: &str) -> Contact {
        Contact {
            name: "Atendimento".into(),
            email: email.into(),
            serial_claims: true,
            ..Contact::default()
        }
    }

    #[test]
    fn texts_are_trimmed_and_empty_rows_dropped() {
        let checked = vendor(vec![
            Contact {
                phone: "   ".into(),
                ..Contact::default()
            },
            claims(" reclamacoes@example.org "),
        ])
        .checked()
        .unwrap();
        assert_eq!(checked.name, "Agência Periódicos Sul");
        assert_eq!(checked.contacts.len(), 1);
        assert_eq!(checked.contacts[0].email, "reclamacoes@example.org");
    }

    #[test]
    fn a_row_with_only_a_flag_is_kept() {
        let only_flag = Contact {
            serials_primary: true,
            ..Contact::default()
        };
        assert!(!only_flag.is_empty());
        assert_eq!(vendor(vec![only_flag]).checked().unwrap().contacts.len(), 1);
    }

    #[test]
    fn claims_need_an_email_and_the_row_is_named() {
        let refused = vendor(vec![Contact::default(), claims("")]).checked();
        assert_eq!(
            refused,
            Err(VendorRefusal::Contact {
                row: 2,
                problem: ContactProblem::ClaimsWithoutEmail
            })
        );
    }

    #[test]
    fn an_address_needs_text_around_one_at_sign() {
        for bad in ["sem-arroba", "@example.org", "nome@", "a@b@c", "a b@c"] {
            assert_eq!(
                vendor(vec![claims(bad)]).checked(),
                Err(VendorRefusal::Contact {
                    row: 1,
                    problem: ContactProblem::Email
                }),
                "{bad}"
            );
        }
    }

    #[test]
    fn only_one_contact_is_primary_for_serials() {
        let primary = Contact {
            serials_primary: true,
            ..claims("a@example.org")
        };
        assert_eq!(
            vendor(vec![primary.clone(), primary]).checked(),
            Err(VendorRefusal::Contact {
                row: 2,
                problem: ContactProblem::SecondPrimary
            })
        );
    }

    #[test]
    fn limits_are_refused() {
        let mut long = vendor(Vec::new());
        long.name = "n".repeat(MAX_NAME + 1);
        assert_eq!(long.checked(), Err(VendorRefusal::NameTooLong));
        let mut empty = vendor(Vec::new());
        empty.name = "  ".into();
        assert_eq!(empty.checked(), Err(VendorRefusal::NameMissing));
        let mut notes = vendor(Vec::new());
        notes.notes = "n".repeat(MAX_NOTES + 1);
        assert_eq!(notes.checked(), Err(VendorRefusal::NotesTooLong));
        let many = vendor(vec![claims("a@example.org"); MAX_CONTACTS + 1]);
        assert_eq!(
            many.checked(),
            Err(VendorRefusal::TooManyContacts {
                count: MAX_CONTACTS + 1
            })
        );
        let phone = Contact {
            phone: "9".repeat(MAX_CONTACT_TEXT + 1),
            ..Contact::default()
        };
        assert_eq!(
            vendor(vec![phone]).checked(),
            Err(VendorRefusal::Contact {
                row: 1,
                problem: ContactProblem::TooLong(ContactField::Phone)
            })
        );
        assert!(
            vendor(vec![claims("a@example.org"); MAX_CONTACTS])
                .checked()
                .is_ok()
        );
    }

    #[test]
    fn a_claim_goes_to_the_primary_claims_contact_with_the_others_in_copy() {
        let primary = Contact {
            serials_primary: true,
            ..claims("primario@example.org")
        };
        let other = Contact {
            name: "Outro".into(),
            ..claims("outro@example.org")
        };
        let no_claims = Contact {
            email: "vendas@example.org".into(),
            serials_primary: false,
            ..Contact::default()
        };
        let sent = vendor(vec![
            no_claims.clone(),
            claims("primeiro@example.org"),
            other.clone(),
            primary.clone(),
        ]);
        let (to, copies) = sent.claim_recipients().unwrap();
        assert_eq!(to.email, "primario@example.org");
        let copies: Vec<&str> = copies.iter().map(|c| c.email.as_str()).collect();
        assert_eq!(copies, ["primeiro@example.org", "outro@example.org"]);

        // Without a primary one, the first claims contact in the staff's order.
        let plain = vendor(vec![other.clone(), claims("segundo@example.org")]);
        let (to, copies) = plain.claim_recipients().unwrap();
        assert_eq!(to.email, "outro@example.org");
        assert_eq!(copies.len(), 1);

        // A primary contact for serials that does not receive claims is not one.
        let primary_only = Contact {
            serial_claims: false,
            ..primary
        };
        assert!(
            vendor(vec![primary_only, no_claims])
                .claim_recipients()
                .is_none()
        );
        assert!(vendor(Vec::new()).claim_recipients().is_none());
    }
}
