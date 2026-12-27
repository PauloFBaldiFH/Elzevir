// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying the profile of a kind of library, and undoing it
//! (docs/specs/operations/library-profiles.md, items 9 to 22).
//!
//! A profile answers policy choices and circulation rules together. Applying one is a
//! single change of them all, which keeps what was there before; undoing it gives back
//! what nobody changed since.

use elzevir_data::RuleKind;
use elzevir_data::library_profile::LibraryProfile;
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::policy::Source;
use serde::{Deserialize, Serialize};

use crate::circulation_rules::RuleChange;
use crate::circulation_settings::{Choice, ChoiceValue, Policies, choice_permission, in_force};
use crate::staff::Permission;

/// A profile in the audit log: its stable key.
pub(crate) mod key {
    use elzevir_data::library_profile::LibraryProfile;
    use serde::de::Error;
    use serde::{Deserialize as _, Deserializer, Serializer};

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes the field by reference"
    )]
    pub(crate) fn serialize<S: Serializer>(
        profile: &LibraryProfile,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        to.serialize_str(profile.info().key)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<LibraryProfile, D::Error> {
        let key = String::deserialize(from)?;
        LibraryProfile::from_key(&key)
            .ok_or_else(|| D::Error::custom(format!("no library profile {key:?}")))
    }
}

/// One answer that changes: what the library had saved before, and what it has after.
/// `None` is nothing saved, so that the file or Koha's default answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileChange {
    /// A policy choice.
    Choice {
        /// The choice.
        choice: Choice,
        /// What was saved.
        before: Option<ChoiceValue>,
        /// What is saved then.
        after: Option<ChoiceValue>,
    },
    /// A circulation rule for any branch, category and policy.
    Rule {
        /// Koha's name of the rule.
        rule: String,
        /// What was saved.
        before: Option<String>,
        /// What is saved then.
        after: Option<String>,
    },
}

impl ProfileChange {
    /// The change that gives back what this one replaced.
    #[must_use]
    pub fn reversed(&self) -> Self {
        match self.clone() {
            Self::Choice {
                choice,
                before,
                after,
            } => Self::Choice {
                choice,
                before: after,
                after: before,
            },
            Self::Rule {
                rule,
                before,
                after,
            } => Self::Rule {
                rule,
                before: after,
                after: before,
            },
        }
    }

    /// The stable name of what changes, which the page sends back: the key of a choice, or
    /// Koha's name of a rule. The two never meet, because only a key has dots.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Choice { choice, .. } => choice.0.key(),
            Self::Rule { rule, .. } => rule,
        }
    }

    /// The permissions the change needs, those of the page of its answer.
    #[must_use]
    pub fn needs(&self) -> Vec<Permission> {
        match self {
            Self::Choice { choice, .. } => vec![choice_permission(choice.0)],
            Self::Rule { .. } => self.as_rule().iter().flat_map(RuleChange::needs).collect(),
        }
    }

    /// The rule change this one is, if it is of a rule.
    #[must_use]
    pub fn as_rule(&self) -> Option<RuleChange> {
        match self {
            Self::Rule { rule, after, .. } => Some(RuleChange {
                scope: RuleScopeKey::default(),
                values: vec![(rule.clone(), after.clone())],
            }),
            Self::Choice { .. } => None,
        }
    }
}

/// How an answer of a profile stands to what the library has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The library already works this way.
    Same,
    /// The library never answered: the default gives another value.
    Open,
    /// The library, or the server's file, already answered otherwise. Applying the profile
    /// leaves it, unless the person marks it.
    Answered,
}

/// One answer of a profile against what the library has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileAnswer {
    /// The change that applies it.
    pub change: ProfileChange,
    /// The value in force now: for a rule, the one saved for any branch, category and
    /// policy.
    pub now: Now,
    /// How the two stand.
    pub standing: Standing,
}

/// What answers now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Now {
    /// The value of a choice and where it comes from.
    Choice(ChoiceValue, Source),
    /// The rule for any branch, category and policy, and how many more specific rules of
    /// the kind go on deciding their cases.
    Rule {
        /// Its value; `None` when there is no such rule.
        value: Option<String>,
        /// The more specific ones.
        others: usize,
    },
}

/// The value the settings row stores as `text`, as the registry of profiles writes it;
/// `None` when it is not a value of the choice.
#[must_use]
pub fn choice_value(
    choice: elzevir_data::policy_choice::ChoiceKey,
    text: &str,
) -> Option<ChoiceValue> {
    use elzevir_data::policy_choice::ChoiceType as Type;
    use elzevir_domain::catalog::Money;
    use elzevir_domain::policy::MoneyLimit;

    let value = match choice.info().value {
        Type::Boolean { .. } => ChoiceValue::Boolean(match text {
            "1" => true,
            "0" => false,
            _ => return None,
        }),
        Type::MoneyLimit { .. } => ChoiceValue::MoneyLimit(match text.parse().ok()? {
            0 => MoneyLimit::NoLimit,
            cents if cents > 0 => MoneyLimit::Above(Money(cents)),
            _ => return None,
        }),
        Type::Options { .. } => {
            ChoiceValue::Option(crate::circulation_settings::OptionName::declared(text)?)
        }
        Type::WholeNumber { .. } => ChoiceValue::WholeNumber(text.parse().ok()?),
        Type::OptionSet { .. } => {
            ChoiceValue::OptionSet(crate::circulation_settings::OptionSet::from_text(text)?)
        }
        Type::Text { format, .. } => {
            ChoiceValue::Text(crate::circulation_settings::text_value(format, text)?)
        }
    };
    value.fits(choice).then_some(value)
}

/// What the library saved of `choice`, by where its value comes from.
fn saved(value: &ChoiceValue, source: Source) -> Option<ChoiceValue> {
    matches!(source, Source::Institution { .. }).then(|| value.clone())
}

/// Every answer of `profile` against what the library has, choices first, in the order of
/// the registry (item 10).
#[must_use]
pub fn answers(
    profile: LibraryProfile,
    policies: &Policies,
    rules: &[CirculationRule],
) -> Vec<ProfileAnswer> {
    let info = profile.info();
    let choices = info.choices.iter().filter_map(|(choice, text)| {
        // A test keeps every value of the registry readable.
        let after = choice_value(*choice, text)?;
        let now = in_force(policies, *choice);
        let standing = match now.source {
            _ if now.value == after => Standing::Same,
            Source::KohaDefault => Standing::Open,
            Source::File(_) | Source::Institution { .. } | Source::Exception { .. } => {
                Standing::Answered
            }
        };
        Some(ProfileAnswer {
            change: ProfileChange::Choice {
                choice: Choice(*choice),
                before: saved(&now.value, now.source),
                after: Some(after),
            },
            now: Now::Choice(now.value, now.source),
            standing,
        })
    });
    let rules = info.rules.iter().map(|(kind, value)| {
        let (general, others) = general_rule(rules, *kind);
        ProfileAnswer {
            standing: match &general {
                Some(now) if now == value => Standing::Same,
                Some(_) => Standing::Answered,
                None => Standing::Open,
            },
            change: ProfileChange::Rule {
                rule: kind.koha_name().to_owned(),
                before: general.clone(),
                after: Some((*value).to_owned()),
            },
            now: Now::Rule {
                value: general,
                others,
            },
        }
    });
    choices.chain(rules).collect()
}

/// The rule of `kind` for any branch, category and policy, and how many others there are.
fn general_rule(rules: &[CirculationRule], kind: RuleKind) -> (Option<String>, usize) {
    let of_kind = || rules.iter().filter(move |rule| rule.kind == kind);
    let general = of_kind().find(|rule| rule.scope == RuleScopeKey::default());
    (
        general.map(|rule| rule.value.clone()),
        of_kind().count() - usize::from(general.is_some()),
    )
}

/// A profile applied to the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileApplication {
    /// Its id.
    pub id: i64,
    /// The profile.
    pub profile: LibraryProfile,
    /// Whether the installation applied it, which nobody undoes: there was no library
    /// before it.
    pub origin: bool,
    /// When.
    pub at: jiff::Timestamp,
    /// What it changed.
    pub changes: Vec<ProfileChange>,
    /// When it was undone, if it was.
    pub undone: Option<jiff::Timestamp>,
}

/// What undoing an application does (item 17).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UndoPlan {
    /// The changes that give back what was there before.
    pub back: Vec<ProfileChange>,
    /// The changes of the application that stay, because someone changed the answer since.
    pub left: Vec<ProfileChange>,
}

impl ProfileApplication {
    /// What undoing it does, with the answers the library has now.
    #[must_use]
    pub fn undo_plan(&self, policies: &Policies, rules: &[CirculationRule]) -> UndoPlan {
        let mut plan = UndoPlan::default();
        for change in &self.changes {
            let untouched = match change {
                ProfileChange::Choice { choice, after, .. } => {
                    let now = in_force(policies, choice.0);
                    saved(&now.value, now.source) == *after
                }
                ProfileChange::Rule { rule, after, .. } => RuleKind::from_koha_name(rule)
                    .is_some_and(|kind| general_rule(rules, kind).0 == *after),
            };
            if untouched {
                plan.back.push(change.reversed());
            } else {
                plan.left.push(change.clone());
            }
        }
        plan
    }
}

/// The application that may be undone: the last one, unless the installation made it
/// (item 16). Undoing one under it would give back values that the later one replaced.
#[must_use]
pub fn undoable(applications: &[ProfileApplication]) -> Option<&ProfileApplication> {
    applications
        .iter()
        .rfind(|application| application.undone.is_none())
        .filter(|application| !application.origin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_data::policy_choice::ChoiceKey;

    /// Every value of the registry of profiles is one its choice takes, and the page of the
    /// choices saves (item 6).
    #[test]
    fn every_answer_of_every_profile_is_a_value_of_its_choice() {
        for profile in LibraryProfile::ALL {
            assert!(!profile.info().choices.is_empty());
            for (choice, text) in profile.info().choices {
                assert!(
                    choice_value(*choice, text).is_some(),
                    "{}: {} = {text:?}",
                    profile.info().key,
                    choice.key()
                );
            }
        }
    }

    #[test]
    fn a_new_library_has_every_answer_open_or_the_same() {
        let answers = answers(LibraryProfile::School, &Policies::koha_defaults(), &[]);
        let standing = |name: &str| {
            let found = answers.iter().find(|answer| answer.change.name() == name);
            found.unwrap().standing
        };
        assert_eq!(
            standing(ChoiceKey::ReturnBeforeExpiry.key()),
            Standing::Open
        );
        assert_eq!(standing(ChoiceKey::SelfRegistration.key()), Standing::Same);
        assert_eq!(standing("maxissueqty"), Standing::Open);
    }

    #[test]
    fn a_rule_the_library_has_is_answered_and_its_exceptions_are_counted() {
        let rule = |scope, value: &str| CirculationRule {
            kind: RuleKind::Maxissueqty,
            scope,
            value: value.to_owned(),
        };
        let one = RuleScopeKey {
            branch: Some(elzevir_domain::catalog::BranchId(1)),
            ..RuleScopeKey::default()
        };
        let rules = [rule(RuleScopeKey::default(), "10"), rule(one, "4")];
        let answers = answers(LibraryProfile::School, &Policies::koha_defaults(), &rules);
        let found = answers
            .iter()
            .find(|answer| answer.change.name() == "maxissueqty")
            .unwrap();
        assert_eq!(found.standing, Standing::Answered);
        assert_eq!(
            found.now,
            Now::Rule {
                value: Some("10".to_owned()),
                others: 1
            }
        );
        assert_eq!(
            found.change.as_rule().unwrap().values,
            [("maxissueqty".to_owned(), Some("3".to_owned()))]
        );
    }

    #[test]
    fn undoing_gives_back_only_what_nobody_changed_since() {
        let changed = |rule: &str, before: Option<&str>, after: &str| ProfileChange::Rule {
            rule: rule.to_owned(),
            before: before.map(str::to_owned),
            after: Some(after.to_owned()),
        };
        let application = ProfileApplication {
            id: 1,
            profile: LibraryProfile::School,
            origin: false,
            at: jiff::Timestamp::UNIX_EPOCH,
            changes: vec![
                changed("maxissueqty", Some("10"), "3"),
                changed("finedays", None, "1"),
            ],
            undone: None,
        };
        let now = [
            CirculationRule {
                kind: RuleKind::Maxissueqty,
                scope: RuleScopeKey::default(),
                value: "4".to_owned(),
            },
            CirculationRule {
                kind: RuleKind::Finedays,
                scope: RuleScopeKey::default(),
                value: "1".to_owned(),
            },
        ];
        let plan = application.undo_plan(&Policies::koha_defaults(), &now);
        assert_eq!(plan.left, [changed("maxissueqty", Some("10"), "3")]);
        assert_eq!(plan.back, [changed("finedays", None, "1").reversed()]);

        // Only the last one, and never the one of the installation.
        let earlier = ProfileApplication {
            id: 0,
            origin: true,
            ..application.clone()
        };
        let undone = ProfileApplication {
            undone: Some(jiff::Timestamp::UNIX_EPOCH),
            ..application.clone()
        };
        assert_eq!(
            undoable(&[earlier.clone(), application.clone()]),
            Some(&application)
        );
        assert_eq!(undoable(&[earlier, undone]), None);
    }
}
