// SPDX-License-Identifier: GPL-3.0-or-later
//! Results that are kept (docs/specs/operations/reports.md, "Kept results"): the whole of a
//! run, set down with its answers, which opens again without a new run until its validity ends
//! or a patron in it leaves.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::ReportError;
use super::address::ByAddress;
use super::compiler::{CompileError, Filled};
use super::run::{Heads, RunError, Totals};
use super::schedule::ScheduleId;
use super::studio::{Cell, PreviewError};
use crate::staff::StaffId;

/// The most lines a kept result has.
pub const MOST_LINES: usize = 10_000;
/// The most bytes of text in its cells.
pub const MOST_BYTES: usize = 4 * 1024 * 1024;
/// The most patrons whose personal fields it read.
pub const MOST_PATRONS: usize = 100_000;
/// The most results kept of one report.
pub const MOST_KEPT: usize = 100;

/// The number of a kept result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResultId(pub i64);

/// Whose personal fields a run read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Patrons {
    /// Those a line is of, except who was anonymized already.
    pub named: BTreeSet<PatronId>,
    /// Who was on file, when it also read of patrons no line can name: the next to leave may be
    /// among them.
    pub anyone: Option<OnFile>,
}

/// The patrons on file with their data at some instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnFile {
    /// The number of the last one registered.
    pub last: i64,
    /// How many there were.
    pub patrons: i64,
}

/// The whole of a report, read at one instant to be kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Whole {
    /// The values that are columns of it.
    pub heads: Heads,
    /// Every line.
    pub lines: Vec<Vec<Option<Cell>>>,
    /// What the columns come to, when the report has totals.
    pub totals: Option<Totals>,
    /// The branches granted to the account, when they decided what was read.
    pub branches: Option<Vec<(BranchId, String)>>,
    /// The funds the account may use, when they decided what was read.
    pub funds: Option<Vec<FundId>>,
    /// The names of the personal fields it read.
    pub personal: Vec<String>,
    /// Whose they are.
    pub patrons: Patrons,
}

// Its only parts without a total equality are the numbers of its cells, and the database gives
// no value where a number would not be one.
impl Eq for Whole {}

/// What was answered to the questions of a report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    /// Each question with its answers, in the words the page had.
    pub shown: Vec<(String, Vec<String>)>,
    /// The fields of the form, to ask for the same again.
    pub typed: Vec<(String, String)>,
}

/// A result to keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keep {
    /// The report.
    pub report_id: i64,
    /// The revision that ran.
    pub revision: i64,
    /// Its title then.
    pub name: String,
    /// Its definition then, which says what each column is.
    pub body: String,
    /// The day of the library it ran.
    pub ran_on: Date,
    /// What was answered.
    pub answered: Answered,
    /// What it gave.
    pub whole: Whole,
    /// What asked for it.
    pub origin: Origin,
}

/// What a result was kept for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A person kept it, on its page.
    Person,
    /// It answered at the address of the report.
    Address(ByAddress),
    /// The report ran on this schedule.
    Schedule(ScheduleId),
}

/// What a result in the list was kept for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptFrom {
    /// A person kept it, on its page.
    Person,
    /// It answered at the address of the report.
    Address,
    /// The report ran on the schedule of this name.
    Schedule(String),
}

/// A kept result in the list of its report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptResult {
    /// Its number.
    pub id: ResultId,
    /// The revision of the report that ran.
    pub revision: i64,
    /// The day of the library it ran.
    pub ran_on: Date,
    /// When it ran, in UTC.
    pub ran_at: String,
    /// The login of who ran it, if the account is still there.
    pub ran_by: Option<String>,
    /// How many lines it has, for an account it opens for.
    pub lines: Option<u64>,
    /// Whether it read a personal field of a patron.
    pub personal: bool,
    /// The first day it is no longer kept, when there is one.
    pub until: Option<Date>,
    /// What it was kept for.
    pub from: KeptFrom,
    /// Whether it was emptied when a patron in it was anonymized.
    pub emptied: bool,
}

/// One page of a kept result.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptPage {
    /// The title of the report now.
    pub report: String,
    /// The result.
    pub result: KeptResult,
    /// Whether this account may delete it.
    pub may_delete: bool,
    /// What it holds, unless it was emptied.
    pub content: Option<Content>,
}

/// What a kept result holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    /// The title of the report when it ran.
    pub name: String,
    /// The definition it ran with.
    pub body: String,
    /// What was answered.
    pub answered: Answered,
    /// The values that are columns of it.
    pub heads: Heads,
    /// The lines asked for.
    pub lines: Vec<Vec<Option<Cell>>>,
    /// What the columns come to.
    pub totals: Option<Totals>,
    /// The names of the branches it read, when they decided what was read.
    pub branches: Option<Vec<String>>,
    /// The names of the personal fields it read.
    pub personal: Vec<String>,
}

/// Why a result was not read to be kept.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeepError {
    /// The report did not run.
    #[error(transparent)]
    Run(#[from] RunError),
    /// It has more lines than are kept.
    #[error("the result has more than {MOST_LINES} lines")]
    Lines,
    /// Its text is longer than is kept.
    #[error("the result has more than {MOST_BYTES} bytes")]
    Bytes,
    /// It read something personal of more patrons than are noted.
    #[error("the result is of more than {MOST_PATRONS} patrons")]
    Patrons,
}

/// Why a kept result does not open for an account that runs the report.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    /// There is none with this number, or it is no longer kept.
    #[error("there is no such result")]
    Unknown,
    /// It reads something the account may not.
    #[error(transparent)]
    Refused(#[from] CompileError),
    /// It was read with these branches, which are not granted to the account.
    #[error("the result reads branches not granted to the account")]
    Branches(Vec<String>),
    /// It was read with funds the account may not use.
    #[error("the result reads funds the account may not use")]
    Funds,
    /// The database did not answer.
    #[error("the result could not be read: {0}")]
    Unavailable(String),
}

/// The results kept of the reports.
pub trait KeptReports: Send + Sync {
    /// Every line of a report and whose personal fields they show, as this operator may read
    /// it now, all of one instant.
    ///
    /// # Errors
    /// On a refusal, a result over the limits, or a storage failure.
    fn read_whole(&self, operator: StaffId, filled: Filled<'_>) -> Result<Whole, KeepError>;

    /// Keeps a result that was just read.
    ///
    /// # Errors
    /// [`PreviewError::Told`] when the report has as many as it can, and a refusal when it is
    /// gone or a patron in it was anonymized meanwhile.
    fn keep_result(&self, operator: StaffId, keep: Keep) -> Result<ResultId, PreviewError>;

    /// What is kept today of a report this operator runs, the newest first.
    ///
    /// # Errors
    /// On a storage failure.
    fn kept_results(
        &self,
        operator: StaffId,
        report_id: i64,
        today: Date,
    ) -> Result<Vec<KeptResult>, ReportError>;

    /// A kept result of a report, both by number, with up to `lines.1` lines after the first
    /// `lines.0`.
    ///
    /// # Errors
    /// When it does not open for this operator today, or on a storage failure.
    fn kept_page(
        &self,
        operator: StaffId,
        which: (i64, ResultId),
        today: Date,
        lines: (u64, u64),
    ) -> Result<KeptPage, OpenError>;

    /// Deletes a kept result.
    ///
    /// # Errors
    /// A refusal when it is gone or is not for this operator to delete.
    fn delete_result(
        &self,
        operator: StaffId,
        report_id: i64,
        result: ResultId,
    ) -> Result<(), PreviewError>;
}
