// SPDX-License-Identifier: GPL-3.0-or-later
//! A checked report as one parameterized read (docs/specs/operations/reports.md, "Report
//! query"; ADR 0027, decisions 1 and 4).
//!
//! The text of the statement comes from the report model and from the shape of the
//! definition. Everything a person wrote or answered is a bound value, so no text of theirs
//! can become part of it. It is pure: the store runs what this makes.

mod field;
mod filter;
mod joins;
#[cfg(test)]
mod tests;

use elzevir_domain::catalog::Money;
use jiff::civil::Date;

use super::definition::{Answer, Asked, Checked, Show};
use joins::Builder;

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
    const fn answer(&self) -> Answer {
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
    /// A summary, which the compiler does not read yet.
    #[error("summaries are not compiled yet")]
    Summary,
}

/// The rows of a report, given the answers to its questions in their order. A question that
/// takes one answer has a list of one.
///
/// # Errors
/// Returns why the report cannot be read with these answers.
pub fn compile(report: &Checked, answers: &[Vec<Given>]) -> Result<Statement, CompileError> {
    fit(report, answers)?;
    let definition = report.definition();
    let Show::Rows(rows) = &definition.show else {
        return Err(CompileError::Summary);
    };
    let entity = definition.entity.entity();
    let mut query = Builder::new(definition, answers);
    let mut from = query.from(definition.entity);
    let columns: Vec<_> = rows
        .columns
        .iter()
        .map(|column| query.field(&mut from, &column.field).shown())
        .collect();
    let filter = definition
        .filter
        .as_ref()
        .map(|filter| query.filter(&mut from, filter));
    let key: Vec<_> = entity
        .key
        .iter()
        .map(|column| format!("{}.{column}", from.alias()))
        .collect();
    let mut sql = format!("SELECT {}\nFROM {}", columns.join(", "), from.sql());
    if let Some(filter) = filter {
        sql.push_str("\nWHERE ");
        sql.push_str(&filter);
    }
    sql.push_str("\nORDER BY ");
    sql.push_str(&key.join(", "));
    Ok(Statement {
        sql,
        values: query.into_values(),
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
    for ((question, Asked { answer, several }), given) in report.questions().zip(answers) {
        if (!several && given.len() != 1) || given.iter().any(|one| one.answer() != answer) {
            return Err(CompileError::WrongAnswer(question.name.clone()));
        }
    }
    Ok(())
}
