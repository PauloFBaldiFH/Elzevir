// SPDX-License-Identifier: GPL-3.0-or-later
//! The partner libraries: who books and copies are exchanged with
//! (docs/specs/circulation/interlibrary-loan.md, section 2).

use elzevir_domain::acquisitions::vendor::is_email;
use serde::{Deserialize, Serialize};

use super::partner_system::{PartnerSystem, SystemProblem};
use crate::authority_duplicates::folded;
use crate::staff::StaffId;

/// Most characters of a name, and of a contact.
pub const MAX_NAME_CHARS: usize = 200;
/// Most characters of a code, and of a telephone number.
pub const MAX_SHORT_CHARS: usize = 50;
/// Most characters of an e-mail address.
pub const MAX_EMAIL_CHARS: usize = 254;
/// Most characters of an address, and of a note.
pub const MAX_LONG_CHARS: usize = 1_000;
/// Most days a partner lends for.
pub const MAX_LOAN_DAYS: u16 = 365;
/// Partners on one page of their list.
pub const PARTNERS_PAGE_SIZE: usize = 50;

/// A partner library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PartnerId(pub i64);

/// What the library says of a partner (item 6). A text that is not said is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerDetails {
    /// The name.
    pub name: String,
    /// The symbol other libraries know it by, such as its ISIL.
    pub code: String,
    /// Who answers there.
    pub contact: String,
    /// The e-mail address.
    pub email: String,
    /// The telephone number.
    pub phone: String,
    /// Where a book is sent back to.
    pub address: String,
    /// Whether it lends us books.
    pub lends_books: bool,
    /// Whether it sends us copies of articles and chapters.
    pub sends_copies: bool,
    /// For how many days it usually lends.
    pub loan_days: Option<u16>,
    /// For how many days we usually lend to it.
    #[serde(default)]
    pub borrow_days: Option<u16>,
    /// A note for the staff.
    pub note: String,
    /// Whether it is offered for a new request.
    pub in_use: bool,
}

/// A text field of a partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartnerField {
    /// The name.
    Name,
    /// The code.
    Code,
    /// The contact.
    Contact,
    /// The e-mail address.
    Email,
    /// The telephone number.
    Phone,
    /// The address.
    Address,
    /// The note.
    Note,
}

impl PartnerField {
    /// The most characters it takes.
    #[must_use]
    pub const fn most(self) -> usize {
        match self {
            Self::Name | Self::Contact => MAX_NAME_CHARS,
            Self::Code | Self::Phone => MAX_SHORT_CHARS,
            Self::Email => MAX_EMAIL_CHARS,
            Self::Address | Self::Note => MAX_LONG_CHARS,
        }
    }

    /// The text as stored: trimmed, and with no control character but the line breaks of an
    /// address or of a note.
    fn checked(self, text: &str) -> Result<String, PartnerRefusal> {
        let text = text.trim().replace("\r\n", "\n");
        let lines = matches!(self, Self::Address | Self::Note);
        let odd = |c: char| c.is_control() && !(lines && c == '\n');
        if text.chars().count() > self.most() || text.chars().any(odd) {
            return Err(PartnerRefusal::BadText(self));
        }
        Ok(text)
    }
}

impl PartnerDetails {
    /// The details as stored: the texts trimmed.
    ///
    /// # Errors
    ///
    /// Why they are not taken.
    pub fn checked(&self) -> Result<Self, PartnerRefusal> {
        let details = Self {
            name: PartnerField::Name.checked(&self.name)?,
            code: PartnerField::Code.checked(&self.code)?,
            contact: PartnerField::Contact.checked(&self.contact)?,
            email: PartnerField::Email.checked(&self.email)?,
            phone: PartnerField::Phone.checked(&self.phone)?,
            address: PartnerField::Address.checked(&self.address)?,
            note: PartnerField::Note.checked(&self.note)?,
            ..self.clone()
        };
        if details.name.is_empty() {
            return Err(PartnerRefusal::NoName);
        }
        if !details.email.is_empty() && !is_email(&details.email) {
            return Err(PartnerRefusal::BadEmail(details.email));
        }
        if [details.loan_days, details.borrow_days]
            .into_iter()
            .flatten()
            .any(|days| days == 0 || days > MAX_LOAN_DAYS)
        {
            return Err(PartnerRefusal::LoanDays);
        }
        Ok(details)
    }

    /// Whether `other` has the same name or the same code (item 7).
    fn repeats(&self, other: &Self) -> bool {
        folded(&self.name) == folded(&other.name)
            || (!self.code.is_empty() && self.code.to_lowercase() == other.code.to_lowercase())
    }

    /// Whether every word of `asked` is in one of the texts the list is searched by, whatever
    /// the case and the accents (item 12).
    #[must_use]
    pub fn matches(&self, asked: &str) -> bool {
        let said = [
            &self.name,
            &self.code,
            &self.contact,
            &self.email,
            &self.address,
        ]
        .map(|text| folded(text))
        .join(" ");
        folded(asked)
            .split_whitespace()
            .all(|word| said.contains(word))
    }
}

/// A change of the registry of partners.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartnerCommand {
    /// A new partner.
    Add(PartnerDetails),
    /// Anything else about one.
    Change {
        /// Which partner.
        partner: PartnerId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: PartnerDetails,
    },
    /// Deletes one created by mistake (item 9).
    Delete {
        /// Which partner.
        partner: PartnerId,
        /// The version the person read.
        row_version: i64,
    },
    /// Says what its system is, or says it again (item 114).
    SetSystem {
        /// Which partner.
        partner: PartnerId,
        /// The version the person read.
        row_version: i64,
        /// The system, with the name of the file of its code.
        system: Box<PartnerSystem>,
        /// Whether the code is a new one.
        new_code: bool,
    },
    /// Takes its system off (item 116).
    RemoveSystem {
        /// Which partner.
        partner: PartnerId,
        /// The version the person read.
        row_version: i64,
    },
}

impl PartnerCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "interlibrary.add_partner",
            Self::Change { .. } => "interlibrary.change_partner",
            Self::Delete { .. } => "interlibrary.delete_partner",
            Self::SetSystem { .. } => "interlibrary.set_partner_system",
            Self::RemoveSystem { .. } => "interlibrary.remove_partner_system",
        }
    }
}

/// Why a partner was not changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PartnerRefusal {
    /// No partner has this number.
    #[error("no such partner")]
    Unknown,
    /// Somebody changed it since it was read.
    #[error("it was changed meanwhile")]
    Stale,
    /// It has no name.
    #[error("a partner needs a name")]
    NoName,
    /// A text is too long, or has a character that is not text.
    #[error("the {0:?} is too long or has a control character")]
    BadText(PartnerField),
    /// The e-mail is not an address.
    #[error("{0:?} is not an e-mail address")]
    BadEmail(String),
    /// The days of loan are out of range.
    #[error("a partner lends for 1 to {MAX_LOAN_DAYS} days")]
    LoanDays,
    /// Another partner has the name or the code.
    #[error("the partner {0:?} has this name or code")]
    Repeated(String),
    /// It has requests, or was asked for some (item 24).
    #[error("{0} requests name it")]
    HasRequests(u64),
    /// What is said of its system is not taken (item 114).
    #[error(transparent)]
    System(#[from] SystemProblem),
    /// It has no system to take off.
    #[error("it has no system")]
    NoSystem,
}

/// A partner as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partner {
    /// Which partner.
    pub id: PartnerId,
    /// What the library says of it.
    pub details: PartnerDetails,
    /// The version, for a change.
    pub row_version: i64,
}

/// The partner of `all`, other than `own`, that has the name or the code of `details`
/// (item 7).
#[must_use]
pub fn repeated<'a>(
    all: &'a [Partner],
    own: Option<PartnerId>,
    details: &PartnerDetails,
) -> Option<&'a Partner> {
    all.iter()
        .find(|one| Some(one.id) != own && details.repeats(&one.details))
}

/// A page of the list of partners.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartnerPage {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page.
    pub partners: Vec<Partner>,
}

/// The page at `offset` of the partners that match `asked`: those in use first, then by name
/// (item 12).
#[must_use]
pub fn page_of(mut partners: Vec<Partner>, asked: &str, offset: usize) -> PartnerPage {
    partners.retain(|one| one.details.matches(asked));
    partners.sort_by_cached_key(|one| (!one.details.in_use, folded(&one.details.name), one.id));
    PartnerPage {
        total: partners.len(),
        partners: partners
            .into_iter()
            .skip(offset)
            .take(PARTNERS_PAGE_SIZE)
            .collect(),
    }
}

/// The partners could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PartnerError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] PartnerRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("partners unavailable: {0}")]
    Unavailable(String),
}

/// Port: the registry of partners. The store implements it.
pub trait Partners: Send + Sync {
    /// The partners that match `asked`, from `offset`, by [`page_of`].
    ///
    /// # Errors
    ///
    /// [`PartnerError::Unavailable`] when storage fails.
    fn partners(&self, asked: &str, offset: usize) -> Result<PartnerPage, PartnerError>;

    /// A partner; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [`PartnerError::Unavailable`] when storage fails.
    fn partner(&self, partner: PartnerId) -> Result<Option<Partner>, PartnerError>;

    /// The systems of the partners that have one, each with where its code is (item 114).
    ///
    /// # Errors
    ///
    /// [`PartnerError::Unavailable`] when storage fails.
    fn systems(&self) -> Result<Vec<(PartnerId, PartnerSystem)>, PartnerError>;

    /// Applies `command` for the staff account `actor`. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn change_partner(
        &self,
        actor: StaffId,
        command: PartnerCommand,
    ) -> Result<PartnerId, PartnerError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> PartnerDetails {
        PartnerDetails {
            name: name.to_owned(),
            in_use: true,
            ..PartnerDetails::default()
        }
    }

    fn partner(id: i64, details: PartnerDetails) -> Partner {
        Partner {
            id: PartnerId(id),
            details,
            row_version: 1,
        }
    }

    #[test]
    fn the_texts_are_trimmed_and_each_has_its_limit() {
        let typed = PartnerDetails {
            name: "  Biblioteca Fictícia ".to_owned(),
            address: " Rua A, 1\r\nCidade ".to_owned(),
            ..named("")
        };
        let kept = typed.checked().unwrap();
        assert_eq!(kept.name, "Biblioteca Fictícia");
        assert_eq!(kept.address, "Rua A, 1\nCidade");
        assert_eq!(named(" ").checked(), Err(PartnerRefusal::NoName));
        let long = named(&"x".repeat(MAX_NAME_CHARS + 1)).checked();
        assert_eq!(long, Err(PartnerRefusal::BadText(PartnerField::Name)));
        let odd = PartnerDetails {
            phone: "11\n22".to_owned(),
            ..named("A")
        };
        assert_eq!(
            odd.checked(),
            Err(PartnerRefusal::BadText(PartnerField::Phone))
        );
    }

    #[test]
    fn an_email_is_an_address_and_the_days_have_a_range() {
        let with = |email: &str, loan_days| PartnerDetails {
            email: email.to_owned(),
            loan_days,
            ..named("A")
        };
        assert!(with("ill@example.org", Some(1)).checked().is_ok());
        assert!(with("", None).checked().is_ok());
        assert_eq!(
            with("ill at example", None).checked(),
            Err(PartnerRefusal::BadEmail("ill at example".to_owned()))
        );
        for days in [0, MAX_LOAN_DAYS + 1] {
            assert_eq!(
                with("", Some(days)).checked(),
                Err(PartnerRefusal::LoanDays)
            );
        }
    }

    #[test]
    fn a_name_or_a_code_is_not_repeated() {
        let coded = |name: &str, code: &str| PartnerDetails {
            code: code.to_owned(),
            ..named(name)
        };
        let all = [
            partner(1, coded("Biblioteca Fictícia", "BR-Fic")),
            partner(2, named("Outra")),
        ];
        let who = |own: Option<i64>, details: &PartnerDetails| {
            repeated(&all, own.map(PartnerId), details).map(|one| one.id.0)
        };
        assert_eq!(who(None, &named("BIBLIOTECA FICTICIA")), Some(1));
        assert_eq!(who(None, &coded("Nova", "br-fic")), Some(1));
        assert_eq!(who(Some(1), &coded("Biblioteca Fictícia", "BR-Fic")), None);
        // Two with no code have no code in common.
        assert_eq!(who(None, &named("Nova")), None);
    }

    #[test]
    fn those_in_use_come_first_and_every_word_is_searched() {
        let old = PartnerDetails {
            in_use: false,
            ..named("Antiga")
        };
        let there = PartnerDetails {
            address: "Praça Central, São Paulo".to_owned(),
            ..named("Zeta")
        };
        let all = vec![
            partner(1, old),
            partner(2, there),
            partner(3, named("Beta")),
        ];
        let ids = |asked: &str, offset| {
            let page = page_of(all.clone(), asked, offset);
            let ids = page.partners.iter().map(|one| one.id.0).collect::<Vec<_>>();
            (page.total, ids)
        };
        assert_eq!(ids("", 0), (3, vec![3, 2, 1]));
        assert_eq!(ids("", 2), (3, vec![1]));
        assert_eq!(ids("sao zeta", 0), (1, vec![2]));
        assert_eq!(ids("sao beta", 0), (0, vec![]));
    }
}
