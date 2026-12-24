// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports an operator writes in SQL over the relations of the report model
//! (docs/specs/operations/reports.md, "Relations for SQL"; ADR 0035).
//!
//! The store prepares and runs the statement, over a copy of what it reads. Its text is never
//! analyzed to decide what the account may see: here it is only looked at to tell which kind
//! of report it is, and to keep the clock of the computer out of it.

mod query;

use std::time::Duration;

use elzevir_domain::acquisitions::totals::FundValues;
use jiff::civil::Date;

use super::catalog::{INTEGER_AGGREGATES, InventorySource};
use super::compiler::{CompileError, Given};
use super::model::EntityId;
use super::studio::Cell;
pub use query::{BadQuestion, Listed, Query, Question, ReadError, Takes, VALUE, lists};

/// Bytes a statement can have.
pub const MAX_STATEMENT: usize = 4096;

/// Columns an answer can have.
pub const MAX_COLUMNS: u8 = 32;

/// Bytes the relations copied for one run can take.
pub const MAX_COPY: u64 = 512 * 1024 * 1024;

/// Bytes one text can have, in the answer or on the way to it.
pub const MAX_VALUE: u32 = 256 * 1024;

/// Bytes the texts of one page can have together.
pub const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;

/// The parameter that holds the day of the library.
pub const TODAY: &str = ":today";

/// The functions of one value or of a row a statement can call. Those that add up a group are
/// here too, but for the ones version 1 had already.
const FUNCTIONS: [&str; 25] = [
    "total",
    "group_concat",
    "coalesce",
    "ifnull",
    "nullif",
    "iif",
    "abs",
    "round",
    "length",
    "lower",
    "upper",
    "trim",
    "ltrim",
    "rtrim",
    "substr",
    "instr",
    "replace",
    "like",
    "date",
    "strftime",
    "julianday",
    "folded",
    "filed",
    "shelf",
    "substring",
];

/// Whether a statement can call this function.
#[must_use]
pub fn is_function(name: &str) -> bool {
    (INTEGER_AGGREGATES.iter().chain(&FUNCTIONS)).any(|known| name.eq_ignore_ascii_case(known))
}

/// A query with what was answered to it.
#[derive(Debug, Clone, Copy)]
pub struct Filled<'a> {
    /// What the operator wrote.
    pub query: &'a Query,
    /// The answers to each question, in their order.
    pub answers: &'a [Vec<Given>],
    /// The day of the library.
    pub today: Date,
    /// How the library sums its funds.
    pub funds: FundValues,
}

/// Which page of which query.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// The query.
    pub filled: Filled<'a>,
    /// Lines before the page.
    pub skip: u64,
    /// Lines of the page, up to [`super::run::MAX_PAGE`].
    pub most: u64,
}

/// A page of the answer and the number of lines of the whole, of one run.
#[derive(Debug, Clone, PartialEq)]
pub struct SqlPage {
    /// The name the statement gives each column.
    pub headings: Vec<String>,
    /// Each line with a cell for each column.
    pub lines: Vec<Vec<Option<Cell>>>,
    /// Lines of the answer in all.
    pub total: u64,
    /// The names of the branches it read, those granted to the account, when it reads what
    /// belongs to them.
    pub branches: Option<Vec<String>>,
    /// The names of the personal fields of a patron it read.
    pub personal: Vec<&'static str>,
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SqlError {
    /// The account is disabled, or may not write reports in SQL.
    #[error("the account may not run reports written in SQL")]
    NotAllowed,
    /// It names a field or a relation that is not for this account.
    #[error(transparent)]
    Refused(#[from] CompileError),
    /// The text cannot run.
    #[error("the statement is refused: {0:?}")]
    Wrong(Flaw),
    /// It took longer than it may.
    #[error("the statement took more than {} seconds", limit.as_secs())]
    TooSlow {
        /// How long it could take.
        limit: Duration,
        /// The relations still to be copied, or none when it was the statement that ran.
        copying: Vec<EntityId>,
    },
    /// What it reads does not fit in the copy.
    #[error("the statement reads more than it may of {0:?}")]
    TooLarge(Vec<EntityId>),
    /// The database did not answer.
    #[error("the report could not be read: {0}")]
    Unavailable(String),
}

/// What is wrong with a statement, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flaw {
    /// What is wrong.
    pub what: Wrong,
    /// The byte of the text it starts at, when it is known.
    pub at: Option<usize>,
}

/// What is wrong with a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// It is over [`MAX_STATEMENT`].
    Long,
    /// It is not one statement that reads.
    NotOneRead,
    /// No relation has this name.
    Relation(String),
    /// No column has this name.
    Column(String),
    /// Several relations have a column of this name.
    Ambiguous(String),
    /// It calls this function, which is not one of those it can.
    Function(String),
    /// It asks for this parameter, which is neither [`TODAY`] nor a question of one answer.
    Parameter(String),
    /// It does not use the answer to this question.
    Unused(String),
    /// It reads the clock of the computer.
    Clock,
    /// It is not SQL from this word on, or it ends too early.
    Syntax(Option<String>),
    /// It is one statement too deep, wide, or long to run.
    Complex,
    /// Its answer has what is neither a text nor a number.
    Unshowable,
    /// A text of the answer is over [`MAX_VALUE`], or those of a page over [`MAX_PAGE_BYTES`].
    Heavy,
    /// Something else, in the words of the database.
    Other(String),
}

impl From<Wrong> for SqlError {
    fn from(what: Wrong) -> Self {
        Self::Wrong(Flaw { what, at: None })
    }
}

/// Whether the statement is of the first kind, which reads the first rows of one source of
/// format version 1. One with questions never is.
#[must_use]
pub fn reads_sample(statement: &str) -> bool {
    !query::has_questions(statement)
        && pieces(statement).any(
        |(_, piece)| matches!(piece, Piece::Word(word) if InventorySource::from_name(word).is_some()),
    )
}

/// Whether it names the present moment as SQLite does, which is of another time zone.
#[must_use]
pub fn reads_clock(statement: &str) -> bool {
    pieces(statement).any(
        |(_, piece)| matches!(piece, Piece::Text(text) if text.trim().eq_ignore_ascii_case("now")),
    )
}

/// The byte where the statement first has this name, for what SQLite refuses without a place.
#[must_use]
pub fn place_of(statement: &str, name: &str) -> Option<usize> {
    pieces(statement)
        .find(|(_, piece)| matches!(piece, Piece::Word(word) if word.eq_ignore_ascii_case(name)))
        .map(|(at, _)| at)
}

/// What a statement has that these questions look at.
#[derive(Debug, PartialEq, Eq)]
enum Piece<'a> {
    /// A keyword, a name, or a number.
    Word(&'a str),
    /// What is between single quotes.
    Text(&'a str),
}

/// The words and the texts with the byte each starts at, without the comments. A text left
/// open goes to the end.
fn pieces(whole: &str) -> impl Iterator<Item = (usize, Piece<'_>)> {
    let mut rest = whole;
    std::iter::from_fn(move || {
        loop {
            let at = whole.len() - rest.len();
            let first = rest.chars().next()?;
            let after = rest.split_at(first.len_utf8()).1;
            if first == '_' || first.is_alphanumeric() {
                let word = |c: char| c != '_' && !c.is_alphanumeric();
                let (word, next) = rest.split_at(rest.find(word).unwrap_or(rest.len()));
                rest = next;
                return Some((at, Piece::Word(word)));
            }
            if first == '\'' {
                let (text, next) = after.split_once('\'').unwrap_or((after, ""));
                rest = next;
                return Some((at, Piece::Text(text)));
            }
            rest = if rest.starts_with("--") {
                after.split_once('\n').map_or("", |(_, next)| next)
            } else if let Some(comment) = rest.strip_prefix("/*") {
                comment.split_once("*/").map_or("", |(_, next)| next)
            } else {
                after
            };
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_over_a_source_of_before_is_told_apart() {
        assert!(reads_sample(
            "SELECT id FROM\nINVENTORY_V1 WHERE withdrawn = 0"
        ));
        assert!(reads_sample("SELECT 1 FROM \"works_v1\""));
        for relation in [
            "SELECT id FROM item",
            "SELECT 'inventory_v1' FROM item",
            "SELECT id FROM item -- was inventory_v1",
            "SELECT id /* inventory_v1 */ FROM item",
            "SELECT id AS inventory_v10 FROM item",
            r#"{"statement":"SELECT id FROM item","questions":[{"name":"inventory_v1"}]}"#,
        ] {
            assert!(!reads_sample(relation), "{relation}");
        }
    }

    #[test]
    fn a_name_is_found_where_it_is_a_name() {
        let statement = "SELECT 'shelf' -- shelf\nFROM Shelf";
        assert_eq!(place_of(statement, "shelf"), statement.find("Shelf"));
        assert_eq!(place_of(statement, "work"), None);
    }

    #[test]
    fn the_clock_is_found_in_a_text_and_nowhere_else() {
        assert!(reads_clock("SELECT date( 'NOW' , '-1 day') FROM item"));
        assert!(!reads_clock(
            "SELECT now, 'until now' FROM item -- 'now' /* '"
        ));
        assert!(!reads_clock("SELECT 'açúcar', 'it''s' FROM item"));
    }
}
