// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying the profile of a kind of library, and undoing it
//! (docs/specs/operations/library-profiles.md, items 9 to 22).
//!
//! A profile answers policy choices and circulation rules together. Applying one is a
//! single change of them all, which keeps what was there before; undoing it gives back
//! what nobody changed since. A library without fines and the choices of another library
//! go the same way.

pub mod file;

use elzevir_data::RuleKind;
use elzevir_data::library_profile::LibraryProfile;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::policy::Source;
use serde::{Deserialize, Serialize};

use crate::circulation_rules::RuleChange;
use crate::circulation_settings::{Choice, ChoiceValue, Policies, choice_permission, in_force};
use crate::staff::Permission;

/// What a person applied: the profile of a kind of library, or a set of answers that is not
/// of one kind (items 29 and 35).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The profile of a kind of library.
    Kind(LibraryProfile),
    /// A library that charges no overdue fine.
    WithoutFines,
    /// The choices of another library, from a file.
    Imported,
}

impl Applied {
    /// Its stable key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Kind(profile) => profile.info().key,
            Self::WithoutFines => "without-fines",
            Self::Imported => "imported",
        }
    }

    /// What has the stable key `key`. No kind of library may take one of the other two: its
    /// key is only letters, and a test keeps it from being `imported`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [Self::WithoutFines, Self::Imported]
            .into_iter()
            .find(|applied| applied.key() == key)
            .or_else(|| LibraryProfile::from_key(key).map(Self::Kind))
    }
}

/// The answers something proposes to the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proposal {
    /// To policy choices.
    pub choices: Vec<(ChoiceKey, ChoiceValue)>,
    /// To circulation rules.
    pub rules: Vec<(RuleKind, RuleScopeKey, String)>,
}

impl Proposal {
    /// Those of the profile of a kind of library.
    #[must_use]
    pub fn of(profile: LibraryProfile) -> Self {
        let info = profile.info();
        Self {
            // A test keeps every value of the registry readable.
            choices: info
                .choices
                .iter()
                .filter_map(|(choice, text)| Some((*choice, choice_value(*choice, text)?)))
                .collect(),
            rules: info
                .rules
                .iter()
                .map(|(kind, value)| (*kind, RuleScopeKey::default(), (*value).to_owned()))
                .collect(),
        }
    }

    /// Those of a library without fines (item 29): each rule that charges by the day
    /// charges nothing, wherever it holds, and what a patron owes stops nothing.
    #[must_use]
    pub fn without_fines(rules: &[CirculationRule]) -> Self {
        let no_limit = ChoiceValue::MoneyLimit(elzevir_domain::policy::MoneyLimit::NoLimit);
        Self {
            choices: DEBT_LIMITS.map(|limit| (limit, no_limit.clone())).into(),
            rules: rules
                .iter()
                .filter(|rule| rule.kind == RuleKind::Fine && charges(&rule.value))
                .map(|rule| (rule.kind, rule.scope, "0".to_owned()))
                .collect(),
        }
    }
}

/// The amounts owed above which a patron is stopped.
const DEBT_LIMITS: [ChoiceKey; 3] = [
    ChoiceKey::CheckoutDebtLimit,
    ChoiceKey::RenewalDebtLimit,
    ChoiceKey::HoldDebtLimit,
];

/// Whether a fine rule's value charges something. One nobody can read is not taken for
/// zero.
#[must_use]
pub fn charges(value: &str) -> bool {
    !value.trim().is_empty() && value.trim().chars().any(|c| !matches!(c, '0' | '.' | ','))
}

/// The overdue fines still owed, which a library without fines does not forgive (item 31).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenFines {
    /// How many.
    pub fines: u64,
    /// How many patrons owe them.
    pub patrons: u64,
    /// Whether some circulation rule still charges one.
    pub charged: bool,
}

/// A profile in the audit log: its stable key.
pub(crate) mod key {
    use super::Applied;
    use serde::de::Error;
    use serde::{Deserialize as _, Deserializer, Serializer};

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes the field by reference"
    )]
    pub(crate) fn serialize<S: Serializer>(profile: &Applied, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(profile.key())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Applied, D::Error> {
        let key = String::deserialize(from)?;
        Applied::from_key(&key)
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
    /// A circulation rule.
    Rule {
        /// Koha's name of the rule.
        rule: String,
        /// Where it holds; a profile writes for any branch, category and policy.
        #[serde(default)]
        scope: RuleScopeKey,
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
                scope,
                before,
                after,
            } => Self::Rule {
                rule,
                scope,
                before: after,
                after: before,
            },
        }
    }

    /// The stable name of what changes, which the page sends back: the key of a choice, or
    /// Koha's name of a rule, with the ids of where it holds when it does not hold
    /// everywhere. The two never meet, because only a key has dots.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Choice { choice, .. } => choice.0.key().to_owned(),
            Self::Rule { rule, scope, .. } if *scope == RuleScopeKey::default() => rule.clone(),
            Self::Rule { rule, scope, .. } => {
                let id = |id: Option<i64>| id.map_or_else(|| "-".to_owned(), |id| id.to_string());
                format!(
                    "{rule}_{}_{}_{}",
                    id(scope.branch.map(|branch| branch.0)),
                    id(scope.category.map(|category| category.0)),
                    id(scope.policy.map(|policy| policy.0))
                )
            }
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
            Self::Rule {
                rule, scope, after, ..
            } => Some(RuleChange {
                scope: *scope,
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
pub fn choice_value(choice: ChoiceKey, text: &str) -> Option<ChoiceValue> {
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

/// The text [`choice_value`] reads as `value`; `None` for a text, which is of its library.
#[must_use]
pub fn choice_text(choice: ChoiceKey, value: &ChoiceValue) -> Option<String> {
    use elzevir_data::policy_choice::ChoiceType;
    use elzevir_domain::policy::MoneyLimit;

    Some(match value {
        ChoiceValue::Boolean(on) => if *on { "1" } else { "0" }.to_owned(),
        ChoiceValue::MoneyLimit(MoneyLimit::NoLimit) => "0".to_owned(),
        ChoiceValue::MoneyLimit(MoneyLimit::Above(limit)) => limit.0.to_string(),
        ChoiceValue::Option(name) => name.0.to_owned(),
        ChoiceValue::WholeNumber(number) => number.to_string(),
        ChoiceValue::OptionSet(set) => match choice.info().value {
            ChoiceType::OptionSet { values, .. } => set.text(values),
            _ => return None,
        },
        ChoiceValue::Text(_) => return None,
    })
}

/// What the library saved of `choice`, by where its value comes from.
fn saved(value: &ChoiceValue, source: Source) -> Option<ChoiceValue> {
    matches!(source, Source::Institution { .. }).then(|| value.clone())
}

/// Every answer of `proposal` against what the library has, choices first, in its order
/// (item 10).
#[must_use]
pub fn answers(
    proposal: Proposal,
    policies: &Policies,
    rules: &[CirculationRule],
) -> Vec<ProfileAnswer> {
    let choices = proposal.choices.into_iter().map(|(choice, after)| {
        let now = in_force(policies, choice);
        let standing = match now.source {
            _ if now.value == after => Standing::Same,
            Source::KohaDefault => Standing::Open,
            Source::File(_) | Source::Institution { .. } | Source::Exception { .. } => {
                Standing::Answered
            }
        };
        ProfileAnswer {
            change: ProfileChange::Choice {
                choice: Choice(choice),
                before: saved(&now.value, now.source),
                after: Some(after),
            },
            now: Now::Choice(now.value, now.source),
            standing,
        }
    });
    let rules = proposal.rules.into_iter().map(|(kind, scope, value)| {
        let before = rule_at(rules, kind, scope);
        let others = if scope == RuleScopeKey::default() {
            others(rules, kind)
        } else {
            0
        };
        ProfileAnswer {
            standing: match &before {
                Some(now) if *now == value => Standing::Same,
                Some(_) => Standing::Answered,
                None => Standing::Open,
            },
            change: ProfileChange::Rule {
                rule: kind.koha_name().to_owned(),
                scope,
                before: before.clone(),
                after: Some(value),
            },
            now: Now::Rule {
                value: before,
                others,
            },
        }
    });
    choices.chain(rules).collect()
}

/// The rule of `kind` saved for exactly `scope`.
fn rule_at(rules: &[CirculationRule], kind: RuleKind, scope: RuleScopeKey) -> Option<String> {
    rules
        .iter()
        .find(|rule| rule.kind == kind && rule.scope == scope)
        .map(|rule| rule.value.clone())
}

/// How many rules of `kind` hold only for a branch, a category or a policy.
fn others(rules: &[CirculationRule], kind: RuleKind) -> usize {
    rules
        .iter()
        .filter(|rule| rule.kind == kind && rule.scope != RuleScopeKey::default())
        .count()
}

/// A profile applied to the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileApplication {
    /// Its id.
    pub id: i64,
    /// The profile.
    pub profile: Applied,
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
                ProfileChange::Rule {
                    rule, scope, after, ..
                } => RuleKind::from_koha_name(rule)
                    .is_some_and(|kind| rule_at(rules, kind, *scope) == *after),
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
        let answers = answers(
            Proposal::of(LibraryProfile::School),
            &Policies::koha_defaults(),
            &[],
        );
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
        let answers = answers(
            Proposal::of(LibraryProfile::School),
            &Policies::koha_defaults(),
            &rules,
        );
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
            scope: RuleScopeKey::default(),
            before: before.map(str::to_owned),
            after: Some(after.to_owned()),
        };
        let application = ProfileApplication {
            id: 1,
            profile: Applied::Kind(LibraryProfile::School),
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

    #[test]
    fn a_kind_of_library_never_takes_a_reserved_key() {
        for profile in LibraryProfile::ALL {
            let kind = Applied::Kind(profile);
            assert_eq!(Applied::from_key(kind.key()), Some(kind));
        }
    }

    /// Each rule that charges goes to zero where it holds, and the ones that charge nothing
    /// are left alone.
    #[test]
    fn without_fines_every_rule_that_charges_goes_to_zero() {
        let one = RuleScopeKey {
            branch: Some(elzevir_domain::catalog::BranchId(1)),
            ..RuleScopeKey::default()
        };
        let two = RuleScopeKey {
            branch: Some(elzevir_domain::catalog::BranchId(2)),
            ..RuleScopeKey::default()
        };
        let fine = |scope, value: &str| CirculationRule {
            kind: RuleKind::Fine,
            scope,
            value: value.to_owned(),
        };
        let rules = [
            fine(RuleScopeKey::default(), "0.50"),
            fine(one, "0.25"),
            fine(two, "0.00"),
        ];
        let policies = Policies::koha_defaults();
        let found = answers(Proposal::without_fines(&rules), &policies, &rules);
        let names: Vec<String> = found.iter().map(|answer| answer.change.name()).collect();
        assert_eq!(
            names[names.len() - 2..],
            ["fine".to_owned(), "fine_1_-_-".to_owned()]
        );
        assert!(charges("x") && !charges("0,00") && !charges(" "));
    }
}
