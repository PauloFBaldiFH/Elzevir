// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron answers to the library's privacy policy
//! (docs/specs/opac/privacy-policy-consent.md).
//!
//! Koha: `opac/opac-patron-consent.pl` and `Koha::Patron::consent`, type `GDPR_PROCESSING`.

use elzevir_domain::patron::PatronId;
use elzevir_domain::policy_consent::PolicyConsent;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::patron_account::PatronAccountError;
use crate::patrons::PatronRefusal;

/// Most characters of the address of the policy.
pub const MAX_POLICY_URL: usize = 2_000;

/// Whether `url` may be the public page with the policy (item 1).
#[must_use]
pub fn is_policy_url(url: &str) -> bool {
    ["https://", "http://"].iter().any(|scheme| {
        url.strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty())
    }) && url.chars().count() <= MAX_POLICY_URL
}

/// An answer, as the patron gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyAnswer {
    /// The patron.
    pub patron: PatronId,
    /// Whether they accept the policy.
    pub accepted: bool,
    /// When they answered.
    pub at: Timestamp,
    /// The address of the policy then.
    pub policy_url: String,
}

/// The last answer a patron gave (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answered {
    /// Whether they accepted.
    pub accepted: bool,
    /// When.
    pub at: Timestamp,
    /// Whether the account was closed for this answer (item 15).
    pub closed: bool,
}

/// How the library asks now, and what the patron answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyStanding {
    /// How the library asks.
    pub consent: PolicyConsent,
    /// The last answer, if any.
    pub answered: Option<Answered>,
    /// How many days a patron who refuses has to change their mind; zero for no end
    /// (item 14).
    pub reflection_days: u32,
}

impl PolicyStanding {
    /// Whether the patron accepted, whatever the library asks.
    #[must_use]
    pub fn accepted(&self) -> bool {
        self.answered.is_some_and(|answer| answer.accepted)
    }

    /// Whether the account stays closed until the patron accepts (item 6).
    #[must_use]
    pub fn closes(&self) -> bool {
        self.consent == PolicyConsent::Required && !self.accepted()
    }

    /// Whether the account says that the answer is missing (item 5).
    #[must_use]
    pub fn reminds(&self) -> bool {
        self.consent == PolicyConsent::Asked && !self.accepted()
    }
}

/// The patrons' answers, as the OPAC and the API read and write them.
pub trait PolicyAnswers: Send + Sync {
    /// How the library asks its patrons now.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn consent(&self) -> Result<PolicyConsent, PatronAccountError>;

    /// How the library asks and what `patron` answered.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn standing(&self, patron: PatronId) -> Result<PolicyStanding, PatronAccountError>;

    /// Keeps the patron's answer, with no staff actor; the same answer again keeps its day.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the inner [`PatronRefusal`] for a patron
    /// who is gone.
    fn answer(&self, answer: PolicyAnswer)
    -> Result<Result<(), PatronRefusal>, PatronAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(consent: PolicyConsent, accepted: Option<bool>) -> PolicyStanding {
        PolicyStanding {
            consent,
            answered: accepted.map(|accepted| Answered {
                accepted,
                at: Timestamp::UNIX_EPOCH,
                closed: false,
            }),
            reflection_days: 0,
        }
    }

    #[test]
    fn only_a_required_answer_closes_the_account_and_only_until_it_is_yes() {
        for (consent, accepted, closes, reminds) in [
            (PolicyConsent::NotAsked, None, false, false),
            (PolicyConsent::NotAsked, Some(false), false, false),
            (PolicyConsent::Asked, None, false, true),
            (PolicyConsent::Asked, Some(false), false, true),
            (PolicyConsent::Asked, Some(true), false, false),
            (PolicyConsent::Required, None, true, false),
            (PolicyConsent::Required, Some(false), true, false),
            (PolicyConsent::Required, Some(true), false, false),
        ] {
            let standing = standing(consent, accepted);
            assert_eq!(standing.closes(), closes, "{standing:?}");
            assert_eq!(standing.reminds(), reminds, "{standing:?}");
        }
    }
}
