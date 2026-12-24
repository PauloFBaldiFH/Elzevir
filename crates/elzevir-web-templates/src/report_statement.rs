// SPDX-License-Identifier: GPL-3.0-or-later
//! The page where a report is written in SQL (docs/specs/operations/reports.md, "Relations for
//! SQL").

use askama::Template;

use crate::{ChartShape, I18n, ReportRunLines};

/// A statement to write, run, and save.
#[derive(Template)]
#[template(path = "report_statement.html")]
pub struct ReportStatement<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session token of the form.
    pub csrf: &'a str,
    /// Where the form goes: the address of the page itself.
    pub action: &'a str,
    /// The report in the library, once it was saved.
    pub id: Option<i64>,
    /// Its latest revision when the page was opened, 0 for a new report.
    pub revision: i64,
    /// Its title.
    pub name: &'a str,
    /// The text of the statement.
    pub statement: &'a str,
    /// Characters it can have.
    pub limit: usize,
    /// Says that the statement comes from an earlier revision.
    pub source: Option<String>,
    /// Says what it is a copy of.
    pub copied: Option<String>,
    /// Whether it is not that of the library, so leaving would lose something.
    pub unsaved: bool,
    /// Says that it was just saved.
    pub saved: Option<String>,
    /// Why it did not run, or was not saved.
    pub refusal: Option<&'a str>,
    /// Where in the statement the reason is: the place of the caret, and its words.
    pub at: Option<(usize, String)>,
    /// The revision that was saved in between, to look at or to save over.
    pub newer: Option<i64>,
    /// The answer, when it ran.
    pub result: Option<ReportRunLines>,
    /// What it can read.
    pub relations: Vec<SqlRelation>,
}

/// A relation a statement can read.
pub struct SqlRelation {
    /// How a statement names it.
    pub name: &'static str,
    /// What it is, in the language of the interface.
    pub label: String,
    /// Its columns.
    pub columns: Vec<SqlColumn>,
}

/// A column of a relation.
pub struct SqlColumn {
    /// How a statement names it.
    pub name: &'static str,
    /// What it is, in the language of the interface.
    pub label: String,
    /// The relation its value is the identifier of a row of.
    pub leads_to: Option<&'static str>,
}
