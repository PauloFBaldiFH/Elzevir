// SPDX-License-Identifier: GPL-3.0-or-later
//! Running a block report (docs/specs/operations/reports.md, "Report run"; ADR 0027,
//! decision 1). The store implements it, with [`super::compiler`] for the statements.

use std::time::Duration;

use super::behind::Key;
use super::compiler::{CompileError, Filled};
use super::definition::{Checked, Show};
use super::studio::Cell;

/// How long a run may read before it is interrupted. The measurements of phase R0 put every
/// report but the history of all loans of a very large library well under it.
pub const DEADLINE: Duration = Duration::from_secs(5);

/// How long the whole of a report may be read for a file.
pub const EXPORT_DEADLINE: Duration = Duration::from_mins(1);

/// Lines of one page at most, whatever is asked.
pub const MAX_PAGE: u64 = 200;

/// Which page of which report.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// The report, with its answers.
    pub filled: Filled<'a>,
    /// Lines before the page.
    pub skip: u64,
    /// Lines of the page, up to [`MAX_PAGE`].
    pub most: u64,
}

/// The values a report has columns for, as they are shown, with nothing for the rows that have
/// none. Empty when it has no field across.
pub type Heads = Vec<Option<Cell>>;

/// What the whole of a report is made of, as it is read.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Its columns: given once, before any line.
    Heads(Heads),
    /// A line, with a cell for each column.
    Line(Vec<Option<Cell>>),
}

/// What each column of a report comes to, with nothing for one that has no total.
pub type Totals = Vec<Option<Cell>>;

/// What a whole report gives besides its lines.
#[derive(Debug, Clone, PartialEq)]
pub struct Visited {
    /// What the columns come to, when the report has totals and every line was taken.
    pub totals: Option<Totals>,
    /// The names of the personal fields of a patron it read.
    pub personal: Vec<&'static str>,
}

/// A page of a report and the number of lines of the whole, read at the same instant.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportPage {
    /// The values that are columns of a summary, after its groups and measures.
    pub heads: Heads,
    /// Each line with a cell for each column, or for each group and measure, and then for
    /// each measure of each value across.
    pub lines: Vec<Vec<Option<Cell>>>,
    /// Lines of the report in all.
    pub total: u64,
    /// Over all of them, when the report has a line of totals.
    pub totals: Option<Totals>,
    /// The first lines of the report, for its chart, whatever the page. Empty when it has none.
    pub drawn: Vec<Vec<Option<Cell>>>,
    /// What tells the lines and the values across from one another.
    pub keys: Keys,
    /// The names of the branches it read, those granted to the account, when it reads only
    /// what belongs to them.
    pub branches: Option<Vec<String>>,
    /// The names of the personal fields of a patron it read.
    pub personal: Vec<&'static str>,
}

/// The values of a page of a summary as they are stored: two of them can have one name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keys {
    /// Of the groups of each line.
    pub lines: Vec<Key>,
    /// Of the field across, for each of its columns.
    pub heads: Key,
}

/// The numbers of the records a report lists, to be sent to a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The first of them, in the order of the report.
    pub numbers: Vec<i64>,
    /// How many the report lists.
    pub total: u64,
    /// The names of the personal fields of a patron its filter or its order read.
    pub personal: Vec<&'static str>,
}

/// Why there is no page.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    /// The account is disabled, or may not open the Report Studio.
    #[error("the account may not open the Report Studio")]
    NotAllowed,
    /// The answers do not fit the questions, or a field is not for this account.
    #[error(transparent)]
    Refused(#[from] CompileError),
    /// It read for longer than it may.
    #[error("the report took more than {} seconds", limit.as_secs())]
    TooSlow {
        /// How long it could take.
        limit: Duration,
        /// What would make it read less.
        advice: Narrow,
    },
    /// The field across has more values than there can be columns.
    #[error("the field across has more than {most} values")]
    TooWide {
        /// How many it can have in this report.
        most: usize,
    },
    /// The database did not answer.
    #[error("the report could not be read: {0}")]
    Unavailable(String),
}

/// What the author of a slow report can do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Narrow {
    /// It has no filter, so it reads every row there is: give it one.
    AddFilter,
    /// Its filter lets too much in: ask for fewer rows, as a shorter period or one branch.
    TightenFilter,
}

/// Lines the chart of a report draws at most, none when it has no chart.
#[must_use]
pub fn drawn(report: &Checked) -> u64 {
    match &report.definition().show {
        Show::Summary(summary) => summary.chart.map_or(0, |chart| chart.draw.most()),
        Show::Rows(_) => 0,
    }
}

impl Narrow {
    /// The advice for this report.
    #[must_use]
    pub const fn of(report: &Checked) -> Self {
        match report.definition().filter {
            None => Self::AddFilter,
            Some(_) => Self::TightenFilter,
        }
    }
}
