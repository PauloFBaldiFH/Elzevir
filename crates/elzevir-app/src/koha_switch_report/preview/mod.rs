// SPDX-License-Identifier: GPL-3.0-or-later
//! The report the library reads and accepts before the switch from Koha: what will not
//! come, what will come differently and where the points of the rehearsal stand
//! (docs/specs/migration/before-the-switch.md).

use std::fmt;

use serde::{Deserialize, Serialize};

use super::notices::SwitchNotice;
use super::{
    Outcome, PreferenceFate, PreferenceLine, ReportLine, RuleLine, SwitchReport, SwitchReportError,
};
use crate::koha_left_behind::{Group, LeftBehind, LeftLine};
use crate::koha_migration::OverdueLeftover;
use crate::staff::StaffId;

/// Lines of a group the report shows; the rest is one page away (item 6).
pub const EXAMPLES: usize = 3;

/// Which copy of the Koha database a report is about: the SHA-256 of the dump's SQL, in
/// lower case hexadecimal (item 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DumpId(String);

impl DumpId {
    /// The identifier written as `text`, when it is one.
    #[must_use]
    pub fn from_hex(text: &str) -> Option<Self> {
        let digits = text.len() == 64
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        digits.then(|| Self(text.to_owned()))
    }

    /// The whole identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The part people read and compare.
    #[must_use]
    pub fn short(&self) -> &str {
        self.0.get(..12).unwrap_or(&self.0)
    }
}

impl TryFrom<String> for DumpId {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::from_hex(&text).ok_or("not a SHA-256 in lower case hexadecimal")
    }
}

impl From<DumpId> for String {
    fn from(id: DumpId) -> Self {
        id.0
    }
}

impl fmt::Display for DumpId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.short())
    }
}

/// Everything the report is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchPreview {
    /// The copy it is about.
    pub dump: DumpId,
    /// The preferences and the circulation rules, as the switch would report them.
    pub lists: SwitchReport,
    /// The overdue notice rules that do not come, by `overduerules_id`.
    pub overdue_left: Vec<(u64, OverdueLeftover)>,
    /// What none of the steps brings.
    pub left_behind: LeftBehind,
}

/// A group of the report (item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PreviewGroup {
    /// What changes for patrons and Items.
    Notices,
    /// A group of what stays in Koha.
    Left(Group),
    /// Circulation rules that do not come.
    RulesNotBrought,
    /// Circulation rules kept without effect.
    RulesWithoutEffect,
    /// Overdue notice rules that do not come.
    OverdueRules,
    /// Preferences Koha 26.05 does not have, which the triage does not know.
    PreferencesUnknown,
    /// Preferences kept without effect.
    PreferencesWithoutEffect,
    /// Preferences that do not come.
    PreferencesNotBrought,
}

/// One line of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewLine<'a> {
    /// What changes for patrons and Items.
    Notice(&'a SwitchNotice),
    /// What stays in Koha.
    Left(&'a LeftLine),
    /// A preference.
    Preference(&'a PreferenceLine),
    /// A circulation rule.
    Rule(&'a RuleLine),
    /// An overdue notice rule, by `overduerules_id`.
    OverdueRule(u64, OverdueLeftover),
}

/// What Koha's installer writes among the preferences in every library: its version, the MARC
/// format and the frameworks it loaded. Nobody chose them, so nobody is asked about them.
///
/// Koha: `C4::Installer::set_version_syspref`, `set_marcflavour_syspref` and
/// `load_sql_in_order`
const INSTALLER_PREFERENCES: [&str; 3] = ["FrameworksLoaded", "Version", "marcflavour"];

impl PreviewGroup {
    /// Every group, in the order of the report.
    pub const ALL: [Self; 19] = [
        Self::Notices,
        Self::Left(Group::FinishFirst),
        Self::Left(Group::SetUpAgain),
        Self::RulesNotBrought,
        Self::RulesWithoutEffect,
        Self::OverdueRules,
        Self::PreferencesUnknown,
        Self::PreferencesWithoutEffect,
        Self::PreferencesNotBrought,
        Self::Left(Group::NotInVersion),
        Self::Left(Group::SqlReports),
        Self::Left(Group::Notices),
        Self::Left(Group::ValueLists),
        Self::Left(Group::AdditionalFields),
        Self::Left(Group::Attachments),
        Self::Left(Group::Cataloguing),
        Self::Left(Group::Plugins),
        Self::Left(Group::OtherTables),
        Self::Left(Group::History),
    ];

    /// The group of a preference that does not have its whole effect.
    fn of_preference(line: &PreferenceLine) -> Option<Self> {
        if matches!(line.fate, PreferenceFate::NotInVersion) {
            return if INSTALLER_PREFERENCES.contains(&line.name.as_str()) {
                None
            } else {
                Some(Self::PreferencesUnknown)
            };
        }
        match line.fate.outcome() {
            Outcome::Applied => None,
            Outcome::StoredWithoutEffect => Some(Self::PreferencesWithoutEffect),
            Outcome::NotBrought => Some(Self::PreferencesNotBrought),
        }
    }

    /// The group of a circulation rule that does not have its whole effect.
    const fn of_rule(line: &RuleLine) -> Option<Self> {
        match line.fate.outcome() {
            Outcome::Applied => None,
            Outcome::StoredWithoutEffect => Some(Self::RulesWithoutEffect),
            Outcome::NotBrought => Some(Self::RulesNotBrought),
        }
    }
}

impl SwitchPreview {
    /// The lines of one group, in the order of the list each comes from.
    #[must_use]
    pub fn lines(&self, group: PreviewGroup) -> Vec<PreviewLine<'_>> {
        match group {
            PreviewGroup::Notices => self
                .lists
                .notices
                .iter()
                .map(PreviewLine::Notice)
                .collect(),
            PreviewGroup::Left(group) => self
                .left_behind
                .group(group)
                .map(PreviewLine::Left)
                .collect(),
            PreviewGroup::OverdueRules => self
                .overdue_left
                .iter()
                .map(|(id, why)| PreviewLine::OverdueRule(*id, *why))
                .collect(),
            PreviewGroup::RulesNotBrought
            | PreviewGroup::RulesWithoutEffect
            | PreviewGroup::PreferencesUnknown
            | PreviewGroup::PreferencesWithoutEffect
            | PreviewGroup::PreferencesNotBrought => Outcome::ALL
                .into_iter()
                .flat_map(|outcome| self.lists.lines(outcome))
                .filter_map(|line| match line {
                    ReportLine::Preference(line) => (PreviewGroup::of_preference(line)
                        == Some(group))
                    .then_some(PreviewLine::Preference(line)),
                    ReportLine::Rule(line) => (PreviewGroup::of_rule(line) == Some(group))
                        .then_some(PreviewLine::Rule(line)),
                })
                .collect(),
        }
    }
}

/// Where a point of the rehearsal stands (docs/specs/migration/gaps.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapState {
    /// Closed.
    Resolved,
    /// Left as it is, by decision.
    Accepted,
    /// Still open.
    Pending,
}

/// The points G1 to G11 of the rehearsal, by number; a test compares them with
/// docs/specs/migration/gaps.md (item 7).
pub const GAPS: [(u8, GapState); 11] = [
    (1, GapState::Resolved),
    (2, GapState::Resolved),
    (3, GapState::Resolved),
    (4, GapState::Resolved),
    (5, GapState::Resolved),
    (6, GapState::Accepted),
    (7, GapState::Resolved),
    (8, GapState::Resolved),
    (9, GapState::Resolved),
    (10, GapState::Resolved),
    (11, GapState::Pending),
];

/// The acceptance of a report (item 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acceptance {
    /// When, `YYYY-MM-DDTHH:MM:SSZ` in UTC.
    pub at: Option<String>,
    /// The staff login that accepted; `None` when the account is no longer there.
    pub by: Option<String>,
}

/// How a switch started (item 18).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwitchStart {
    /// Recorded by a version that did not ask for an acceptance.
    #[default]
    Unrecorded,
    /// `--rehearsal`: a directory thrown away afterward, without an acceptance.
    Rehearsal,
    /// With the report about this copy accepted.
    Accepted {
        /// The copy.
        dump: DumpId,
        /// Who accepted it and when.
        acceptance: Acceptance,
    },
}

/// The latest report the audit log keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedPreview {
    /// Its entry in the audit log, which the acceptance names.
    pub entry: i64,
    /// When it was made, `YYYY-MM-DDTHH:MM:SSZ` in UTC.
    pub at: Option<String>,
    /// The report.
    pub preview: SwitchPreview,
    /// Its acceptance, when it has one (item 14).
    pub acceptance: Option<Acceptance>,
}

/// The acceptance of the report about one copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptSwitch {
    /// The copy the report read is about.
    pub dump: DumpId,
    /// The audit entry of the report read, so that a later one is not accepted unread.
    pub report: i64,
}

/// Why an acceptance is not recorded (item 15).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AcceptRefusal {
    /// No report was made in this library.
    #[error("no report was made before the switch")]
    NoReport,
    /// A newer report exists.
    #[error("the latest report is another one, about the copy {latest}")]
    OtherReport {
        /// The copy the latest report is about.
        latest: DumpId,
    },
    /// The report was accepted already.
    #[error("the report was accepted already")]
    AlreadyAccepted,
    /// The switch was already made.
    #[error("the switch was already made in this library")]
    AlreadySwitched,
}

/// An acceptance could not be recorded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AcceptError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] AcceptRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("the acceptance could not be recorded: {0}")]
    Unavailable(String),
}

/// The report before the switch, read back and accepted.
pub trait SwitchPreviews: Send + Sync {
    /// The latest report made in this library, with its acceptance.
    ///
    /// # Errors
    /// The storage failed, or a recorded entry is not what its kind says.
    fn latest_switch_preview(&self) -> Result<Option<RecordedPreview>, SwitchReportError>;

    /// Records that `actor` accepted the report `accepted` names, waiting for the writer.
    ///
    /// # Errors
    /// [`AcceptError`] when it is refused or storage fails.
    fn accept_switch(&self, actor: StaffId, accepted: AcceptSwitch) -> Result<(), AcceptError>;
}

#[cfg(test)]
mod tests;
