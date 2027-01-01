// SPDX-License-Identifier: GPL-3.0-or-later
//! The forms of an account of another system, as typed, and why they are refused
//! (docs/specs/operations/staff-api.md, items 3 to 9).

use std::collections::BTreeSet;

use axum::http::StatusCode;
use elzevir_app::staff::valid_login;
use elzevir_app::staff_profiles::{ProfileId, ProfileRefusal, Reach};
use elzevir_app::system_accounts::{
    Described, KeyLife, MAX_NETWORKS, Network, SystemAccount, SystemAccountCommand,
    SystemAccountRefusal, Words,
};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{I18n, SystemAccountForm};

/// The fields, each as typed until it is saved.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Typed {
    pub(super) csrf: String,
    name: String,
    purpose: String,
    responsible: String,
    networks: String,
    pub(super) row_version: i64,
    pub(super) profile: Option<ProfileId>,
    /// Whether the reach is limited; `None` while nobody chose.
    only: Option<bool>,
    ticked: BTreeSet<BranchId>,
    /// Whether what is written about the account was sent, which a refusal shows again.
    pub(super) of_description: bool,
    refused: Option<&'static str>,
}

/// Why what was typed is not saved.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Problem {
    /// The name is not one of an account.
    Name,
    /// What it is for is missing or too long.
    Purpose,
    /// Who answers for it is missing or too long.
    Responsible,
    /// One of the addresses is not one, or there are too many.
    Networks,
    /// No profile was chosen.
    Profile,
    /// Nobody chose where its permissions hold.
    Reach,
    /// The register refused it.
    Refused(SystemAccountRefusal),
}

impl Problem {
    pub(super) const fn status(&self) -> StatusCode {
        match self {
            Self::Refused(_) => StatusCode::CONFLICT,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }
}

/// What a form of the page of an account asks for.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action {
    /// To save what is written about it.
    Describe,
    /// To make a key.
    NewKey(KeyLife),
    /// To end a key.
    EndKey(String),
    /// To follow a profile.
    Profile(ProfileId),
    /// To work elsewhere.
    Reach(Reach),
    /// To be enabled or disabled.
    SetActive(bool),
}

/// A form of the page of an account.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) action: Action,
    pub(super) typed: Typed,
}

impl Typed {
    /// The fields of a form; `None` when it is not one of these pages.
    pub(super) fn read(fields: &[(String, String)]) -> Option<Self> {
        let mut typed = Self::default();
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf.clone_from(value),
                "nome" => value.trim().clone_into(&mut typed.name),
                "para" => {
                    typed.of_description = true;
                    typed.purpose.clone_from(value);
                }
                "responsavel" => typed.responsible.clone_from(value),
                "enderecos" => typed.networks.clone_from(value),
                "versao" => typed.row_version = value.parse().ok()?,
                "perfil" if value.is_empty() => {}
                "perfil" => typed.profile = Some(ProfileId(value.parse().ok()?)),
                "reach" => typed.only = Some(value == "only"),
                "branch" => {
                    typed.ticked.insert(BranchId(value.parse().ok()?));
                }
                // What the page of an account asks for is read apart.
                "acao" | "chave" | "validade" => {}
                _ => return None,
            }
        }
        Some(typed)
    }

    /// The fields as `account` has them.
    pub(super) fn of(account: &SystemAccount) -> Self {
        let networks: Vec<String> = (account.described.networks.iter())
            .map(ToString::to_string)
            .collect();
        Self {
            purpose: account.described.purpose.as_str().to_owned(),
            responsible: account.described.responsible.as_str().to_owned(),
            networks: networks.join(", "),
            row_version: account.row_version,
            ..Self::default()
        }
    }

    pub(super) fn view(&self) -> SystemAccountForm {
        SystemAccountForm {
            name: self.name.clone(),
            purpose: self.purpose.clone(),
            responsible: self.responsible.clone(),
            networks: self.networks.clone(),
            row_version: self.row_version,
            refused: self.refused,
        }
    }

    /// The reach that was chosen, if any was.
    pub(super) fn reach(&self) -> Option<Reach> {
        self.only.map(|only| {
            if only {
                Reach::Only(self.ticked.clone())
            } else {
                Reach::Everywhere
            }
        })
    }

    /// What is written about the account, checked.
    pub(super) fn described(&self) -> Result<Described, Problem> {
        let networks: Vec<Network> = self
            .networks
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|one| !one.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| Problem::Networks)?;
        if networks.len() > MAX_NETWORKS {
            return Err(Problem::Networks);
        }
        Ok(Described {
            purpose: Words::new(&self.purpose).map_err(|_| Problem::Purpose)?,
            responsible: Words::new(&self.responsible).map_err(|_| Problem::Responsible)?,
            networks,
        })
    }

    /// The command that creates the account.
    pub(super) fn open_command(&self) -> Result<SystemAccountCommand, Problem> {
        if !valid_login(&self.name) {
            return Err(Problem::Name);
        }
        Ok(SystemAccountCommand::Open {
            login: self.name.clone(),
            described: self.described()?,
            profile: self.profile.ok_or(Problem::Profile)?,
            reach: self.reach().ok_or(Problem::Reach)?,
        })
    }

    /// Why it was refused, in words, with the field it is about marked.
    pub(super) fn refuse(&mut self, t: &I18n, problem: Problem) -> String {
        let (field, key) = match problem {
            Problem::Name => (Some("nome"), "system-account-refused-name"),
            Problem::Purpose => (Some("para"), "system-account-refused-purpose"),
            Problem::Responsible => (Some("responsavel"), "system-account-refused-responsible"),
            Problem::Networks => (Some("enderecos"), "system-account-refused-networks"),
            Problem::Profile => (None, "system-account-refused-profile"),
            Problem::Reach => (None, "system-account-refused-reach"),
            Problem::Refused(refusal) => match refusal {
                SystemAccountRefusal::Account(refusal) => {
                    let taken = matches!(refusal, ProfileRefusal::LoginTaken(_));
                    self.refused = taken.then_some("nome");
                    return crate::staff_profiles::refusal_text(t, &refusal);
                }
                SystemAccountRefusal::UnknownAccount => (None, "system-account-gone"),
                SystemAccountRefusal::Changed => (None, "system-account-changed"),
                SystemAccountRefusal::ManyKeys => (None, "system-keys-full"),
                SystemAccountRefusal::UnknownKey => (None, "system-key-gone"),
            },
        };
        self.refused = field;
        t.get(key)
    }
}

impl Asked {
    /// What a form asks for; `None` when it is not one of the page's.
    pub(super) fn read(fields: &[(String, String)]) -> Option<Self> {
        let typed = Typed::read(fields)?;
        let field = |name: &str| {
            let found = fields.iter().find(|(field, _)| field == name);
            found.map(|(_, value)| value.as_str())
        };
        let action = match field("acao")? {
            "descrever" => Action::Describe,
            "nova-chave" => Action::NewKey(KeyLife::from_name(field("validade")?)?),
            "encerrar-chave" => Action::EndKey(field("chave")?.to_owned()),
            "perfil" => Action::Profile(typed.profile?),
            "alcance" => Action::Reach(typed.reach()?),
            "desativar" => Action::SetActive(false),
            "ativar" => Action::SetActive(true),
            _ => return None,
        };
        Some(Self { action, typed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_new_account_asks_for_everything_and_never_assumes_the_reach() {
        let mut sent = vec![
            ("csrf", "t"),
            ("nome", " academic "),
            ("para", "Registers who enrolled"),
            ("responsavel", "IT office"),
            ("enderecos", "192.0.2.0/24, 2001:db8::1"),
            ("perfil", "3"),
        ];
        let command = |sent: &[(&str, &str)]| Typed::read(&fields(sent)).unwrap().open_command();
        assert_eq!(command(&sent), Err(Problem::Reach));
        sent.push(("reach", "only"));
        sent.push(("branch", "2"));
        let Ok(SystemAccountCommand::Open {
            login,
            described,
            reach,
            ..
        }) = command(&sent)
        else {
            panic!("not opened");
        };
        assert_eq!(login, "academic");
        assert_eq!(described.networks.len(), 2);
        assert_eq!(reach, Reach::Only([BranchId(2)].into()));

        for (field, value, problem) in [
            ("nome", "with space", Problem::Name),
            ("para", " ", Problem::Purpose),
            ("responsavel", "", Problem::Responsible),
            ("enderecos", "here", Problem::Networks),
            ("perfil", "", Problem::Profile),
        ] {
            let wrong: Vec<(&str, &str)> = sent
                .iter()
                .map(|(name, kept)| (*name, if *name == field { value } else { kept }))
                .collect();
            assert_eq!(command(&wrong), Err(problem), "{field}");
        }
        assert_eq!(Typed::read(&fields(&[("other", "1")])), None);
    }

    #[test]
    fn each_form_of_the_page_asks_for_one_thing() {
        let action = |sent: &[(&str, &str)]| Asked::read(&fields(sent)).map(|asked| asked.action);
        assert_eq!(
            action(&[("acao", "nova-chave"), ("validade", "90-days")]),
            Some(Action::NewKey(KeyLife::Days90))
        );
        assert_eq!(
            action(&[("acao", "nova-chave"), ("validade", "ever")]),
            None
        );
        assert_eq!(
            action(&[("acao", "encerrar-chave"), ("chave", "elz-1")]),
            Some(Action::EndKey("elz-1".to_owned()))
        );
        assert_eq!(
            action(&[("acao", "alcance"), ("reach", "everywhere")]),
            Some(Action::Reach(Reach::Everywhere))
        );
        assert_eq!(action(&[("acao", "alcance")]), None);
        assert_eq!(
            action(&[("acao", "desativar")]),
            Some(Action::SetActive(false))
        );
        assert_eq!(action(&[("acao", "other")]), None);
        assert_eq!(action(&[]), None);
    }
}
