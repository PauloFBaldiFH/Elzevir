// SPDX-License-Identifier: GPL-3.0-or-later
//! A vendor and its contacts, and the rules of one vendor (docs/specs/acquisitions/vendors.md,
//! items 1 to 4, 19 and 20). Vendors are entities of their own: the LC ontology has none.

use serde::{Deserialize, Serialize};

use super::purchasing::{Purchasing, PurchasingRefusal};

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

/// A vendor as staff type it (items 1 and 14 to 19).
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
    /// What acquisitions need from it (items 14 to 19).
    #[serde(default)]
    pub purchasing: Purchasing,
}

/// A person or desk at the vendor (items 2 and 20). Empty texts mean "none".
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a column of Koha's `aqcontacts` that staff tick on its own"
)]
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
    /// A fax number (item 20).
    #[serde(default)]
    pub fax: String,
    /// Receives the orders (item 20; Koha: `orderacquisition`).
    #[serde(default)]
    pub orders: bool,
    /// Receives acquisitions claims (item 20; Koha: `claimacquisition`).
    #[serde(default)]
    pub acquisitions_claims: bool,
    /// The vendor's primary contact for acquisitions (item 20; Koha: `acqprimary`).
    #[serde(default)]
    pub acquisitions_primary: bool,
}

impl Contact {
    /// Whether nothing was typed or ticked, so the row is dropped (item 3; Koha:
    /// `checkContactOrInterface`).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.texts().iter().all(|text| text.trim().is_empty())
            && !self.serial_claims
            && !self.serials_primary
            && !self.orders
            && !self.acquisitions_claims
            && !self.acquisitions_primary
    }

    /// Whether item 2 accepts the address: text before and after one `@`, with no space.
    #[must_use]
    pub fn accepts_email(text: &str) -> bool {
        is_email(text)
    }

    fn texts(&self) -> [&str; 7] {
        [
            &self.name,
            &self.position,
            &self.phone,
            &self.other_phone,
            &self.fax,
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
            fax: short(&self.fax, ContactField::Fax)?,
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
        if (contact.orders || contact.acquisitions_claims) && contact.email.is_empty() {
            return Err(ContactProblem::AcquisitionsWithoutEmail);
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

    /// Who a basket's order goes to: the primary contact for acquisitions among those
    /// that receive orders, or else the first of them, and the others in copy; `None`
    /// when no contact receives orders (docs/specs/acquisitions/orders.md, item 8). A
    /// contact that receives orders always has an address ([`Contact::checked`]), so
    /// Koha's refusal when the first one has none cannot arise.
    ///
    /// Koha: `C4::Letters::SendAlerts` (`orderacquisition`: contacts with
    /// `orderacquisition`, ordered `acqprimary DESC`, the first in `To` and the rest in
    /// `Cc`)
    #[must_use]
    pub fn order_recipients(&self) -> Option<(&Contact, Vec<&Contact>)> {
        let mut orders: Vec<&Contact> = self
            .contacts
            .iter()
            .filter(|contact| contact.orders && !contact.email.is_empty())
            .collect();
        // A stable sort keeps the staff's order among the others, as for claims.
        orders.sort_by_key(|contact| !contact.acquisitions_primary);
        let mut orders = orders.into_iter();
        let to = orders.next()?;
        Some((to, orders.collect()))
    }

    /// Who a claim of late order lines goes to: the primary contact for acquisitions among
    /// those that receive acquisitions claims with an address, or else the first of them,
    /// and the others in copy; `None` when no such contact
    /// (docs/specs/acquisitions/late-orders.md, item 11).
    ///
    /// Koha: `C4::Letters::SendAlerts` (`claimacquisition`: contacts with
    /// `claimacquisition`, ordered `acqprimary DESC`, the first in `To` and the rest in
    /// `Cc`)
    #[must_use]
    pub fn acquisitions_claim_recipients(&self) -> Option<(&Contact, Vec<&Contact>)> {
        let mut claims: Vec<&Contact> = self
            .contacts
            .iter()
            .filter(|contact| contact.acquisitions_claims && !contact.email.is_empty())
            .collect();
        // A stable sort keeps the staff's order among the others, as for orders.
        claims.sort_by_key(|contact| !contact.acquisitions_primary);
        let mut claims = claims.into_iter();
        let to = claims.next()?;
        Some((to, claims.collect()))
    }

    /// The vendor as stored: texts trimmed and empty contact rows dropped (items 1 to 4,
    /// 14 to 20).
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
        let purchasing = self
            .purchasing
            .checked(&name)
            .map_err(VendorRefusal::Purchasing)?;
        let mut contacts = Vec::new();
        let mut serials_primary = false;
        let mut acquisitions_primary = false;
        for (index, contact) in self.contacts.into_iter().enumerate() {
            if contact.is_empty() {
                continue;
            }
            let row = index + 1;
            let refused = |problem| VendorRefusal::Contact { row, problem };
            let contact = contact.checked().map_err(refused)?;
            if contact.serials_primary {
                if serials_primary {
                    return Err(refused(ContactProblem::SecondPrimary));
                }
                serials_primary = true;
            }
            if contact.acquisitions_primary {
                if acquisitions_primary {
                    return Err(refused(ContactProblem::SecondAcquisitionsPrimary));
                }
                acquisitions_primary = true;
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
            purchasing,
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

/// Whether it is an e-mail address: text before and after one `@`, with no space, as a
/// patron's address is checked.
#[must_use]
pub fn is_email(text: &str) -> bool {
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
    /// The fax.
    Fax,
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
            Self::Fax => "fax",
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
    /// The contact receives orders or acquisitions claims but has no e-mail address
    /// (item 20).
    #[error("a contact that receives orders or acquisitions claims needs an e-mail address")]
    AcquisitionsWithoutEmail,
    /// Another contact is already primary for acquisitions (item 20).
    #[error("only one contact can be primary for acquisitions")]
    SecondAcquisitionsPrimary,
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
            Self::AcquisitionsWithoutEmail => "vendor-error-contact-acquisitions-email",
            Self::SecondAcquisitionsPrimary => "vendor-error-contact-second-acquisitions-primary",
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
    /// An acquisitions field breaks its rule (items 14 to 19).
    #[error(transparent)]
    Purchasing(PurchasingRefusal),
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
            Self::Purchasing(refusal) => refusal.message_key(),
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
            purchasing: Purchasing::new_vendor(),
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
    fn acquisitions_contacts_need_an_email_and_one_primary() {
        let orders = Contact {
            name: "Pedidos".into(),
            orders: true,
            ..Contact::default()
        };
        assert!(
            !Contact {
                acquisitions_primary: true,
                ..Contact::default()
            }
            .is_empty()
        );
        assert_eq!(
            vendor(vec![orders.clone()]).checked(),
            Err(VendorRefusal::Contact {
                row: 1,
                problem: ContactProblem::AcquisitionsWithoutEmail
            })
        );
        let claims_only = Contact {
            acquisitions_claims: true,
            ..Contact::default()
        };
        assert_eq!(
            vendor(vec![claims_only]).checked(),
            Err(VendorRefusal::Contact {
                row: 1,
                problem: ContactProblem::AcquisitionsWithoutEmail
            })
        );
        let primary = Contact {
            acquisitions_primary: true,
            email: "pedidos@example.org".into(),
            ..orders
        };
        assert_eq!(
            vendor(vec![primary.clone(), primary.clone()]).checked(),
            Err(VendorRefusal::Contact {
                row: 2,
                problem: ContactProblem::SecondAcquisitionsPrimary
            })
        );
        let fax = Contact {
            fax: " 5555 ".into(),
            ..Contact::default()
        };
        let checked = vendor(vec![primary, fax]).checked().unwrap();
        assert_eq!(checked.contacts[1].fax, "5555");
    }

    #[test]
    fn an_acquisitions_field_refusal_is_the_vendors() {
        let mut long = vendor(Vec::new());
        long.purchasing.kind = "k".repeat(101);
        assert_eq!(
            long.checked(),
            Err(VendorRefusal::Purchasing(PurchasingRefusal::TooLong(
                crate::acquisitions::purchasing::PurchasingField::Kind
            )))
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

    #[test]
    fn an_order_goes_to_the_primary_orders_contact_with_the_others_in_copy() {
        let orders = |email: &str| Contact {
            email: email.into(),
            orders: true,
            ..Contact::default()
        };
        let primary = Contact {
            acquisitions_primary: true,
            ..orders("compras@example.org")
        };
        let claims_only = claims("reclamacoes@example.org");
        let sent = vendor(vec![
            claims_only.clone(),
            orders("primeiro@example.org"),
            primary.clone(),
            orders("outro@example.org"),
        ]);
        let (to, copies) = sent.order_recipients().unwrap();
        assert_eq!(to.email, "compras@example.org");
        let copies: Vec<&str> = copies.iter().map(|c| c.email.as_str()).collect();
        assert_eq!(copies, ["primeiro@example.org", "outro@example.org"]);
        let primary_only = Contact {
            orders: false,
            ..primary
        };
        assert!(
            vendor(vec![primary_only, claims_only])
                .order_recipients()
                .is_none()
        );
    }

    #[test]
    fn an_order_claim_goes_to_the_primary_claims_contact_with_the_others_in_copy() {
        let claimed = |email: &str| Contact {
            email: email.into(),
            acquisitions_claims: true,
            ..Contact::default()
        };
        let primary = Contact {
            acquisitions_primary: true,
            ..claimed("chefia@example.org")
        };
        let no_address = claimed("");
        let serials_only = claims("periodicos@example.org");
        let sent = vendor(vec![
            serials_only.clone(),
            claimed("primeiro@example.org"),
            no_address,
            primary.clone(),
            claimed("outro@example.org"),
        ]);
        let (to, copies) = sent.acquisitions_claim_recipients().unwrap();
        assert_eq!(to.email, "chefia@example.org");
        let copies: Vec<&str> = copies.iter().map(|c| c.email.as_str()).collect();
        assert_eq!(copies, ["primeiro@example.org", "outro@example.org"]);
        let primary_only = Contact {
            acquisitions_claims: false,
            ..primary
        };
        assert!(
            vendor(vec![primary_only, serials_only])
                .acquisitions_claim_recipients()
                .is_none()
        );
    }
}
