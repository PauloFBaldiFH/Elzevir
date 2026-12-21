// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices the institution saves: one row, `circulation_settings`, written
//! only through these commands (ADR 0021, item 4; docs/specs/operations/policy-choices.md,
//! items 12 to 16).

/// The registry's key of a choice, for the stores that write a column per choice.
pub use elzevir_data::policy_choice::ChoiceKey;
use elzevir_data::policy_choice::{ChoiceDomain, ChoiceType};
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
