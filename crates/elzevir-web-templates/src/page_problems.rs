// SPDX-License-Identifier: GPL-3.0-or-later
//! The problems the public reports in the pages of the OPAC
//! (docs/specs/opac/page-problems.md).

use askama::Template;

use crate::{I18n, OpacReportStep};

/// `GET /problema`.
#[derive(Template)]
#[template(path = "opac_page_problem.html")]
pub struct OpacPageProblem<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page with the problem, when the browser said it.
    pub page: Option<&'a str>,
    /// What the page shows.
    pub step: OpacReportStep,
}

/// A problem on the list. It has no patron data (item 11).
pub struct PageProblemRow {
    /// Its number.
    pub id: i64,
    /// The page, when the browser said it.
    pub page: Option<String>,
    /// What the person wrote.
    pub text: String,
    /// The day it was sent.
    pub sent: String,
    /// Whether a patron wanted the library to know who they are.
    pub named: bool,
    /// Their record, for whoever may open it.
    pub patron_url: Option<String>,
    /// The day it was solved.
    pub solved: Option<String>,
    /// Whether the focus starts on its button.
    pub focused: bool,
}

/// `GET /equipe/portal/problemas`.
#[derive(Template)]
#[template(path = "staff_page_problems.html")]
pub struct StaffPageProblems<'a> {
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
    /// The page's problems.
    pub rows: Vec<PageProblemRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
    /// What the last button did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}

impl StaffPageProblems<'_> {
    /// The button's name for a screen reader, which says of which page.
    fn button_label(&self, row: &PageProblemRow) -> String {
        let key = if row.solved.is_some() {
            "page-problems-reopen-of"
        } else {
            "page-problems-solve-of"
        };
        match &row.page {
            Some(page) => self.t.get_with(key, "page", page),
            None => self
                .t
                .get_with(key, "page", &self.t.get("page-problems-unknown")),
        }
    }
}
