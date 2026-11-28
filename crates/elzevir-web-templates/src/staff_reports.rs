// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports screen (docs/specs/operacao/relatorios.md, items 10 to 13).

use askama::Template;

use crate::I18n;

/// The reports page.
#[derive(Template)]
#[template(path = "staff_reports.html")]
pub struct StaffReports<'a> {
    /// Show the inventory authoring entry point.
    pub studio: bool,
    /// Interface texts.
    pub t: &'a I18n,
    /// The report asked for: `circulacao`, `acervo` or `leitores`; empty for none.
    pub report: &'a str,
    /// The first day of the period, as typed.
    pub from: &'a str,
    /// The last day of the period, as typed.
    pub to: &'a str,
    /// The day the active patrons are counted from, as typed.
    pub since: &'a str,
    /// Message key of why the report was refused.
    pub refused: Option<&'static str>,
    /// The report read, when one was.
    pub table: Option<ReportTable>,
    /// The same report as CSV.
    pub csv_url: Option<String>,
}

/// A report as a table: its headers and rows, each cell already written out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportTable {
    /// The column headers.
    pub headers: Vec<String>,
    /// The rows, the last one the totals.
    pub rows: Vec<Vec<String>>,
}

/// Staff inventory report designer.
#[derive(Template)]
#[template(path = "report_studio.html")]
pub struct ReportStudio<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Current authorization for SQL input.
    pub can_sql: bool,
    /// Current authorization for preview downloads.
    pub can_export: bool,
    /// Serialization of the edited blocks.
    pub definition: &'a str,
    /// SQL draft, including unsupported expressions.
    pub sql: &'a str,
    /// Integer run parameter.
    pub value: i64,
    /// Mode of this run.
    pub mode: &'a str,
    /// Safe diagnostic message key.
    pub message: Option<&'static str>,
    /// Generated query of the successful block run.
    pub generated: Option<&'a str>,
    /// Rendered preview, preserving SQL NULL as a separate value.
    pub result: Option<StudioResult>,
}

/// Bounded preview and its source coverage.
pub struct StudioResult {
    /// SQL result columns.
    pub columns: Vec<String>,
    /// Rows, with missing cells for SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Item count in source projection.
    pub sampled: usize,
    /// Source exceeds projection.
    pub partial_source: bool,
    /// More result rows were available.
    pub partial_result: bool,
}
