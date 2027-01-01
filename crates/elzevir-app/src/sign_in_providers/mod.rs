// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's sign-in: the providers the library registered and the port that keeps
//! them (docs/specs/operations/institutional-login.md, section 1).

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::staff::StaffId;

mod flow;
mod issuer;
mod links;
mod newcomers;
mod patrons;

pub use flow::{
    ATTEMPT_LASTS, Answer, Attempt, Begun, Email, FlowFailure, NotConfirmed, Person, ProviderFlow,
    ProviderOffers, Returned, Unfit,
};
pub use issuer::{Family, IssuerProblem};
pub use links::{
    AccountLinks, AccountProvider, INVITATION_LASTS, InvitationDigest, LinkCommand, LinkError,
    LinkRefusal, LinkedBy, NamedProvider, SESSION_AT_MOST, StaffLinks,
};
pub use newcomers::{Brings, Names, Newcomers};
pub use patrons::{
    Arrival, FindBy, PatronLink, PatronLinkCommand, PatronLinkError, PatronLinkRefusal,
    PatronLinks, PatronOffer,
};

/// Most providers a library has (item 1).
pub const MAX_PROVIDERS: usize = 5;
/// Most characters of a provider's name, which goes on a button.
pub const MAX_NAME_CHARS: usize = 60;
/// Most characters of an address or of a client identifier.
pub const MAX_TEXT_CHARS: usize = 500;
/// Most characters of a client secret.
pub const MAX_SECRET_CHARS: usize = 1_000;
/// Most domains of one institution at a provider that serves others too.
pub const MAX_DOMAINS: usize = 10;

/// A registered provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProviderId(pub i64);

impl fmt::Display for ProviderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Where the client secret stands. The secret itself is never here (item 6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SecretState {
    /// Nobody typed it here yet, or its file is gone, as after a backup is restored.
    #[default]
    Needed,
    /// It is in the private file of this name, which says nothing about the provider.
    Kept(String),
}

/// What the library writes about a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderEntry {
    /// The name on the button, as "Universidade".
    pub name: String,
    /// The issuer's address, where the provider's own configuration is read from.
    pub issuer: String,
    /// The identifier the provider gave this library.
    pub client_id: String,
    /// The domains of the institution, for a provider that also serves others (item 4).
    pub domains: Vec<String>,
    /// Whether it may be on the library's own network (item 5).
    pub own_network: bool,
    /// The client secret.
    pub secret: SecretState,
}

/// Why an entry cannot be kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ProviderProblem {
    /// The name is empty or too long.
    #[error("the name is empty or too long")]
    Name,
    /// The address cannot be an issuer's.
    #[error("the address: {0}")]
    Issuer(#[from] IssuerProblem),
    /// The identifier is empty, too long, or has spaces.
    #[error("the client identifier is not valid")]
    ClientId,
    /// The provider serves other institutions, and no domain says which is this one.
    #[error("the domain of the institution is needed")]
    DomainNeeded,
    /// A domain is not one, or there are too many.
    #[error("a domain is not valid")]
    Domain,
    /// The field of the provider with the number of the patron has no name (item 26).
    #[error("the field with the number of the patron is not named")]
    PatronField,
    /// The branch or the category of the new records is missing or gone (item 39).
    #[error("where the new records are made is not chosen")]
    NewcomerPlace,
}

impl ProviderEntry {
    /// The entry as stored: trimmed, and with what each kind of provider needs.
    ///
    /// # Errors
    ///
    /// The first [`ProviderProblem`], in the order of the form.
    pub fn checked(self) -> Result<Self, ProviderProblem> {
        let name = self.name.trim().to_owned();
        let shown = !name.chars().any(char::is_control);
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || !shown {
            return Err(ProviderProblem::Name);
        }
        let issuer = self.issuer.trim().to_owned();
        let family = Family::of(&issuer)?;
        let client_id = self.client_id.trim().to_owned();
        let sendable = client_id.bytes().all(|byte| byte.is_ascii_graphic());
        if client_id.is_empty() || client_id.len() > MAX_TEXT_CHARS || !sendable {
            return Err(ProviderProblem::ClientId);
        }
        let mut domains = Vec::new();
        for typed in &self.domains {
            let domain = typed.trim().trim_start_matches('@').to_ascii_lowercase();
            if domain.is_empty() || domains.contains(&domain) {
                continue;
            }
            if !issuer::is_domain(&domain) {
                return Err(ProviderProblem::Domain);
            }
            domains.push(domain);
        }
        if domains.len() > MAX_DOMAINS {
            return Err(ProviderProblem::Domain);
        }
        match family {
            Family::Google if domains.is_empty() => return Err(ProviderProblem::DomainNeeded),
            // Only Google says which domain a person is of; elsewhere the address decides.
            Family::Google => {}
            Family::Microsoft { .. } | Family::Own => domains.clear(),
        }
        Ok(Self {
            name,
            issuer,
            client_id,
            domains,
            ..self
        })
    }

    /// The only place the secret may go to: this issuer, for this client.
    #[must_use]
    pub fn secret_address(&self) -> String {
        format!("{} {}", self.issuer, self.client_id)
    }

    /// Whether `other` proves people in another way, so that a test of this one says nothing
    /// about it (item 12).
    #[must_use]
    pub fn proves_as(&self, other: &Self) -> bool {
        self.issuer == other.issuer
            && self.client_id == other.client_id
            && self.domains == other.domains
            && self.own_network == other.own_network
            && self.secret == other.secret
    }
}

/// A registered provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInProvider {
    /// Its number.
    pub id: ProviderId,
    /// Goes up with every change.
    pub row_version: i64,
    /// What the library wrote.
    pub entry: ProviderEntry,
    /// When a test of what is written passed last, and never when it changed after.
    pub tested_at: Option<Timestamp>,
    /// Whether the library offers it to the staff (item 15).
    pub for_staff: bool,
    /// How it signs the patrons in, when the library offers it to them (item 26).
    pub for_patrons: Option<PatronOffer>,
}

impl SignInProvider {
    /// Whether the staff enter by it now: it is offered, and what is written passed its test.
    #[must_use]
    pub fn signs_staff_in(&self) -> bool {
        self.for_staff && self.works()
    }

    /// Whether the patrons enter by it now, by the same rule.
    #[must_use]
    pub fn signs_patrons_in(&self) -> bool {
        self.for_patrons.is_some() && self.works()
    }

    /// Whether what is written passed its test and has its secret.
    fn works(&self) -> bool {
        self.tested_at.is_some() && self.entry.secret != SecretState::Needed
    }

    /// It, as a link names it.
    #[must_use]
    pub fn named(&self) -> NamedProvider {
        NamedProvider {
            id: self.id,
            name: self.entry.name.clone(),
        }
    }
}

/// A change of the providers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderCommand {
    /// Registers one.
    Add(Box<ProviderEntry>),
    /// Registers one of a Koha, by the switch alone and without a secret (item 45).
    BringFromKoha(Box<ProviderEntry>),
    /// Writes everything about one again.
    Edit {
        /// Which one.
        id: ProviderId,
        /// The version the change was made over.
        row_version: i64,
        /// What to write.
        entry: Box<ProviderEntry>,
    },
    /// Takes one out.
    Remove {
        /// Which one.
        id: ProviderId,
        /// The version the change was made over.
        row_version: i64,
    },
    /// Keeps that a test of one passed (item 12).
    Tested {
        /// Which one.
        id: ProviderId,
        /// The version that was tested.
        row_version: i64,
        /// When.
        at: Timestamp,
    },
    /// Offers one to the staff, or takes it back (item 15).
    OfferToStaff {
        /// Which one.
        id: ProviderId,
        /// The version the change was made over.
        row_version: i64,
        /// Whether it is offered.
        offered: bool,
    },
    /// Offers one to the patrons in this way, or takes it back (item 26).
    OfferToPatrons {
        /// Which one.
        id: ProviderId,
        /// The version the change was made over.
        row_version: i64,
        /// How it signs them in; `None` takes it back.
        offer: Option<PatronOffer>,
    },
}

impl ProviderCommand {
    /// Stable name, in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "sign_in.add_provider",
            Self::BringFromKoha(_) => "sign_in.bring_provider",
            Self::Edit { .. } => "sign_in.edit_provider",
            Self::Remove { .. } => "sign_in.remove_provider",
            Self::Tested { .. } => "sign_in.provider_tested",
            Self::OfferToStaff { .. } => "sign_in.offer_to_staff",
            Self::OfferToPatrons { .. } => "sign_in.offer_to_patrons",
        }
    }
}

/// What a change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderOutput {
    /// The provider is kept, at this version.
    Saved {
        /// Its number.
        id: ProviderId,
        /// Its version.
        row_version: i64,
    },
    /// It is gone.
    Removed,
}

/// Why a change was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ProviderRefusal {
    /// What was written cannot be kept.
    #[error("{0}")]
    Invalid(#[from] ProviderProblem),
    /// Another provider has this name.
    #[error("another provider has this name")]
    NameTaken,
    /// The same client of the same issuer is registered already.
    #[error("this client of this issuer is registered already")]
    ClientTaken,
    /// What is written did not pass a test, so it is offered to nobody (item 15).
    #[error("the provider was not tested")]
    NotTested,
    /// People are linked there, and at another address or client their numbers may be of
    /// somebody else (item 20).
    #[error("{0} accounts are linked at this address")]
    Linked(u32),
    /// There are [`MAX_PROVIDERS`] already.
    #[error("there are as many providers as there may be")]
    Full,
    /// Somebody changed it meanwhile.
    #[error("the provider changed; it is at version {current} now")]
    Stale {
        /// The version it has now.
        current: i64,
    },
    /// It is not registered any more.
    #[error("the provider is gone")]
    Gone,
}

/// Why the providers could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// A refusal to explain.
    #[error(transparent)]
    Refused(#[from] ProviderRefusal),
    /// The account may not.
    #[error("the account may not change the providers")]
    Denied,
    /// The database or the folder of the secrets did not answer.
    #[error("the providers are unavailable")]
    Unavailable,
}

/// A client secret, as typed or as read from its file. It never shows itself.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientSecret(Zeroizing<String>);

impl ClientSecret {
    /// The secret `text`, without the spaces and line breaks a copy brings along; `None` when
    /// it cannot be one.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        let valid = !text.is_empty()
            && text.len() <= MAX_SECRET_CHARS
            && text.bytes().all(|byte| byte.is_ascii_graphic());
        valid.then(|| Self(Zeroizing::new(text.to_owned())))
    }

    /// The secret, to be sent to its provider or written in its file.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ClientSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClientSecret(redacted)")
    }
}

/// Port: the providers the library registered.
pub trait SignInProviders: Send + Sync {
    /// The providers, by name.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`].
    fn providers(&self) -> Result<Vec<SignInProvider>, ProviderError>;

    /// Runs `command` for `staff`, or for the installation. With `secret`, an entry it writes
    /// keeps that one; without it, an edit keeps the one there was while the address and the
    /// client are the same.
    ///
    /// # Errors
    ///
    /// See [`ProviderError`].
    fn change_provider(
        &self,
        staff: Option<StaffId>,
        command: ProviderCommand,
        secret: Option<&ClientSecret>,
    ) -> Result<ProviderOutput, ProviderError>;

    /// The secret of `provider`, when it is kept for the address and the client it has now.
    fn secret(&self, provider: &SignInProvider) -> Option<ClientSecret>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> ProviderEntry {
        ProviderEntry {
            name: "Universidade Fictícia".to_owned(),
            issuer: "https://login.ficticia.example/realms/campus".to_owned(),
            client_id: "biblioteca".to_owned(),
            domains: Vec::new(),
            own_network: false,
            secret: SecretState::Needed,
        }
    }

    #[test]
    fn an_entry_is_kept_trimmed() {
        let typed = ProviderEntry {
            name: "  Universidade Fictícia ".to_owned(),
            client_id: " biblioteca\n".to_owned(),
            domains: vec!["ignorado.example".to_owned()],
            ..entry()
        };
        // The address already says which institution it is.
        assert_eq!(typed.checked(), Ok(entry()));
    }

    #[test]
    fn a_provider_that_serves_others_needs_the_domain_of_this_institution() {
        let google = |domains: &[&str]| ProviderEntry {
            issuer: "https://accounts.google.com".to_owned(),
            domains: domains.iter().map(|&domain| domain.to_owned()).collect(),
            ..entry()
        };
        for none in [&[][..], &["", " "]] {
            let refused = google(none).checked();
            assert_eq!(refused, Err(ProviderProblem::DomainNeeded));
        }
        let kept = google(&[
            "@Ficticia.example",
            "aluno.ficticia.example",
            "ficticia.example",
        ]);
        assert_eq!(
            kept.checked().unwrap().domains,
            ["ficticia.example", "aluno.ficticia.example"]
        );
        for wrong in ["ficticia", "a b.example", "*.example", "ficticia..example"] {
            let refused = google(&[wrong]).checked();
            assert_eq!(refused, Err(ProviderProblem::Domain), "{wrong}");
        }
        let many: Vec<String> = (0..11).map(|n| format!("d{n}.example")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(google(&many).checked(), Err(ProviderProblem::Domain));
    }

    #[test]
    fn each_field_has_its_problem() {
        let refused = |change: fn(&mut ProviderEntry)| {
            let mut typed = entry();
            change(&mut typed);
            typed.checked().unwrap_err()
        };
        assert_eq!(refused(|e| e.name = "  ".into()), ProviderProblem::Name);
        assert_eq!(refused(|e| e.name = "x".repeat(61)), ProviderProblem::Name);
        assert_eq!(
            refused(|e| e.issuer = "http://login.example".into()),
            ProviderProblem::Issuer(IssuerProblem::NotHttps)
        );
        for wrong in ["", "two words", "identificação"] {
            let typed = ProviderEntry {
                client_id: wrong.to_owned(),
                ..entry()
            };
            assert_eq!(typed.checked(), Err(ProviderProblem::ClientId), "{wrong}");
        }
    }

    #[test]
    fn a_test_holds_while_what_proves_people_is_the_same() {
        let tested = entry();
        let renamed = ProviderEntry {
            name: "Outro nome".to_owned(),
            ..entry()
        };
        assert!(tested.proves_as(&renamed));
        let changes: [fn(&mut ProviderEntry); 5] = [
            |e| e.issuer.push('x'),
            |e| e.client_id.push('x'),
            |e| e.domains.push("ficticia.example".into()),
            |e| e.own_network = true,
            |e| e.secret = SecretState::Kept("outro".into()),
        ];
        for change in changes {
            let mut other = entry();
            change(&mut other);
            assert!(!tested.proves_as(&other), "{other:?}");
        }
    }

    #[test]
    fn a_secret_loses_what_the_copy_brought_and_never_shows() {
        let secret = ClientSecret::new(" fictional-secret~1\r\n").unwrap();
        assert_eq!(secret.expose(), "fictional-secret~1");
        assert!(!format!("{secret:?}").contains("fictional"));
        for wrong in ["", "  ", "two words", "secreção", &"x".repeat(1_001)] {
            assert_eq!(ClientSecret::new(wrong), None, "{wrong}");
        }
    }
}
