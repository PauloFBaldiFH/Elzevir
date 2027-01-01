// SPDX-License-Identifier: GPL-3.0-or-later
//! Which person of a provider is which patron
//! (docs/specs/operations/institutional-login.md, section 5).

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Email, NamedProvider, ProviderError, ProviderId};
use crate::patron_account::PatronIdentity;
use crate::staff::StaffId;
use elzevir_domain::patron::PatronId;

/// The longest name of a field of a provider.
const MAX_FIELD_CHARS: usize = 100;

/// What the first sign-in of a patron finds the record by (item 26).
///
/// Koha: `identity_providers.matchpoint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindBy {
    /// The number of the person at the institution, kept in the record.
    ExternalId,
    /// The number of the card.
    CardNumber,
    /// The e-mail, which another person may have tomorrow.
    Email,
}

impl FindBy {
    /// Every way, the one recommended first.
    pub const ALL: [Self; 3] = [Self::ExternalId, Self::CardNumber, Self::Email];

    /// Its stable name, stored and in forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExternalId => "external_id",
            Self::CardNumber => "card_number",
            Self::Email => "email",
        }
    }

    /// The way of this stable name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|way| way.as_str() == text)
    }
}

/// How a provider signs the patrons in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronOffer {
    /// What the first sign-in finds the record by.
    pub find_by: FindBy,
    /// The field of the provider that has that number. The e-mail has a field of the
    /// standard, so none is written for it.
    pub field: Option<String>,
}

impl PatronOffer {
    /// What the first sign-in finds the record by, and the field after it, for the History.
    #[must_use]
    pub fn told(&self) -> String {
        let field = self.field.as_deref().unwrap_or_default();
        format!("{} {field}", self.find_by.as_str())
    }

    /// The offer as stored; `None` when a number is looked for and its field has no name.
    #[must_use]
    pub fn checked(self) -> Option<Self> {
        if self.find_by == FindBy::Email {
            return Some(Self {
                field: None,
                ..self
            });
        }
        let field = self.field?.trim().to_owned();
        let named = !field.is_empty()
            && field.chars().count() <= MAX_FIELD_CHARS
            && !field
                .chars()
                .any(|one| one.is_whitespace() || one.is_control());
        named.then_some(Self {
            field: Some(field),
            ..self
        })
    }
}

/// A person a provider proved, who wants to enter as a patron. Nothing of it goes to the
/// audit log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrival {
    /// The provider.
    pub provider: NamedProvider,
    /// How it was offered to the patrons when the person was sent there: the number came in
    /// the field that this names.
    pub offer: PatronOffer,
    /// The number of the person there.
    pub subject: String,
    /// The number in the field that the offer names.
    pub number: Option<String>,
    /// The e-mail, when the provider says that it is of this person.
    pub verified_email: Option<String>,
    /// When.
    pub at: Timestamp,
}

impl Arrival {
    /// The e-mail to look for: only one that the provider says is of this person.
    #[must_use]
    pub fn verified(email: Option<Email>) -> Option<String> {
        email
            .filter(|email| email.verified)
            .map(|email| email.address)
    }
}

/// A change of the links of the patrons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronLinkCommand {
    /// Links the only patron that the arrival finds (item 27).
    Link(Box<Arrival>),
    /// Undoes the links of a patron at a provider (item 30).
    Unlink {
        /// The patron.
        patron: PatronId,
        /// The provider.
        provider: NamedProvider,
    },
}

impl PatronLinkCommand {
    /// Stable name, in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Link(_) => "patrons.link_sign_in",
            Self::Unlink { .. } => "patrons.unlink_sign_in",
        }
    }

    /// The provider it is about.
    #[must_use]
    pub const fn provider(&self) -> &NamedProvider {
        match self {
            Self::Link(arrival) => &arrival.provider,
            Self::Unlink { provider, .. } => provider,
        }
    }
}

/// Why nobody was linked or unlinked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum PatronLinkRefusal {
    /// No record, more than one, or a record of another person of the provider. The three are
    /// one answer, because the difference would tell a stranger who is a patron.
    #[error("the arrival finds no patron of its own")]
    NotFound,
    /// The provider is gone, was renamed, or does not sign the patrons in, or not as before.
    #[error("the provider changed")]
    ProviderChanged,
    /// It is the only way the patron enters by, so it is undone at the desk (item 35).
    #[error("the patron enters by nothing else")]
    OnlyWay,
}

/// Why a person did not enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PatronLinkError {
    /// A refusal to explain.
    #[error(transparent)]
    Refused(#[from] PatronLinkRefusal),
    /// The account may not.
    #[error("the account may not change the links of patrons")]
    Denied,
    /// The database did not answer.
    #[error("the links are unavailable")]
    Unavailable,
}

/// A provider that a patron enters by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronLink {
    /// Its number and its name.
    pub provider: NamedProvider,
    /// Since when.
    pub linked_at: Timestamp,
}

/// Port: the links of the patrons.
pub trait PatronLinks: Send + Sync {
    /// The patron of `arrival`: the one linked, or the only one it finds, who is linked now.
    ///
    /// # Errors
    ///
    /// See [`PatronLinkError`].
    fn sign_in(&self, arrival: Arrival) -> Result<PatronIdentity, PatronLinkError>;

    /// The providers `patron` enters by, by name.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn of_patron(&self, patron: PatronId) -> Result<Vec<PatronLink>, ProviderError>;

    /// The patron linked to `subject` of `provider`, linking nobody.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn known(
        &self,
        provider: ProviderId,
        subject: &str,
    ) -> Result<Option<PatronIdentity>, ProviderError>;

    /// The providers that `patron` enters by instead of the password kept here: those offered
    /// to the patrons where they are linked, while the library accepts nothing else (item
    /// 33). None when the password opens.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn instead_of_password(&self, patron: PatronId) -> Result<Vec<ProviderId>, ProviderError>;

    /// How many patrons are linked at `provider`.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn patrons_at(&self, provider: ProviderId) -> Result<u32, ProviderError>;

    /// How many patrons a first sign-in by `find_by` could find.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn found_by(&self, find_by: FindBy) -> Result<u32, ProviderError>;

    /// Undoes the links of `patron` at `provider`, for `staff` or for the patron.
    ///
    /// # Errors
    ///
    /// See [`PatronLinkError`].
    fn unlink(
        &self,
        staff: Option<StaffId>,
        patron: PatronId,
        provider: NamedProvider,
    ) -> Result<(), PatronLinkError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_looked_for_only_in_a_field_with_a_name() {
        let offer = |find_by, field: Option<&str>| {
            PatronOffer {
                find_by,
                field: field.map(str::to_owned),
            }
            .checked()
            .map(|offer| offer.field)
        };
        let named = Some(Some("matricula".to_owned()));
        assert_eq!(offer(FindBy::ExternalId, Some(" matricula ")), named);
        assert_eq!(offer(FindBy::CardNumber, Some("matricula")), named);
        for wrong in [None, Some(""), Some("  "), Some("two words"), Some("a\nb")] {
            assert_eq!(offer(FindBy::ExternalId, wrong), None, "{wrong:?}");
        }
        assert_eq!(offer(FindBy::ExternalId, Some(&"a".repeat(101))), None);
        // The e-mail has a field of its own.
        assert_eq!(offer(FindBy::Email, Some("matricula")), Some(None));
        assert_eq!(offer(FindBy::Email, None), Some(None));
    }

    #[test]
    fn an_email_counts_only_when_the_provider_says_whose_it_is() {
        let email = |verified| Email {
            address: "ana@example.edu".to_owned(),
            verified,
        };
        assert_eq!(Arrival::verified(None), None);
        assert_eq!(Arrival::verified(Some(email(false))), None);
        let kept = Arrival::verified(Some(email(true)));
        assert_eq!(kept.as_deref(), Some("ana@example.edu"));
    }

    #[test]
    fn each_way_has_a_stable_name() {
        for way in FindBy::ALL {
            assert_eq!(FindBy::parse(way.as_str()), Some(way));
        }
        assert_eq!(FindBy::parse("cpf"), None);
    }
}
