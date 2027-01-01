// SPDX-License-Identifier: GPL-3.0-or-later
//! The attempts that wait for the browser to come back from a provider
//! (docs/specs/operations/institutional-login.md, item 8). They are in memory alone: a
//! restart ends them, and whoever was at the provider begins again.

use std::sync::{Mutex, PoisonError};

use elzevir_app::sign_in_providers::{Attempt, ProviderId};
use elzevir_app::staff::StaffId;
use jiff::Timestamp;

use crate::security::tokens_match;

/// Most attempts that wait at once. Beyond it the oldest gives way, so that beginning
/// attempts without end takes no memory without end.
const MOST: usize = 500;

/// What an attempt is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// The test of a provider, by this account.
    Test(StaffId),
}

struct Waiting {
    attempt: Attempt,
    /// What the browser that began it keeps in a cookie.
    browser: String,
    purpose: Purpose,
}

/// The attempts that wait, the oldest first.
#[derive(Default)]
pub(crate) struct Attempts(Mutex<Vec<Waiting>>);

impl Attempts {
    /// Keeps `attempt`, of the browser that has `browser`.
    pub(crate) fn wait(&self, attempt: Attempt, browser: String, purpose: Purpose, now: Timestamp) {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|one| one.attempt.until > now);
        if waiting.len() >= MOST {
            waiting.remove(0);
        }
        waiting.push(Waiting {
            attempt,
            browser,
            purpose,
        });
    }

    /// The attempt that `state` names, once: it must be of `provider`, of this `browser`, and
    /// still in time. One brought by another browser stays for the browser it is of.
    pub(crate) fn take(
        &self,
        provider: ProviderId,
        state: &str,
        browser: &str,
        now: Timestamp,
    ) -> Option<(Attempt, Purpose)> {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|one| one.attempt.until > now);
        let at = waiting.iter().position(|one| {
            one.attempt.provider.id == provider
                && tokens_match(&one.attempt.state, state)
                && tokens_match(&one.browser, browser)
        })?;
        let found = waiting.remove(at);
        Some((found.attempt, found.purpose))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::sign_in_providers::{
        ATTEMPT_LASTS, ProviderEntry, SecretState, SignInProvider,
    };
    use jiff::SignedDuration;

    fn attempt(state: &str, began: Timestamp) -> Attempt {
        Attempt {
            provider: SignInProvider {
                id: ProviderId(1),
                row_version: 1,
                entry: ProviderEntry {
                    name: "Universidade Fictícia".to_owned(),
                    issuer: "https://login.ficticia.example".to_owned(),
                    client_id: "biblioteca".to_owned(),
                    domains: Vec::new(),
                    own_network: false,
                    secret: SecretState::Needed,
                },
                tested_at: None,
            },
            return_address: "https://biblioteca.ficticia.example/equipe/entrar/1".to_owned(),
            state: state.to_owned(),
            nonce: "n".to_owned(),
            verifier: String::from("v").into(),
            until: began + ATTEMPT_LASTS,
        }
    }

    const TEST: Purpose = Purpose::Test(StaffId(7));

    #[test]
    fn an_attempt_is_of_one_browser_and_one_provider_and_is_used_once() {
        let attempts = Attempts::default();
        let now = Timestamp::UNIX_EPOCH;
        attempts.wait(attempt("s1", now), "mine".to_owned(), TEST, now);
        let take = |provider, state, browser| {
            attempts
                .take(ProviderId(provider), state, browser, now)
                .is_some()
        };
        assert!(!take(2, "s1", "mine") && !take(1, "s2", "mine"));
        assert!(!take(1, "s1", "other") && !take(1, "s1", ""));
        assert!(take(1, "s1", "mine"));
        assert!(!take(1, "s1", "mine"));
    }

    #[test]
    fn an_attempt_ends_in_ten_minutes_and_the_oldest_gives_way() {
        let attempts = Attempts::default();
        let now = Timestamp::UNIX_EPOCH;
        attempts.wait(attempt("s1", now), "b".to_owned(), TEST, now);
        let late = now + SignedDuration::from_mins(10);
        assert!(attempts.take(ProviderId(1), "s1", "b", late).is_none());
        for number in 0..=MOST {
            let one = attempt(&format!("s{number}"), now);
            attempts.wait(one, "b".to_owned(), TEST, now);
        }
        assert!(attempts.take(ProviderId(1), "s0", "b", now).is_none());
        assert!(attempts.take(ProviderId(1), "s1", "b", now).is_some());
    }
}
