// SPDX-License-Identifier: GPL-3.0-or-later
//! The mistakes the public reports in the records of the catalog
//! (docs/specs/opac/record-reports.md).

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// Fewest characters of a report: less says nothing a cataloger can act on (item 5).
pub const MIN_REPORT: usize = 5;

/// Most characters of a report (item 5).
pub const MAX_REPORT: usize = 1_000;

/// Reports on one page of the cataloger's list (item 12).
pub const PAGE: usize = 50;

/// Most reports of one record that wait at once (item 7).
pub const MOST_OF_A_RECORD: usize = 10;

/// Most reports that wait at once without a name (item 7).
pub const MOST_UNNAMED: usize = 500;

/// Most reports of one patron that wait at once (item 7).
pub const MOST_OF_A_PATRON: usize = 20;

/// For how long a solved report is kept (item 15).
const SOLVED_FOR: SignedDuration = SignedDuration::from_hours(180 * 24);

/// Who may report a mistake: the choice `catalog.portal.record_reports` (item 1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhoReports {
    /// Nobody: the OPAC does not offer it.
    #[default]
    Nobody,
    /// Patrons signed in to their account.
    Patrons,
    /// Anyone who reads the record.
    Anyone,
}

impl WhoReports {
    /// Every value, as the choice lists them.
    pub const ALL: [Self; 3] = [Self::Nobody, Self::Patrons, Self::Anyone];

    /// The value as it is saved and posted.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nobody => "nobody",
            Self::Patrons => "patrons",
            Self::Anyone => "anyone",
        }
    }

    /// The value written as `text`.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|who| who.as_str() == text)
    }

    /// Whether the choice lets in a visitor, or a patron who is `signed_in`.
    #[must_use]
    pub const fn admits(self, signed_in: bool) -> bool {
        match self {
            Self::Nobody => false,
            Self::Patrons => signed_in,
            Self::Anyone => true,
        }
    }
}

/// The number of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ReportId(pub i64);

/// A report as the public sent it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewReport {
    /// The record.
    pub instance: InstanceId,
    /// What is wrong, checked by [`checked_report`]. Never in the audit log (item 16).
    #[serde(skip)]
    pub text: String,
    /// The patron who wants the library to know who they are. Never in the audit log.
    #[serde(skip)]
    pub patron: Option<PatronId>,
    /// Whether a patron is signed in, named or not: what the choice asks.
    #[serde(skip)]
    pub signed_in: bool,
    /// When.
    pub at: Timestamp,
}

/// A report of a staff member (item 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffReport {
    /// The record.
    pub instance: InstanceId,
    /// What is wrong, checked by [`checked_report`]. Never in the audit log (item 16).
    #[serde(skip)]
    pub text: String,
    /// Who saw it.
    pub staff: StaffId,
    /// When.
    pub at: Timestamp,
}

/// A write on the reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordReportCommand {
    /// The public reports a mistake; no staff member acts.
    Report(NewReport),
    /// A staff member reports a mistake, whatever the choice of who may report.
    ReportByStaff(StaffReport),
    /// The cataloger was told by e-mail of the reports up to this one (item 25).
    Told(ReportId),
    /// A cataloger says that a report is solved, or that it is not.
    Solve {
        /// Which.
        report: ReportId,
        /// Solved, or waiting again.
        solved: bool,
        /// When.
        at: Timestamp,
    },
    /// The switch: Koha's catalog concerns that wait (item 19).
    MigrateKoha(Vec<crate::koha_migration::KohaTicket>),
}

impl RecordReportCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Report(_) => "catalog.report_record",
            Self::ReportByStaff(_) => "catalog.staff_report_record",
            Self::Told(_) => "catalog.record_reports_told",
            Self::Solve { solved: true, .. } => "catalog.solve_record_report",
            Self::Solve { solved: false, .. } => "catalog.reopen_record_report",
            Self::MigrateKoha(_) => "catalog.migrate_koha_concerns",
        }
    }
}

/// Why a report was not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReportRefusal {
    /// The library does not take reports, or not from who sent this one.
    #[error("the library takes no such report")]
    Off,
    /// The record is gone.
    #[error("no such record")]
    NoRecord,
    /// The text has less than [`MIN_REPORT`] characters.
    #[error("the report has {written} characters, under the {MIN_REPORT} asked")]
    TooShort {
        /// Characters written.
        written: usize,
    },
    /// The text has more than [`MAX_REPORT`] characters.
    #[error("the report has {written} characters, over the {MAX_REPORT} allowed")]
    TooLong {
        /// Characters written.
        written: usize,
    },
    /// The record already has [`MOST_OF_A_RECORD`] reports waiting.
    #[error("{MOST_OF_A_RECORD} reports of the record wait already")]
    RecordFull,
    /// Too many reports wait, of this patron or without a name.
    #[error("too many reports wait already")]
    TooMany,
    /// No report has this number.
    #[error("no such report")]
    NoReport,
}

impl ReportRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Off => "opac-report-error-off",
            Self::NoRecord => "opac-report-error-record",
            Self::TooShort { .. } => "opac-report-error-short",
            Self::TooLong { .. } => "opac-report-error-long",
            Self::RecordFull => "opac-report-error-record-full",
            Self::TooMany => "opac-report-error-too-many",
            Self::NoReport => "record-reports-gone",
        }
    }
}

/// The text as it is kept: without the blanks around it and with one kind of line break.
///
/// # Errors
/// [`ReportRefusal::TooShort`] or [`ReportRefusal::TooLong`], by characters.
pub fn checked_report(text: &str) -> Result<String, ReportRefusal> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    let written = text.chars().count();
    if written < MIN_REPORT {
        return Err(ReportRefusal::TooShort { written });
    }
    if written > MAX_REPORT {
        return Err(ReportRefusal::TooLong { written });
    }
    Ok(text.to_owned())
}

/// The moment before which a report solved is forgotten at `now` (item 15).
#[must_use]
pub fn forgotten_before(now: Timestamp) -> Timestamp {
    now.checked_sub(SOLVED_FOR).unwrap_or(Timestamp::MIN)
}

/// A line of the cataloger's list. It says whether a patron gave their name, and never the
/// name: the catalog shows no patron data (item 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordReport {
    /// Its number.
    pub id: ReportId,
    /// The record it is about.
    pub instance: InstanceId,
    /// The Work of the record.
    pub work: elzevir_domain::catalog::WorkId,
    /// The title of the record.
    pub title: String,
    /// What the person wrote.
    pub text: String,
    /// The patron, when they wanted the library to know.
    pub patron: Option<PatronId>,
    /// The name of the staff member who saw it, when it was not the public.
    pub staff: Option<String>,
    /// When it was sent.
    pub at: Timestamp,
    /// When it was solved; `None` while it waits.
    pub solved: Option<Timestamp>,
}

/// A page of the cataloger's list, the oldest report first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportsPage {
    /// The lines.
    pub reports: Vec<RecordReport>,
    /// How many there are in all.
    pub total: u64,
    /// The page shown, from 1.
    pub page: usize,
}

/// Titles in the message to the cataloger; the rest are counted (item 25).
pub const MOST_TOLD: usize = 20;

/// The reports the cataloger was not told of yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Untold {
    /// How many.
    pub count: u64,
    /// The titles of the first [`MOST_TOLD`] records, each once.
    pub titles: Vec<String>,
    /// The last of them, for [`RecordReportCommand::Told`].
    pub last: ReportId,
}

/// Why the reports were not read or written.
#[derive(Debug, thiserror::Error)]
pub enum RecordReportError {
    /// A rule refused it.
    #[error(transparent)]
    Refused(#[from] ReportRefusal),
    /// The staff account may not do it.
    #[error("the staff account may not do this")]
    NotPermitted,
    /// Too many writes wait; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("record reports unavailable: {0}")]
    Unavailable(String),
}

/// The reports, as the OPAC and the cataloger's list use them.
pub trait RecordReports: Send + Sync {
    /// Who may report now.
    ///
    /// # Errors
    /// When storage fails.
    fn who_reports(&self) -> Result<WhoReports, RecordReportError>;

    /// Saves a report of the public. The same text on the same record, while it waits,
    /// is kept once (item 8).
    ///
    /// # Errors
    /// A [`ReportRefusal`], or when storage fails.
    fn report(&self, report: NewReport) -> Result<(), RecordReportError>;

    /// Saves a report of a staff member (item 22).
    ///
    /// # Errors
    /// A [`ReportRefusal`], or when storage fails.
    fn report_by_staff(&self, report: StaffReport) -> Result<(), RecordReportError>;

    /// A page of the cataloger's list: the reports that wait or, with `all`, every one kept.
    ///
    /// # Errors
    /// When storage fails.
    fn reports(&self, all: bool, page: usize) -> Result<ReportsPage, RecordReportError>;

    /// How many reports wait.
    ///
    /// # Errors
    /// When storage fails.
    fn waiting_reports(&self) -> Result<u64, RecordReportError>;

    /// Marks a report as solved, or as waiting again.
    ///
    /// # Errors
    /// A [`ReportRefusal`], or when storage fails.
    fn solve_report(
        &self,
        actor: StaffId,
        report: ReportId,
        solved: bool,
        at: Timestamp,
    ) -> Result<(), RecordReportError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_kept_without_blanks_around_it_and_counts_characters() {
        assert_eq!(
            checked_report("  O autor é outro.\r\nVeja a capa. \n"),
            Ok("O autor é outro.\nVeja a capa.".to_owned())
        );
        assert_eq!(
            checked_report(" não \n"),
            Err(ReportRefusal::TooShort { written: 3 })
        );
        let most = "ã".repeat(MAX_REPORT);
        assert_eq!(checked_report(&most), Ok(most.clone()));
        assert_eq!(
            checked_report(&(most + "ã")),
            Err(ReportRefusal::TooLong {
                written: MAX_REPORT + 1
            })
        );
    }

    #[test]
    fn the_choice_says_who_is_let_in() {
        let admitted = WhoReports::ALL.map(|who| (who.admits(false), who.admits(true)));
        assert_eq!(admitted, [(false, false), (false, true), (true, true)]);
        for who in WhoReports::ALL {
            assert_eq!(WhoReports::from_text(who.as_str()), Some(who));
        }
        assert_eq!(WhoReports::from_text("everyone"), None);
    }

    #[test]
    fn the_audit_log_never_has_the_text_nor_the_patron() {
        let command = RecordReportCommand::Report(NewReport {
            instance: InstanceId(7),
            text: "O autor é outro.".to_owned(),
            patron: Some(PatronId(3)),
            signed_in: true,
            at: Timestamp::UNIX_EPOCH,
        });
        assert_eq!(
            serde_json::to_string(&command).unwrap(),
            r#"{"Report":{"instance":7,"at":"1970-01-01T00:00:00Z"}}"#
        );
    }
}
