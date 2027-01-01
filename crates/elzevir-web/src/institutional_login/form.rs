// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of a provider as typed, and why they may be refused
//! (docs/specs/operations/institutional-login.md, items 3 to 6).

use std::fmt;

use elzevir_app::sign_in_providers::{
    ClientSecret, Family, IssuerProblem, ProviderEntry, ProviderProblem, ProviderRefusal,
    SecretState, SignInProvider,
};
use elzevir_app::trail::provider_changes;
use elzevir_web_templates::{I18n, ProviderForm};
use serde::Deserialize;

use super::{LIST, page_of};

/// The form as sent. Every field but the secret stays as typed until it is saved.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Typed {
    pub(super) csrf: String,
    row_version: i64,
    nome: String,
    endereco: String,
    cliente: String,
    segredo: Secret,
    dominios: String,
    /// The provider may be on the library's own network.
    rede: Option<String>,
    /// The field a refusal is about.
    #[serde(skip)]
    refused: Option<&'static str>,
}

/// What was typed as the secret: it goes neither to a page nor to a log.
#[derive(Default, Deserialize)]
#[serde(transparent)]
struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(redacted)")
    }
}

/// Why what was typed is not saved.
pub(super) enum Problem {
    /// No provider gives such a secret.
    Secret,
    /// The secret kept is for another address or another client.
    SecretAgain,
    /// The register refused it.
    Refused(ProviderRefusal),
}

impl Typed {
    /// The fields of `provider` as they are kept.
    pub(super) fn of(provider: &SignInProvider) -> Self {
        let entry = &provider.entry;
        Self {
            row_version: provider.row_version,
            nome: entry.name.clone(),
            endereco: entry.issuer.clone(),
            cliente: entry.client_id.clone(),
            dominios: entry.domains.join(" "),
            rede: entry.own_network.then(|| "1".to_owned()),
            ..Self::default()
        }
    }

    pub(super) const fn version(&self) -> i64 {
        self.row_version
    }

    /// Puts what was typed over the version `now` has.
    pub(super) fn over(&mut self, now: &SignInProvider) {
        self.row_version = now.row_version;
    }

    fn written(&self) -> ProviderEntry {
        let separators = |c: char| c.is_whitespace() || c == ',' || c == ';';
        ProviderEntry {
            name: self.nome.clone(),
            issuer: self.endereco.clone(),
            client_id: self.cliente.clone(),
            domains: self.dominios.split(separators).map(str::to_owned).collect(),
            own_network: self.rede.is_some(),
            secret: SecretState::Needed,
        }
    }

    /// What to keep, and the secret when one was typed. Without one, the secret of `stored`
    /// stays while it is for the same address and client.
    pub(super) fn entry(
        &self,
        stored: Option<&SignInProvider>,
    ) -> Result<(ProviderEntry, Option<ClientSecret>), Problem> {
        let mut entry = self
            .written()
            .checked()
            .map_err(|problem| Problem::Refused(problem.into()))?;
        if !self.segredo.0.trim().is_empty() {
            let secret = ClientSecret::new(&self.segredo.0).ok_or(Problem::Secret)?;
            return Ok((entry, Some(secret)));
        }
        if let Some(kept) = stored.map(|stored| &stored.entry)
            && kept.secret != SecretState::Needed
        {
            if kept.secret_address() != entry.secret_address() {
                return Err(Problem::SecretAgain);
            }
            entry.secret = kept.secret.clone();
        }
        Ok((entry, None))
    }

    /// Why it was refused, in words, with the field it is about marked.
    pub(super) fn refuse(&mut self, t: &I18n, problem: Problem) -> String {
        let (field, key) = match problem {
            Problem::Secret => ("segredo", "signin-refused-secret"),
            Problem::SecretAgain => ("segredo", "signin-refused-secret-again"),
            Problem::Refused(refusal) => match refusal {
                ProviderRefusal::Invalid(problem) => match problem {
                    ProviderProblem::Name => ("nome", "signin-refused-name"),
                    ProviderProblem::Issuer(problem) => ("endereco", issuer_problem(problem)),
                    ProviderProblem::ClientId => ("cliente", "signin-refused-client"),
                    ProviderProblem::DomainNeeded => ("dominios", "signin-refused-domain-needed"),
                    ProviderProblem::Domain => ("dominios", "signin-refused-domain"),
                    // Of the offer to the patrons, which has a form of its own.
                    ProviderProblem::PatronField => ("", "signin-refused-patron-field"),
                    ProviderProblem::NewcomerPlace => ("", "signin-refused-newcomer-place"),
                },
                ProviderRefusal::NameTaken => ("nome", "signin-refused-name-taken"),
                ProviderRefusal::ClientTaken => ("cliente", "signin-refused-client-taken"),
                ProviderRefusal::Full => ("", "signin-refused-full"),
                ProviderRefusal::NotTested => ("", "signin-refused-not-tested"),
                ProviderRefusal::Linked(count) => {
                    self.refused = Some("endereco");
                    let count = u64::from(count);
                    return t.get_numbers("signin-refused-linked", &[("count", count)]);
                }
                // The page answers these two in another way.
                ProviderRefusal::Stale { .. } | ProviderRefusal::Gone => ("", "signin-gone"),
            },
        };
        self.refused = Some(field);
        t.get(key)
    }

    /// The form, for `stored` or for a new provider.
    pub(super) fn form(&self, t: &I18n, stored: Option<&SignInProvider>) -> ProviderForm {
        let family = Family::of(self.endereco.trim()).ok();
        ProviderForm {
            action: stored.map_or_else(|| format!("{LIST}/novo"), |stored| page_of(stored.id)),
            row_version: stored.map(|_| self.row_version),
            name: self.nome.clone(),
            issuer: self.endereco.clone(),
            client_id: self.cliente.clone(),
            domains: self.dominios.clone(),
            own_network: self.rede.is_some(),
            of_domains: matches!(family, None | Some(Family::Google)),
            secret: stored.map(|stored| {
                t.get(match stored.entry.secret {
                    SecretState::Kept(_) => "signin-secret-kept",
                    SecretState::Needed => "signin-secret-needed",
                })
            }),
            refused: self.refused,
        }
    }
}

const fn issuer_problem(problem: IssuerProblem) -> &'static str {
    match problem {
        IssuerProblem::NotAnAddress => "signin-refused-address",
        IssuerProblem::NotHttps => "signin-refused-https",
        IssuerProblem::Document => "signin-refused-document",
        IssuerProblem::SharedTenant => "signin-refused-tenant",
        IssuerProblem::OpenToAnybody => "signin-refused-anybody",
    }
}

/// What to say when somebody else saved meanwhile: which fields what was typed would change.
pub(super) fn since(t: &I18n, now: &SignInProvider, typed: &Typed) -> String {
    let Ok(typed) = typed.written().checked() else {
        return t.get("signin-changed");
    };
    // The secret is not compared: what is kept of it says nothing.
    let typed = ProviderEntry {
        secret: now.entry.secret.clone(),
        ..typed
    };
    let fields: Vec<String> = provider_changes(&now.entry, &typed)
        .iter()
        .map(|change| crate::trail_lines::change(t, change).part)
        .collect();
    if fields.is_empty() {
        return t.get("signin-changed");
    }
    t.get_with("signin-changed-fields", "fields", &fields.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::sign_in_providers::ProviderId;

    fn stored() -> SignInProvider {
        SignInProvider {
            id: ProviderId(3),
            row_version: 2,
            entry: ProviderEntry {
                name: "Universidade Fictícia".to_owned(),
                issuer: "https://accounts.google.com".to_owned(),
                client_id: "biblioteca".to_owned(),
                domains: vec!["ficticia.example".to_owned()],
                own_network: false,
                secret: SecretState::Kept("0a".to_owned()),
            },
            tested_at: None,
            for_staff: false,
            for_patrons: None,
        }
    }

    #[test]
    fn the_secret_stays_only_for_the_address_and_the_client_it_was_typed_for() {
        let stored = stored();
        let mut typed = Typed::of(&stored);
        let (entry, secret) = typed.entry(Some(&stored)).ok().unwrap();
        assert_eq!((entry, secret), (stored.entry.clone(), None));
        typed.nome = "Outro nome".to_owned();
        typed.dominios = "ficticia.example, aluno.ficticia.example".to_owned();
        let (entry, _) = typed.entry(Some(&stored)).ok().unwrap();
        assert_eq!(entry.secret, stored.entry.secret);
        assert_eq!(entry.domains.len(), 2);
        // Sent to another address, it would be given to whoever answers there.
        typed.endereco = "https://login.ficticia.example".to_owned();
        assert!(matches!(
            typed.entry(Some(&stored)),
            Err(Problem::SecretAgain)
        ));
        typed.segredo = Secret("fictional-secret".to_owned());
        let (entry, secret) = typed.entry(Some(&stored)).ok().unwrap();
        assert_eq!(entry.secret, SecretState::Needed);
        assert_eq!(secret.unwrap().expose(), "fictional-secret");
        typed.segredo = Secret("two words".to_owned());
        assert!(matches!(typed.entry(Some(&stored)), Err(Problem::Secret)));
        assert!(!format!("{typed:?}").contains("two words"));
    }
}
