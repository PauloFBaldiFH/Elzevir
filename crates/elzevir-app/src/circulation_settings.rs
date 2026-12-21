// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices the institution saves: one row, `circulation_settings`, written
//! only through these commands (ADR 0021, item 4; docs/specs/operations/policy-choices.md,
//! items 12 to 16).

/// The registry's key of a choice, for the stores that write a column per choice.
pub use elzevir_data::policy_choice::ChoiceKey;
use elzevir_data::policy_choice::{ChoiceDomain, ChoiceType};
use elzevir_domain::policy::{CirculationPolicy, Resolved};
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
}

impl ChoiceValue {
    /// Whether the value is of the type `choice` declares.
    #[must_use]
    pub const fn fits(self, choice: ChoiceKey) -> bool {
        match (self, choice.info().value) {
            (Self::Boolean(_), ChoiceType::Boolean { .. }) => true,
        }
    }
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
    },
    /// Empties one choice, so the file or Koha's default applies again.
    Reset {
        /// The choice.
        choice: Choice,
        /// The version of the row the person edited.
        row_version: i64,
    },
    /// The switch from Koha: the values Koha had, saved whatever the version.
    MigrateKoha {
        /// The choices and their values.
        values: Vec<(Choice, ChoiceValue)>,
    },
}

impl CirculationSettingsCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Save { .. } => "circulation_settings.save",
            Self::Reset { .. } => "circulation_settings.reset",
            Self::MigrateKoha { .. } => "circulation_settings.migrate_koha",
        }
    }

    /// The first choice that this command cannot write: one of another domain's row, or a
    /// value of another type (item 14).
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
                _ => Ok(()),
            }
        };
        match self {
            Self::Save { choice, value, .. } => check(*choice, Some(*value)),
            Self::Reset { choice, .. } => check(*choice, None),
            Self::MigrateKoha { values } => values
                .iter()
                .try_for_each(|(choice, value)| check(*choice, Some(*value))),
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
        ChoiceKey::ReturnBeforeExpiry => {
            let Resolved { value, source } = policy.return_before_expiry();
            Resolved {
                value: ChoiceValue::Boolean(value),
                source,
            }
        }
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
                },
            ),
        ];
        let last = last_change(&reset, ChoiceKey::ReturnBeforeExpiry).unwrap();
        assert_eq!((last.seq, last.before, last.after), (9, Some(on), None));
    }

    #[test]
    fn every_circulation_choice_takes_a_value_of_its_type() {
        for choice in ChoiceKey::ALL {
            let value = match choice.info().value {
                ChoiceType::Boolean { koha_default } => ChoiceValue::Boolean(!koha_default),
            };
            let command = CirculationSettingsCommand::MigrateKoha {
                values: vec![(Choice(choice), value)],
            };
            assert_eq!(command.check(), Ok(()), "{}", choice.key());
        }
    }
}
