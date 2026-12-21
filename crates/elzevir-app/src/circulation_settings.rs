// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices the institution saves: one row, `circulation_settings`, written
//! only through these commands (ADR 0021, item 4; docs/specs/operations/policy-choices.md,
//! items 12 to 16).

/// The registry's key of a choice, for the stores that write a column per choice.
pub use elzevir_data::policy_choice::ChoiceKey;
use elzevir_data::policy_choice::{ChoiceDomain, ChoiceType, Sensitivity};
pub use elzevir_domain::policy::MoneyLimit;
use elzevir_domain::policy::{CirculationPolicy, Resolved, Source};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A choice of the registry, logged by its stable key so that the audit entry reads the
/// same after the registry grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Choice(pub ChoiceKey);

impl Serialize for Choice {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.key())
    }
}

impl<'de> Deserialize<'de> for Choice {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        ChoiceKey::from_key(&key)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown policy choice `{key}`")))
    }
}

/// A value of a choice, of the type its registry entry declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceValue {
    /// Yes or no.
    Boolean(bool),
    /// An amount above which something stops, or no limit.
    MoneyLimit(MoneyLimit),
    /// One of a closed list of values, by its name.
    Option(OptionName),
}

impl ChoiceValue {
    /// Whether the value is of the type `choice` declares, and for a list one of its values.
    #[must_use]
    pub fn fits(self, choice: ChoiceKey) -> bool {
        match (self, choice.info().value) {
            (Self::Boolean(_), ChoiceType::Boolean { .. })
            | (Self::MoneyLimit(_), ChoiceType::MoneyLimit { .. }) => true,
            (Self::Option(name), ChoiceType::Options { values, .. }) => values.contains(&name.0),
            _ => false,
        }
    }
}

/// The name of a value of a list choice, one of those the registry declares, so it stays
/// `Copy` and is logged by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OptionName(pub &'static str);

impl OptionName {
    /// The registry's own name for `name`, when some list choice declares it.
    #[must_use]
    pub fn declared(name: &str) -> Option<Self> {
        ChoiceKey::ALL
            .iter()
            .filter_map(|choice| match choice.info().value {
                ChoiceType::Options { values, .. } => Some(values),
                _ => None,
            })
            .flat_map(|values| values.iter())
            .find(|value| **value == name)
            .map(|value| Self(value))
    }
}

impl Serialize for OptionName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for OptionName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::declared(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown choice value `{name}`")))
    }
}

/// The most characters a reason for a change keeps (item 23).
pub const REASON_MAX_CHARS: usize = 500;

/// Whether `reason` is a reason: some text that is not only blanks, within the limit.
fn is_reason(reason: Option<&str>) -> bool {
    reason.is_some_and(|reason| {
        !reason.trim().is_empty() && reason.chars().count() <= REASON_MAX_CHARS
    })
}

/// A change to the circulation choices (items 13 to 15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CirculationSettingsCommand {
    /// Saves one choice, at the version of the row the person read.
    Save {
        /// The choice.
        choice: Choice,
        /// Its new value.
        value: ChoiceValue,
        /// The version of the row the person edited.
        row_version: i64,
        /// Why, required for a choice that moves money or blocks patrons (item 23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Empties one choice, so the file or Koha's default applies again.
    Reset {
        /// The choice.
        choice: Choice,
        /// The version of the row the person edited.
        row_version: i64,
        /// Why, required for a choice that moves money or blocks patrons (item 23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The switch from Koha: the values Koha had, saved whatever the version.
    MigrateKoha {
        /// The choices and their values.
        values: Vec<(Choice, ChoiceValue)>,
    },
    /// A change to the register of desk exception reasons, which the block matrix uses
    /// (docs/specs/circulation/desk-exceptions.md, item 4). It leaves the row's version.
    ExceptionReason(crate::desk_exceptions::ExceptionReasonChange),
}

impl CirculationSettingsCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "circulation_settings.save",
            Self::Reset { .. } => "circulation_settings.reset",
            Self::MigrateKoha { .. } => "circulation_settings.migrate_koha",
            Self::ExceptionReason(change) => change.kind(),
        }
    }

    /// The reason the command gives, if any.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Save { reason, .. } | Self::Reset { reason, .. } => reason.as_deref(),
            Self::MigrateKoha { .. } | Self::ExceptionReason(_) => None,
        }
    }

    /// The first choice that this command cannot write: one of another domain's row, a
    /// value of another type, a money limit below zero, or a change of a money or
    /// patron-block choice without a reason (items 14 and 23).
    ///
    /// # Errors
    /// [`CirculationSettingsRefusal`] naming that choice.
    pub fn check(&self) -> Result<(), CirculationSettingsRefusal> {
        let check = |choice: Choice, value: Option<ChoiceValue>| {
            if choice.0.info().domain != ChoiceDomain::Circulation {
                return Err(CirculationSettingsRefusal::NotCirculation(choice));
            }
            match value {
                Some(value) if !value.fits(choice.0) => {
                    Err(CirculationSettingsRefusal::WrongType(choice))
                }
                Some(ChoiceValue::MoneyLimit(MoneyLimit::Above(amount))) if amount.0 < 0 => {
                    Err(CirculationSettingsRefusal::NegativeAmount(choice))
                }
                _ => Ok(()),
            }
        };
        // The switch from Koha carries Koha's values, not a person's decision.
        let reasoned = |choice: Choice| match choice.0.info().sensitivity {
            Sensitivity::Ordinary => Ok(()),
            Sensitivity::Money | Sensitivity::PatronBlock if is_reason(self.reason()) => Ok(()),
            Sensitivity::Money | Sensitivity::PatronBlock => {
                Err(CirculationSettingsRefusal::ReasonRequired(choice))
            }
        };
        let too_long = self
            .reason()
            .is_some_and(|reason| reason.chars().count() > REASON_MAX_CHARS);
        if too_long && let Self::Save { choice, .. } | Self::Reset { choice, .. } = self {
            return Err(CirculationSettingsRefusal::ReasonRequired(*choice));
        }
        match self {
            Self::Save { choice, value, .. } => {
                check(*choice, Some(*value))?;
                reasoned(*choice)
            }
            Self::Reset { choice, .. } => {
                check(*choice, None)?;
                reasoned(*choice)
            }
            Self::MigrateKoha { values } => values
                .iter()
                .try_for_each(|(choice, value)| check(*choice, Some(*value))),
            Self::ExceptionReason(change) => change
                .clone()
                .checked()
                .map(drop)
                .map_err(CirculationSettingsRefusal::ExceptionReason),
        }
    }
}

/// Why a change to the circulation choices was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CirculationSettingsRefusal {
    /// Someone saved the choices since they were read (item 13).
    #[error("the circulation choices changed meanwhile")]
    Stale,
    /// The choice is kept in another domain's row.
    #[error("{} is not a circulation choice", .0.0.key())]
    NotCirculation(Choice),
    /// The value is not of the choice's type.
    #[error("the value does not fit {}", .0.0.key())]
    WrongType(Choice),
    /// A money limit below zero.
    #[error("the amount of {} is below zero", .0.0.key())]
    NegativeAmount(Choice),
    /// The choice moves money or blocks patrons, and the change gives no reason, or one
    /// longer than [`REASON_MAX_CHARS`].
    #[error("changing {} needs a reason", .0.0.key())]
    ReasonRequired(Choice),
    /// A change to the register of desk exception reasons was refused.
    #[error(transparent)]
    ExceptionReason(crate::desk_exceptions::ExceptionReasonRefusal),
}

/// The circulation choices failed or were refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CirculationSettingsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] CirculationSettingsRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("circulation choices unavailable: {0}")]
    Unavailable(String),
}

/// What saving a value would touch, read before it is saved (ADR 0021, item 6;
/// policy-choices.md, item 19). The choices apply to the next operations, so a preview
/// counts what the next operations will meet; what was recorded does not change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Impact {
    /// `ReturnBeforeExpiry` turned on: the open loans due after their patron's enrolment
    /// ends, whose next renewal will stop at that end.
    LoansPastEnrolment {
        /// How many loans.
        loans: u64,
        /// Of how many patrons.
        patrons: u64,
    },
    /// `ReturnBeforeExpiry` turned off: the open loans due on their patron's enrolment
    /// end, whose next renewal will run its whole period.
    LoansAtEnrolmentEnd {
        /// How many loans.
        loans: u64,
        /// Of how many patrons.
        patrons: u64,
    },
    /// A debt limit: the patrons whose debt, as that limit measures it, is above the limit
    /// in force now and above the value previewed.
    PatronsOverLimit {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
    /// The overdue fine cap: the patrons whose overdue fines already reach the cap in
    /// force now and the value previewed, whose fines would not grow.
    PatronsAtFineCap {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
    /// Overdue loans and renewals: the open loans whose renewal the overdues refuse now and
    /// with the value previewed, at the time of the preview.
    LoansNotRenewing {
        /// How many now.
        now: u64,
        /// How many with the value previewed.
        after: u64,
    },
}

/// The last change of one choice, read from its History, to show and to undo
/// (policy-choices.md, item 20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastChange {
    /// Its place in the log.
    pub seq: i64,
    /// When, `YYYY-MM-DDTHH:MM:SSZ` in UTC, when the log kept it.
    pub at: Option<String>,
    /// The staff login that made it, when there was one.
    pub actor: Option<String>,
    /// The saved value before it; `None` when the column was empty.
    pub before: Option<ChoiceValue>,
    /// The saved value it left; `None` when it emptied the column.
    pub after: Option<ChoiceValue>,
    /// The reason it gave, if any.
    pub reason: Option<String>,
}

/// One logged command of the row's History, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedChange {
    /// Its place in the log.
    pub seq: i64,
    /// When, if kept.
    pub at: Option<String>,
    /// The staff login, if any.
    pub actor: Option<String>,
    /// The command as logged.
    pub command: CirculationSettingsCommand,
}

/// The last change of `choice` in `logged` (oldest first), with the value it replaced.
#[must_use]
pub fn last_change(logged: &[LoggedChange], choice: ChoiceKey) -> Option<LastChange> {
    let mut saved: Option<ChoiceValue> = None;
    let mut last = None;
    for entry in logged {
        let after = match &entry.command {
            CirculationSettingsCommand::Save {
                choice: Choice(key),
                value,
                ..
            } if *key == choice => Some(*value),
            CirculationSettingsCommand::Reset {
                choice: Choice(key),
                ..
            } if *key == choice => None,
            CirculationSettingsCommand::MigrateKoha { values } => {
                match values.iter().find(|(Choice(key), _)| *key == choice) {
                    Some((_, value)) => Some(*value),
                    None => continue,
                }
            }
            _ => continue,
        };
        last = Some(LastChange {
            seq: entry.seq,
            at: entry.at.clone(),
            actor: entry.actor.clone(),
            before: saved,
            after,
            reason: entry.command.reason().map(str::to_owned),
        });
        saved = after;
    }
    last
}

/// The value of `choice` in force under `policy`, with its source (item 17). Each choice
/// names its getter, so a new one does not compile without it.
#[must_use]
pub const fn in_force(policy: &CirculationPolicy, choice: ChoiceKey) -> Resolved<ChoiceValue> {
    match choice {
        ChoiceKey::ReturnBeforeExpiry => boolean(policy.return_before_expiry()),
        ChoiceKey::AllowFineOverride => boolean(policy.allow_fine_override()),
        ChoiceKey::AllFinesNeedOverride => boolean(policy.all_fines_need_override()),
        ChoiceKey::CheckoutDebtLimit => money(policy.checkout_debt_limit()),
        ChoiceKey::RenewalDebtLimit => money(policy.renewal_debt_limit()),
        ChoiceKey::HoldDebtLimit => money(policy.hold_debt_limit()),
        ChoiceKey::OverdueFineCap => money(policy.overdue_fine_cap()),
        ChoiceKey::OverduesBlockRenewing => {
            let resolved = policy.overdues_block_renewing();
            named(resolved.value.koha_name(), resolved.source)
        }
        ChoiceKey::FinesCalendar => {
            let resolved = policy.fines_calendar();
            named(resolved.value.koha_name(), resolved.source)
        }
        ChoiceKey::FinesIncludeGracePeriod => boolean(policy.fines_include_grace_period()),
        ChoiceKey::ChargeFinesOnClosedDays => boolean(policy.charge_fines_on_closed_days()),
        ChoiceKey::SuspensionsCalendar => {
            let resolved = policy.suspensions_calendar();
            named(resolved.value.koha_name(), resolved.source)
        }
        ChoiceKey::CumulativeRestrictionPeriods => boolean(policy.cumulative_restriction_periods()),
        ChoiceKey::OverdueNoticeCalendar => boolean(policy.overdue_notice_calendar()),
    }
}

/// A value of a list choice, by Koha's name, with its source.
const fn named(name: &'static str, source: Source) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Option(OptionName(name)),
        source,
    }
}

const fn boolean(resolved: Resolved<bool>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::Boolean(resolved.value),
        source: resolved.source,
    }
}

const fn money(resolved: Resolved<MoneyLimit>) -> Resolved<ChoiceValue> {
    Resolved {
        value: ChoiceValue::MoneyLimit(resolved.value),
        source: resolved.source,
    }
}

/// The circulation choices, read and changed.
pub trait CirculationSettingsStore: Send + Sync {
    /// The row as saved, with its version.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn circulation_row(
        &self,
    ) -> Result<elzevir_domain::policy::CirculationRow, CirculationSettingsError>;

    /// The policy in force now, from the same resolution the operations use, to show each
    /// value with its source (item 17).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn policy_in_force(&self) -> Result<CirculationPolicy, CirculationSettingsError>;

    /// What saving `value` for `choice` would touch, when the choice has a preview.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn impact(
        &self,
        choice: ChoiceKey,
        value: ChoiceValue,
    ) -> Result<Option<Impact>, CirculationSettingsError>;

    /// Every reason of the register of desk exception reasons, retired ones too, by name
    /// (desk-exceptions.md, item 4).
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn exception_reasons(
        &self,
    ) -> Result<Vec<crate::desk_exceptions::ExceptionReason>, CirculationSettingsError>;

    /// The row's changes, oldest first.
    ///
    /// # Errors
    /// [`CirculationSettingsError::Unavailable`] when storage fails.
    fn changes(&self) -> Result<Vec<LoggedChange>, CirculationSettingsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`CirculationSettingsError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: CirculationSettingsCommand,
    ) -> Result<(), CirculationSettingsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_logged_by_its_stable_key() {
        let command = CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::ReturnBeforeExpiry),
            value: ChoiceValue::Boolean(true),
            row_version: 3,
            reason: None,
        };
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(
            json,
            r#"{"Save":{"choice":"circulation.due_date.return_before_expiry","value":{"boolean":true},"row_version":3}}"#
        );
        assert_eq!(
            serde_json::from_str::<CirculationSettingsCommand>(&json).unwrap(),
            command
        );
        assert!(serde_json::from_str::<Choice>(r#""circulation.due_date.unknown""#).is_err());
    }

    fn logged(seq: i64, command: CirculationSettingsCommand) -> LoggedChange {
        LoggedChange {
            seq,
            at: None,
            actor: Some("adm".to_owned()),
            command,
        }
    }

    #[test]
    fn the_last_change_names_the_value_it_replaced() {
        let choice = Choice(ChoiceKey::ReturnBeforeExpiry);
        let on = ChoiceValue::Boolean(true);
        assert_eq!(last_change(&[], ChoiceKey::ReturnBeforeExpiry), None);
        let history = [
            logged(
                3,
                CirculationSettingsCommand::MigrateKoha {
                    values: vec![(choice, ChoiceValue::Boolean(false))],
                },
            ),
            logged(
                7,
                CirculationSettingsCommand::Save {
                    choice,
                    value: on,
                    row_version: 2,
                    reason: None,
                },
            ),
        ];
        let last = last_change(&history, ChoiceKey::ReturnBeforeExpiry).unwrap();
        assert_eq!(
            (last.seq, last.before, last.after),
            (7, Some(ChoiceValue::Boolean(false)), Some(on))
        );
        let reset = [
            history[1].clone(),
            logged(
                9,
                CirculationSettingsCommand::Reset {
                    choice,
                    row_version: 3,
                    reason: Some("back to Koha".to_owned()),
                },
            ),
        ];
        let last = last_change(&reset, ChoiceKey::ReturnBeforeExpiry).unwrap();
        assert_eq!((last.seq, last.before, last.after), (9, Some(on), None));
        assert_eq!(last.reason.as_deref(), Some("back to Koha"));
    }

    #[test]
    fn every_circulation_choice_takes_a_value_of_its_type() {
        for choice in ChoiceKey::ALL {
            let value = match choice.info().value {
                ChoiceType::Boolean { koha_default } => ChoiceValue::Boolean(!koha_default),
                ChoiceType::MoneyLimit { .. } => ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
                ChoiceType::Options { values, .. } => {
                    ChoiceValue::Option(OptionName(values[values.len() - 1]))
                }
            };
            let command = CirculationSettingsCommand::MigrateKoha {
                values: vec![(Choice(choice), value)],
            };
            assert_eq!(command.check(), Ok(()), "{}", choice.key());
        }
    }

    /// Koha's default of every choice is what the resolution gives with nothing saved.
    #[test]
    fn every_choice_starts_at_the_registry_default() {
        let policy = CirculationPolicy::koha_defaults();
        for choice in ChoiceKey::ALL {
            let expected = match choice.info().value {
                ChoiceType::Boolean { koha_default } => ChoiceValue::Boolean(koha_default),
                ChoiceType::MoneyLimit { koha_default_cents } => {
                    ChoiceValue::MoneyLimit(MoneyLimit::from_cents(koha_default_cents))
                }
                ChoiceType::Options { koha_default, .. } => {
                    ChoiceValue::Option(OptionName(koha_default))
                }
            };
            assert_eq!(
                in_force(&policy, choice).value,
                expected,
                "{}",
                choice.key()
            );
        }
    }

    fn save(
        choice: ChoiceKey,
        value: ChoiceValue,
        reason: Option<&str>,
    ) -> CirculationSettingsCommand {
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version: 1,
            reason: reason.map(str::to_owned),
        }
    }

    /// A money or patron-block choice needs a reason; a limit is zero or more (item 23).
    #[test]
    fn money_choices_need_a_reason_and_an_amount_above_zero() {
        use elzevir_domain::catalog::Money;
        let cap = ChoiceKey::OverdueFineCap;
        let limit = |cents| ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(cents)));
        let refused = |reason| CirculationSettingsRefusal::ReasonRequired(Choice(reason));
        assert_eq!(save(cap, limit(2_000), None).check(), Err(refused(cap)));
        assert_eq!(
            save(cap, limit(2_000), Some("  ")).check(),
            Err(refused(cap))
        );
        let long = "x".repeat(REASON_MAX_CHARS + 1);
        assert_eq!(
            save(cap, limit(2_000), Some(&long)).check(),
            Err(refused(cap))
        );
        assert_eq!(
            save(cap, limit(2_000), Some("board decision")).check(),
            Ok(())
        );
        assert_eq!(
            save(cap, limit(-1), Some("below")).check(),
            Err(CirculationSettingsRefusal::NegativeAmount(Choice(cap)))
        );
        // A limit of zero is a limit: no debt, or no fine (Koha's `0.00`).
        assert_eq!(save(cap, limit(0), Some("zero")).check(), Ok(()));
        assert_eq!(
            save(cap, ChoiceValue::Boolean(true), Some("r")).check(),
            Err(CirculationSettingsRefusal::WrongType(Choice(cap)))
        );
        let reset = CirculationSettingsCommand::Reset {
            choice: Choice(ChoiceKey::HoldDebtLimit),
            row_version: 1,
            reason: None,
        };
        assert_eq!(
            reset.check(),
            Err(CirculationSettingsRefusal::ReasonRequired(Choice(
                ChoiceKey::HoldDebtLimit
            )))
        );
        // An ordinary choice needs none, and the switch from Koha gives none.
        assert_eq!(
            save(
                ChoiceKey::ReturnBeforeExpiry,
                ChoiceValue::Boolean(true),
                None
            )
            .check(),
            Ok(())
        );
        let switch = CirculationSettingsCommand::MigrateKoha {
            values: vec![(Choice(cap), limit(2_000))],
        };
        assert_eq!(switch.check(), Ok(()));
        let json = serde_json::to_string(&save(
            cap,
            ChoiceValue::MoneyLimit(MoneyLimit::NoLimit),
            Some("r"),
        ))
        .unwrap();
        assert_eq!(
            json,
            r#"{"Save":{"choice":"circulation.debt.overdue_fine_cap","value":{"money_limit":"no_limit"},"row_version":1,"reason":"r"}}"#
        );
    }
}
