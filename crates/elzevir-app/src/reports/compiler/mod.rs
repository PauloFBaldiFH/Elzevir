// SPDX-License-Identifier: GPL-3.0-or-later
//! A checked report as one parameterized read (docs/specs/operations/reports.md, "Report
//! query"; ADR 0027, decisions 1 and 4).
//!
//! The text of the statement comes from the report model and from the shape of the
//! definition. Everything a person wrote or answered is a bound value, so no text of theirs
//! can become part of it. It is pure: the store runs what this makes.

mod charges;
mod described;
mod field;
mod filter;
mod joins;
mod published;
mod show;
#[cfg(test)]
mod tests;
mod text;

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::catalog::{BranchId, Money};
use jiff::civil::Date;

use super::definition::{Answer, Asked, Checked, Show};
use super::model::{Entity, Exposure, Field, Scope};
use crate::staff::Permission;
pub use described::{RESOURCE, WordRule, content_of};
pub use field::names;
use joins::Builder;
pub use published::{Published, Storage, columns, key, published, rows, storage};
use show::Compiled;
pub use text::{FUNCTIONS, MAIN_CLASS, NumberRule, Rule, YEAR};

/// Columns the values of one field can make at most, all measures together.
pub const MAX_ACROSS: usize = 100;

/// The account that runs a report, as the report model sees it.
#[derive(Debug, Clone, Copy)]
pub struct Access<'a> {
    /// Branches granted to it for reports.
    pub branches: &'a [BranchId],
    /// What it is permitted.
    pub permissions: &'a BTreeSet<Permission>,
    /// Funds it may use.
    pub funds: &'a [FundId],
}

/// A report about to be read: what it asks for, filled in.
#[derive(Debug, Clone, Copy)]
pub struct Filled<'a> {
    /// The report.
    pub report: &'a Checked,
    /// One list of values for each question, in their order. A question that takes one answer
    /// has a list of one.
    pub answers: &'a [Vec<Given>],
    /// The day of the library, which its relative days count from.
    pub today: Date,
    /// How the library sums its funds.
    pub funds: FundValues,
}

/// A compiled report: the statements that read its lines and count them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    lines: Statement,
    total: Statement,
    totals: bool,
    limit: Option<u32>,
    of_branches: bool,
    of_funds: bool,
    personal: Vec<&'static str>,
    patrons: Patrons,
    across: Option<Across>,
    width: usize,
    keys: Vec<usize>,
}

/// Where the lines of a report say which patrons are behind its personal fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Patrons {
    /// How many columns after those of the report have the number of a patron, a JSON list of
    /// numbers, or nothing.
    pub columns: usize,
    /// Whether it also read something personal of patrons no line can name, as in a test on a
    /// list.
    pub anyone: bool,
}

/// The values a report has a column for, to be read before its lines are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Across {
    /// Each value and what is shown of it, in the order of the columns, and one more than
    /// `most` when there are more.
    pub heads: Statement,
    /// How many there can be.
    pub most: usize,
}

impl Query {
    /// What to read, and give to [`compile_across`], when the values of a field are columns.
    /// Without it, the lines have only the measures of the whole line.
    #[must_use]
    pub const fn across(&self) -> Option<&Across> {
        self.across.as_ref()
    }

    /// Up to `most` lines after the first `skip`, in the order of the report.
    #[must_use]
    pub fn lines(&self, skip: u64, most: u64) -> Statement {
        let left = self
            .limit
            .map_or(u64::MAX, |limit| u64::from(limit).saturating_sub(skip));
        let mut page = self.lines.clone();
        for number in [most.min(left), skip] {
            // The database counts lines in signed numbers.
            let number = i64::try_from(number).unwrap_or(i64::MAX);
            page.values.push(Bound::Integer(number));
        }
        let last = page.values.len();
        page.sql = format!("{}\nLIMIT ?{} OFFSET ?{last}", page.sql, last - 1);
        page
    }

    /// The columns of the report among those a line is read with, which come first.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.width
    }

    /// The place, from 0, of the stored value of each group in what a line is read with.
    #[must_use]
    pub fn keys(&self) -> &[usize] {
        &self.keys
    }

    /// Whether the branches granted to the account decided which rows were read.
    #[must_use]
    pub const fn of_branches(&self) -> bool {
        self.of_branches
    }

    /// Whether the funds the account may use decided which rows were read.
    #[must_use]
    pub const fn of_funds(&self) -> bool {
        self.of_funds
    }

    /// The names of the personal fields it reads, to show them or in a test.
    #[must_use]
    pub fn personal(&self) -> &[&'static str] {
        &self.personal
    }

    /// Which patrons it reads something personal of. Only [`compile_traced`] gives the columns.
    #[must_use]
    pub const fn patrons(&self) -> Patrons {
        self.patrons
    }

    /// One line: how many lines there are in all and, when the report has totals, what each
    /// column comes to, with nothing for a column that has none.
    #[must_use]
    pub const fn total(&self) -> &Statement {
        &self.total
    }

    /// Whether the report has a line of totals.
    #[must_use]
    pub const fn totals(&self) -> bool {
        self.totals
    }
}

/// A statement and the values of its numbered parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// SQL with `?1` to `?n`.
    pub sql: String,
    /// The value of each parameter, in order.
    pub values: Vec<Bound>,
}

/// A bound value, in one of the types the database stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// A number, a coded value, a yes (1) or no (0), or cents.
    Integer(i64),
    /// Text, a day as `YYYY-MM-DD`, or a list of values as JSON.
    Text(String),
}

/// One answer of the person who runs the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Given {
    /// Text.
    Text(String),
    /// A whole number or a coded value.
    Number(i64),
    /// A calendar day.
    Day(Date),
    /// An amount in cents.
    Amount(Money),
}

impl Given {
    pub(in crate::reports) const fn answer(&self) -> Answer {
        match self {
            Self::Text(_) => Answer::Text,
            Self::Number(_) => Answer::Number,
            Self::Day(_) => Answer::Day,
            Self::Amount(_) => Answer::Amount,
        }
    }

    fn bound(&self) -> Bound {
        match self {
            Self::Text(text) => Bound::Text(text.clone()),
            Self::Number(number) => Bound::Integer(*number),
            Self::Day(day) => Bound::Text(day.to_string()),
            Self::Amount(Money(cents)) => Bound::Integer(*cents),
        }
    }
}

/// Why a report cannot be read as asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompileError {
    /// Not as many answers as questions.
    #[error("the report asks {asked} questions and got {given} answers")]
    Answers {
        /// Questions of the report.
        asked: usize,
        /// Answers received.
        given: usize,
    },
    /// An answer of another type, or several where one is asked.
    #[error("the answer to {0} does not fit it")]
    WrongAnswer(String),
    /// A field the account may not see.
    #[error("the field {field} needs the permission {}", permission.as_str())]
    Forbidden {
        /// The Fluent message with the name of the field.
        field: &'static str,
        /// What the account lacks.
        permission: Permission,
    },
    /// An entity whose rows the account may not read. Another permission can open it too.
    #[error("the rows of {entity} need the permission {}", permission.as_str())]
    Closed {
        /// The Fluent message with the name of the entity.
        entity: &'static str,
        /// What the account lacks.
        permission: Permission,
    },
}

/// The query of a report.
///
/// # Errors
/// Returns why this account cannot read the report with these answers.
pub fn compile(filled: Filled<'_>, access: Access<'_>) -> Result<Query, CompileError> {
    compile_under(filled, access, DECLARED, &[], false)
}

/// As [`compile_across`], with the patrons of each line in columns of their own after the
/// others ([`Query::patrons`]): for a result that is kept, which goes when one of them does.
///
/// # Errors
/// As [`compile`].
pub fn compile_traced(
    filled: Filled<'_>,
    access: Access<'_>,
    heads: &[Option<Bound>],
) -> Result<Query, CompileError> {
    compile_under(filled, access, DECLARED, heads, true)
}

/// The query of a report with a column for each of these values, which [`Query::across`] reads.
/// They come after the groups and the measures of the whole line, each with every measure.
///
/// # Errors
/// As [`compile`].
pub fn compile_across(
    filled: Filled<'_>,
    access: Access<'_>,
    heads: &[Option<Bound>],
) -> Result<Query, CompileError> {
    compile_under(filled, access, DECLARED, heads, false)
}

/// Whether an account may read this report, whatever its answers: each entity and each field
/// of it, shown or only in a test.
///
/// # Errors
/// Returns what the account lacks.
pub fn may_read(
    report: &Checked,
    access: Access<'_>,
    funds: FundValues,
) -> Result<(), CompileError> {
    let answers = any_answers(report);
    let filled = Filled {
        report,
        answers: &answers,
        today: Date::default(),
        funds,
    };
    compile(filled, access).map(|_| ())
}

/// An answer of the right kind to each question, to look at a report without running it.
pub(super) fn any_answers(report: &Checked) -> Vec<Vec<Given>> {
    let any = |(_, asked): (_, Asked)| {
        vec![match asked.answer {
            Answer::Text => Given::Text(String::new()),
            Answer::Number => Given::Number(0),
            Answer::Day => Given::Day(Date::default()),
            Answer::Amount => Given::Amount(Money(0)),
        }]
    };
    report.questions().map(any).collect()
}

/// Where the compiler learns what an account may read. Always the model for a block report,
/// except in the tests of an entity with a scope that no entity of the model has yet; the
/// relations of SQL open a patron without its personal columns.
#[derive(Clone, Copy)]
struct Rules {
    scope: fn(&'static Entity) -> Scope,
    exposure: fn(&'static Field) -> Exposure,
    /// What an account needs to read any row, as [`Entity::needs`] has it.
    needs: fn(&'static Entity) -> &'static [Permission],
}

const DECLARED: Rules = Rules {
    scope: |entity| entity.scope,
    exposure: |field| field.exposure,
    needs: |entity| entity.needs,
};

fn compile_under(
    filled: Filled<'_>,
    access: Access<'_>,
    rules: Rules,
    heads: &[Option<Bound>],
    traces: bool,
) -> Result<Query, CompileError> {
    fit(filled.report, filled.answers)?;
    let definition = filled.report.definition();
    let builder = || Builder::new(filled, access, rules);
    let limit = definition.limit.map(std::num::NonZeroU32::get);
    let totals = match &definition.show {
        Show::Rows(rows) => !rows.totals.is_empty(),
        // Without groups, its one line is the total.
        Show::Summary(summary) => summary.totals && !summary.groups.is_empty(),
    };
    let mut whole = builder();
    whole.traces = traces;
    let Compiled {
        lines,
        of_branches,
        of_funds,
        personal,
        patrons,
        width,
        keys,
    } = whole.lines(definition, heads)?;
    Ok(Query {
        lines,
        of_branches,
        of_funds,
        personal,
        patrons,
        width,
        keys,
        total: if totals {
            builder().totals(definition, limit, heads)?
        } else {
            builder().total(definition, limit)?
        },
        totals,
        limit,
        across: builder().across(definition)?,
    })
}

fn fit(report: &Checked, answers: &[Vec<Given>]) -> Result<(), CompileError> {
    let asked = report.questions().count();
    if asked != answers.len() {
        return Err(CompileError::Answers {
            asked,
            given: answers.len(),
        });
    }
    for ((question, asked), given) in report.questions().zip(answers) {
        let Asked {
            answer, several, ..
        } = asked;
        if (!several && given.len() != 1) || given.iter().any(|one| one.answer() != answer) {
            return Err(CompileError::WrongAnswer(question.name.clone()));
        }
    }
    Ok(())
}
