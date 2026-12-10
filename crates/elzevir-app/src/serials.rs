// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands on the serial frequencies and numbering patterns
//! (docs/specs/serials/frequencies-and-patterns.md).

use elzevir_domain::serial::frequency::{FactoryFrequency, FrequencyRule, RuleRefusal};
use elzevir_domain::serial::numbering::{FactoryPattern, NumberingPattern, PatternRefusal};
use elzevir_domain::serial::{MAX_NAME_CHARS, RowState, valid_name};
use serde::{Deserialize, Serialize};

/// Most characters of a pattern's description.
pub const MAX_DESCRIPTION_CHARS: usize = 500;

/// A frequency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FrequencyId(pub i64);

/// A numbering pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PatternId(pub i64);

/// A frequency or a pattern, for the commands both share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SerialRow {
    /// A frequency.
    Frequency(FrequencyId),
    /// A numbering pattern.
    Pattern(PatternId),
}

/// A frequency as the library sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frequency {
    /// Which frequency.
    pub id: FrequencyId,
    /// The factory row it is, if any; its name then comes from Fluent unless `name` is set.
    pub factory: Option<FactoryFrequency>,
    /// The name the library gave it.
    pub name: Option<String>,
    /// Its rule.
    pub rule: FrequencyRule,
    /// Offered for new subscriptions or retired.
    pub state: RowState,
    /// The version the edit form sends back.
    pub row_version: i64,
}

/// A numbering pattern as the library sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pattern {
    /// Which pattern.
    pub id: PatternId,
    /// The factory row it is, if any; its name, description, formula and counter labels
    /// then come from Fluent unless the library wrote its own.
    pub factory: Option<FactoryPattern>,
    /// The name the library gave it.
    pub name: Option<String>,
    /// The library's description.
    pub description: Option<String>,
    /// The formula and counters; for a factory row whose formula the library did not
    /// write, the English formula, which the interface replaces by Fluent's.
    pub pattern: NumberingPattern,
    /// Whether the formula is the library's own text.
    pub own_formula: bool,
    /// Offered for new subscriptions or retired.
    pub state: RowState,
    /// The version the edit form sends back.
    pub row_version: i64,
}

/// What a frequency is saved with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequencyDraft {
    /// The name; none keeps a factory row's Fluent name.
    pub name: Option<String>,
    /// The rule.
    pub rule: FrequencyRule,
}

/// What a pattern is saved with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternDraft {
    /// The name; none keeps a factory row's Fluent name.
    pub name: Option<String>,
    /// The description, if any.
    pub description: Option<String>,
    /// The formula and counters.
    pub pattern: NumberingPattern,
    /// Whether the formula is the library's text; when false on a factory row, the
    /// formula stays Fluent's (spec, item 12).
    pub own_formula: bool,
}

/// A change to the frequencies or patterns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialCommand {
    /// A new frequency, or a change to one with the version the person read.
    SaveFrequency {
        /// The frequency changed, or none for a new one.
        id: Option<(FrequencyId, i64)>,
        /// What it is saved with.
        draft: FrequencyDraft,
    },
    /// A new pattern, or a change to one with the version the person read.
    SavePattern {
        /// The pattern changed, or none for a new one.
        id: Option<(PatternId, i64)>,
        /// What it is saved with.
        draft: Box<PatternDraft>,
    },
    /// The row moves one place up or down in its list.
    Move {
        /// The row.
        row: SerialRow,
        /// Up when true, down otherwise.
        up: bool,
    },
    /// The row is retired or brought back (item 13).
    SetState {
        /// The row.
        row: SerialRow,
        /// Its new state.
        state: RowState,
    },
    /// The row is deleted (item 14).
    Delete {
        /// The row.
        row: SerialRow,
    },
    /// Koha's frequencies and patterns from the switch (items 21 to 25).
    MigrateKoha {
        /// What each Koha row becomes, in Koha's order.
        batch: Box<crate::koha_migration::KohaSerialsBatch>,
    },
}

impl SerialCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::SaveFrequency { .. } => "serials.save_frequency",
            Self::SavePattern { .. } => "serials.save_pattern",
            Self::Move { .. } => "serials.move",
            Self::SetState { .. } => "serials.set_state",
            Self::Delete { .. } => "serials.delete",
            Self::MigrateKoha { .. } => "serials.migrate_koha",
        }
    }
}

/// What a successful serials command returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SerialOutput {
    /// The row saved, new or changed.
    Saved(SerialRow),
    /// The change was made.
    Done,
    /// What the switch did (items 21 to 25).
    KohaMigrated(crate::koha_migration::KohaSerialsMigrated),
}

/// Why a serials command was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SerialRefusal {
    /// The name is empty or longer than [`MAX_NAME_CHARS`], or missing on a row that is
    /// not a factory row.
    #[error("a name needs 1 to {MAX_NAME_CHARS} characters")]
    BadName,
    /// Another row of the list has this name, ignoring case.
    #[error("another row has this name")]
    NameTaken,
    /// The description is longer than [`MAX_DESCRIPTION_CHARS`].
    #[error("a description has at most {MAX_DESCRIPTION_CHARS} characters")]
    BadDescription,
    /// The frequency's rule.
    #[error(transparent)]
    Rule(#[from] RuleRefusal),
    /// The pattern.
    #[error(transparent)]
    Pattern(#[from] PatternRefusal),
    /// No such row.
    #[error("no such frequency or pattern")]
    Unknown,
    /// Someone changed the row since it was read.
    #[error("the row changed meanwhile")]
    Stale,
    /// Subscriptions use the frequency or pattern; it can be retired instead (item 1.9 of
    /// docs/specs/serials/subscriptions.md).
    #[error("{subscriptions} subscriptions use it")]
    InUse {
        /// How many subscriptions use it.
        subscriptions: usize,
    },
}

impl SerialRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::BadName => "serial-bad-name",
            Self::NameTaken => "serial-name-taken",
            Self::BadDescription => "serial-bad-description",
            Self::Rule(refusal) => refusal.message_key(),
            Self::Pattern(refusal) => refusal.message_key(),
            Self::Unknown => "serial-unknown-row",
            Self::Stale => "serial-stale-row",
            Self::InUse { .. } => "serial-row-in-use",
        }
    }
}

/// `name` trimmed, when it is usable; none stays none.
///
/// # Errors
///
/// [`SerialRefusal::BadName`] for an empty or too long name.
pub fn checked_name(name: Option<&str>) -> Result<Option<String>, SerialRefusal> {
    match name {
        None => Ok(None),
        Some(name) if valid_name(name) => Ok(Some(name.trim().to_owned())),
        Some(_) => Err(SerialRefusal::BadName),
    }
}

/// `description` trimmed, empty as none.
///
/// # Errors
///
/// [`SerialRefusal::BadDescription`] past [`MAX_DESCRIPTION_CHARS`].
pub fn checked_description(description: Option<&str>) -> Result<Option<String>, SerialRefusal> {
    let description = description.map(str::trim).filter(|text| !text.is_empty());
    match description {
        Some(text) if text.chars().count() > MAX_DESCRIPTION_CHARS => {
            Err(SerialRefusal::BadDescription)
        }
        _ => Ok(description.map(str::to_owned)),
    }
}

/// A serials read or change failed or was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SerialSettingsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] SerialRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("serial settings unavailable: {0}")]
    Unavailable(String),
}

/// How many subscriptions use each frequency and pattern (docs/specs/serials/
/// subscriptions.md, item 18); a row no subscription uses is absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SerialUses {
    /// Subscriptions by frequency.
    pub frequencies: std::collections::BTreeMap<FrequencyId, usize>,
    /// Subscriptions by numbering pattern.
    pub patterns: std::collections::BTreeMap<PatternId, usize>,
}

/// The serial frequencies and numbering patterns, read and changed.
pub trait SerialSettings: Send + Sync {
    /// Every frequency, in the library's order.
    ///
    /// # Errors
    /// [`SerialSettingsError::Unavailable`] when storage fails.
    fn frequencies(&self) -> Result<Vec<Frequency>, SerialSettingsError>;

    /// Every numbering pattern, in the library's order.
    ///
    /// # Errors
    /// [`SerialSettingsError::Unavailable`] when storage fails.
    fn patterns(&self) -> Result<Vec<Pattern>, SerialSettingsError>;

    /// How many subscriptions use each frequency and pattern.
    ///
    /// # Errors
    /// [`SerialSettingsError::Unavailable`] when storage fails.
    fn uses(&self) -> Result<SerialUses, SerialSettingsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`SerialSettingsError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: SerialCommand,
    ) -> Result<SerialOutput, SerialSettingsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_descriptions_are_trimmed_and_bounded() {
        assert_eq!(
            checked_name(Some("  Mensal ")),
            Ok(Some("Mensal".to_owned()))
        );
        assert_eq!(checked_name(None), Ok(None));
        assert_eq!(checked_name(Some("   ")), Err(SerialRefusal::BadName));
        assert_eq!(
            checked_name(Some(&"a".repeat(101))),
            Err(SerialRefusal::BadName)
        );
        assert_eq!(checked_description(Some("  ")), Ok(None));
        assert_eq!(
            checked_description(Some(&"a".repeat(501))),
            Err(SerialRefusal::BadDescription)
        );
    }
}
