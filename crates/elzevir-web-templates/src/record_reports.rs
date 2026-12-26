// SPDX-License-Identifier: GPL-3.0-or-later
//! The mistakes the public reports in the records (docs/specs/opac/record-reports.md).

use askama::Template;

use crate::I18n;

/// `GET /record/{id}/report`.
#[derive(Template)]
#[template(path = "opac_report.html")]
pub struct OpacReport<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Instance.
    pub record: i64,
    /// Its title.
    pub title: String,
    /// What the page shows.
    pub step: OpacReportStep,
}

/// The form, or the thanks for a report sent.
pub enum OpacReportStep {
    /// The form.
    Form {
        /// Anti-forgery token of the form.
        csrf: String,
        /// What was typed.
        text: String,
        /// Fewest characters.
        least: usize,
        /// Most characters.
        most: usize,
        /// Whether a patron is signed in, who may say so to the library.
        signed_in: bool,
        /// Whether they ticked it.
        named: bool,
        /// Why it was not sent.
        error: Option<String>,
    },
    /// The report was sent.
    Sent,
}

/// A report on the cataloger's list. It has no patron data (item 13).
pub struct RecordReportRow {
    /// Its number.
    pub id: i64,
    /// The title of the record.
    pub title: String,
    /// The address that opens the record in the catalog.
    pub href: Option<String>,
    /// What the person wrote.
    pub text: String,
    /// The day it was sent.
    pub sent: String,
    /// Whether a patron wanted the library to know who they are.
    pub named: bool,
    /// The staff member who saw it, when it was not the public.
    pub staff: Option<String>,
    /// Their record, for whoever may open it.
    pub patron_url: Option<String>,
    /// The day it was solved.
    pub solved: Option<String>,
    /// Whether the focus starts on its button.
    pub focused: bool,
}

/// `GET /equipe/acervo/erros-apontados`.
#[derive(Template)]
#[template(path = "staff_record_reports.html")]
pub struct StaffRecordReports<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the list.
    pub path: &'static str,
    /// Whether nobody may report now.
    pub off: bool,
    /// The address of the choice, for whoever may change it.
    pub choice_url: Option<String>,
    /// Whether the solved ones show too.
    pub all: bool,
    /// The page shown, from 1.
    pub page: usize,
    /// How many there are, in words.
    pub total: String,
    /// The page's reports.
    pub rows: Vec<RecordReportRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
    /// What the last button did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}

impl StaffRecordReports<'_> {
    /// The button's name for a screen reader, which says of which title.
    fn button_label(&self, row: &RecordReportRow) -> String {
        let key = if row.solved.is_some() {
            "record-reports-reopen-of"
        } else {
            "record-reports-solve-of"
        };
        self.t.get_with(key, "title", &row.title)
    }
}

/// `GET /equipe/acervo/instancia/{id}/apontar-erro`: a mistake a staff member saw.
#[derive(Template)]
#[template(path = "staff_report.html")]
pub struct StaffReportPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub path: String,
    /// The title of the record.
    pub title: &'a str,
    /// The address of the record in the catalog.
    pub back: &'a str,
    /// What was typed.
    pub text: &'a str,
    /// Fewest characters.
    pub least: usize,
    /// Most characters.
    pub most: usize,
    /// Whether the report was just sent.
    pub sent: bool,
    /// Why it was not sent.
    pub error: Option<String>,
}

/// Who may report a mistake in a record or a problem in a page, a form on the page of what
/// the public sees (item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhoReportsView {
    /// The address of the form.
    pub path: &'static str,
    /// Where it is on the page.
    pub anchor: &'static str,
    /// The Fluent key of its title.
    pub title: &'static str,
    /// The Fluent key of the question.
    pub question: &'static str,
    /// The version of the catalog settings the form edits.
    pub row_version: i64,
    /// The value, the text and whether it is the one in force, of each option.
    pub options: Vec<(&'static str, String, bool)>,
    /// How many reports wait, in words.
    pub waiting: String,
    /// The last change, which can be undone.
    pub last: Option<String>,
}
