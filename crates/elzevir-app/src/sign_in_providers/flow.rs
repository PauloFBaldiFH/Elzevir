// SPDX-License-Identifier: GPL-3.0-or-later
//! The conversation with a provider: an attempt begins, the browser goes and comes back, and
//! the answer is checked whole (docs/specs/operations/institutional-login.md, section 2).

use std::fmt;

use jiff::{SignedDuration, Timestamp};
use zeroize::Zeroizing;

use super::{ClientSecret, SignInProvider};

/// How long an attempt waits for its answer (ADR 0049, item 2).
pub const ATTEMPT_LASTS: SignedDuration = SignedDuration::from_mins(10);

/// An attempt that waits for the browser to come back. It is of one browser and one version
/// of one provider, and is used once.
#[derive(Clone)]
pub struct Attempt {
    /// The provider, as it was when the attempt began.
    pub provider: SignInProvider,
    /// Where the browser comes back to.
    pub return_address: String,
    /// What comes back with the answer, and says which attempt it is of.
    pub state: String,
    /// What the signed answer repeats.
    pub nonce: String,
    /// What proves that who began the attempt is who ends it (PKCE).
    pub verifier: Zeroizing<String>,
    /// Until when it waits.
    pub until: Timestamp,
}

impl fmt::Debug for Attempt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Attempt")
            .field("provider", &self.provider.id)
            .field("until", &self.until)
            .finish_non_exhaustive()
    }
}

/// An attempt that began.
#[derive(Debug, Clone)]
pub struct Begun {
    /// The page of the provider the browser goes to.
    pub address: String,
    /// What waits for it to come back.
    pub attempt: Attempt,
}

/// What the browser brought back, as it came.
#[derive(Clone, Default)]
pub struct Returned {
    /// The code to change for the answer.
    pub code: Option<String>,
    /// The issuer that says it answered (RFC 9207).
    pub issuer: Option<String>,
    /// The error the provider names instead of a code.
    pub error: Option<String>,
}

impl fmt::Debug for Returned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Returned")
            .field("code", &self.code.is_some())
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

/// An e-mail as the provider told it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    /// The address.
    pub address: String,
    /// Whether the provider says that it is this person's.
    pub verified: bool,
}

/// The person a provider proved. Only the issuer and the subject say who it is; the rest may
/// change, or be of somebody else tomorrow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// The issuer that answered.
    pub issuer: String,
    /// The person's number at the issuer.
    pub subject: String,
    /// The name.
    pub name: Option<String>,
    /// The surname, when the provider parts the name.
    pub family_name: Option<String>,
    /// The given name, when the provider parts the name.
    pub given_name: Option<String>,
    /// The e-mail.
    pub email: Option<Email>,
    /// The name the person signs in with there.
    pub username: Option<String>,
    /// What came in the field that the library reads the number of a patron from, when the
    /// provider is offered to them (item 26).
    pub number: Option<String>,
}

/// What a provider can do besides proving who somebody is (ADR 0049, items 15 and 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderOffers {
    /// It says when the person last typed the password.
    pub says_when: bool,
    /// The address where it ends its own session, when it does that.
    pub leaves_at: Option<String>,
}

/// A whole answer, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// Who it is.
    pub person: Person,
    /// When the person last typed the password there, when it says.
    pub proved_at: Option<Timestamp>,
    /// What this provider can do.
    pub offers: ProviderOffers,
    /// The names of the fields that came, for whoever chooses one of them.
    pub fields: Vec<String>,
}

impl Attempt {
    /// When the person was sent to the provider.
    #[must_use]
    pub fn sent_at(&self) -> Timestamp {
        self.until - ATTEMPT_LASTS
    }
}

/// How far the clock of a provider may be from this one.
const CLOCKS_DIFFER: SignedDuration = SignedDuration::from_mins(2);

/// Why an answer does not confirm an act (item 36).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotConfirmed {
    /// The provider does not say when the password was typed.
    #[error("the provider does not say when the person signed in")]
    Unsaid,
    /// It was typed before the person was sent there.
    #[error("the person signed in before being asked")]
    Before,
}

impl Answer {
    /// Checks that the person typed the password there after being sent, at `sent` (ADR 0049,
    /// item 15): being signed in there from before confirms nothing.
    ///
    /// # Errors
    ///
    /// See [`NotConfirmed`].
    pub fn confirms(&self, sent: Timestamp) -> Result<(), NotConfirmed> {
        let proved_at = self.proved_at.ok_or(NotConfirmed::Unsaid)?;
        if proved_at < sent - CLOCKS_DIFFER {
            return Err(NotConfirmed::Before);
        }
        Ok(())
    }
}

/// What is wrong with an answer that came and was not accepted (item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// It is not signed, or by a way that is not accepted.
    Algorithm,
    /// The signature is not of the provider.
    Signature,
    /// It is of another issuer.
    Issuer,
    /// It was made for another client.
    Audience,
    /// It is past its time, or from a time to come.
    Time,
    /// It is not the answer to this attempt.
    Nonce,
    /// The person is of another institution.
    Organization,
    /// It could not be read.
    Unreadable,
}

impl Unfit {
    /// Stable name, in messages.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Algorithm => "algorithm",
            Self::Signature => "signature",
            Self::Issuer => "issuer",
            Self::Audience => "audience",
            Self::Time => "time",
            Self::Nonce => "nonce",
            Self::Organization => "organization",
            Self::Unreadable => "unreadable",
        }
    }
}

/// Why an attempt ended with nobody proved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FlowFailure {
    /// The provider did not answer.
    #[error("the provider did not answer")]
    Unreachable,
    /// Its certificate is not trusted.
    #[error("the certificate of the provider is not trusted")]
    Untrusted,
    /// It is inside a private network, and the library did not say it may be.
    #[error("the provider is inside a private network")]
    NotPublic,
    /// What it says about itself could not be read, or lacks what is needed.
    #[error("the configuration of the provider is not usable")]
    Configuration,
    /// Its configuration names another issuer.
    #[error("the configuration is of the issuer {0}")]
    OtherIssuer(String),
    /// It did not accept the client identifier with this secret.
    #[error("the provider refused the client")]
    ClientRefused,
    /// It ended the attempt, with this error of the standard.
    #[error("the provider ended the attempt: {0}")]
    Ended(String),
    /// The answer came and was not accepted.
    #[error("the answer was not accepted: {}", .0.as_str())]
    Unfit(Unfit),
}

/// Port: the conversation with a provider.
pub trait ProviderFlow: Send + Sync {
    /// Begins an attempt that comes back to `return_address`. The provider is asked for the
    /// password even of whoever is signed in there. With `anew`, what it says about itself is
    /// read again; without it, what was read a short time before serves.
    ///
    /// # Errors
    ///
    /// See [`FlowFailure`].
    fn begin(
        &self,
        provider: &SignInProvider,
        return_address: &str,
        anew: bool,
        now: Timestamp,
    ) -> Result<Begun, FlowFailure>;

    /// Ends `attempt` with what the browser brought back: changes the code for the answer and
    /// checks the answer whole.
    ///
    /// # Errors
    ///
    /// See [`FlowFailure`].
    fn finish(
        &self,
        attempt: &Attempt,
        secret: &ClientSecret,
        returned: &Returned,
        now: Timestamp,
    ) -> Result<Answer, FlowFailure>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_password_typed_after_the_person_was_sent_confirms() {
        let sent: Timestamp = "2026-12-31T12:00:00Z".parse().unwrap();
        let answer = |proved_at| Answer {
            person: Person {
                issuer: "https://login.example".to_owned(),
                subject: "f3a1".to_owned(),
                name: None,
                family_name: None,
                given_name: None,
                email: None,
                username: None,
                number: None,
            },
            proved_at,
            offers: ProviderOffers {
                says_when: proved_at.is_some(),
                leaves_at: None,
            },
            fields: Vec::new(),
        };
        let typed = |seconds: i64| {
            let at = sent + SignedDuration::from_secs(seconds);
            answer(Some(at)).confirms(sent)
        };
        assert_eq!(typed(20), Ok(()));
        // The two clocks may differ a little, and no more than that.
        assert_eq!(typed(-120), Ok(()));
        assert_eq!(typed(-121), Err(NotConfirmed::Before));
        assert_eq!(answer(None).confirms(sent), Err(NotConfirmed::Unsaid));
    }
}
