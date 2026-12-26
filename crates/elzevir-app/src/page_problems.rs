// SPDX-License-Identifier: GPL-3.0-or-later
//! The problems the public reports in the pages of the OPAC
//! (docs/specs/opac/page-problems.md). Who may report, the text and its limits are the same
//! as those of a mistake in a record ([`crate::record_reports`]).

use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::record_reports::{RecordReportError, ReportId, WhoReports};
use crate::staff::StaffId;

/// Most characters of a page's address (item 5).
const MAX_PAGE: usize = 300;

/// Most problems of one page, or of no known page, that wait at once (item 7).
pub const MOST_OF_A_PAGE: usize = 10;

/// The address of a page of the OPAC, without the site (item 5).
///
/// It never has the part after `?`, where links sent by e-mail carry their keys, except on
/// the search, whose words say what the person was looking at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicPage(String);

impl PublicPage {
    /// The page at `address`, a path with or without its query; `None` when it is not one
    /// of the OPAC.
    #[must_use]
    pub fn new(address: &str) -> Option<Self> {
        let address = address.split('#').next()?;
        let path = address.split('?').next()?;
        let staff = path == "/equipe" || path.starts_with("/equipe/");
        let site = path.starts_with('/') && !path.starts_with("//") && !path.contains('\\');
        if !site || staff || address.chars().any(char::is_control) {
            return None;
        }
        let kept = if path == "/search" { address } else { path };
        // A search too long to keep is still a search.
        let kept = if kept.chars().count() > MAX_PAGE {
            path
        } else {
            kept
        };
        (kept.chars().count() <= MAX_PAGE).then(|| Self(kept.to_owned()))
    }

    /// The address, which starts with `/`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A problem as the public sent it. The audit log has only the moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewProblem {
    /// The page, when the browser said it.
    #[serde(skip)]
    pub page: Option<PublicPage>,
    /// What is wrong, checked by [`crate::record_reports::checked_report`].
    #[serde(skip)]
    pub text: String,
    /// The patron who wants the library to know who they are.
    #[serde(skip)]
    pub patron: Option<PatronId>,
    /// Whether a patron is signed in, named or not: what the choice asks.
    #[serde(skip)]
    pub signed_in: bool,
    /// When.
    pub at: Timestamp,
}

/// A write on the problems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageProblemCommand {
    /// The public reports a problem; no staff member acts.
    Report(NewProblem),
    /// Whoever keeps the portal was told by e-mail of the problems up to this one (item 14).
    Told(ReportId),
    /// A staff member says that a problem is solved, or that it is not.
    Solve {
        /// Which.
        problem: ReportId,
        /// Solved, or waiting again.
        solved: bool,
        /// When.
        at: Timestamp,
    },
}

impl PageProblemCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Report(_) => "opac.report_page_problem",
            Self::Told(_) => "opac.page_problems_told",
            Self::Solve { solved: true, .. } => "opac.solve_page_problem",
            Self::Solve { solved: false, .. } => "opac.reopen_page_problem",
        }
    }
}

/// A line of the list. Like the list of mistakes, it only says whether there is a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageProblem {
    /// Its number.
    pub id: ReportId,
    /// The page, when the browser said it.
    pub page: Option<String>,
    /// What the person wrote.
    pub text: String,
    /// The patron, when they wanted the library to know.
    pub patron: Option<PatronId>,
    /// When it was sent.
    pub at: Timestamp,
    /// When it was solved; `None` while it waits.
    pub solved: Option<Timestamp>,
}

/// A page of the list, the oldest problem first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProblemsPage {
    /// The lines.
    pub problems: Vec<PageProblem>,
    /// How many there are in all.
    pub total: u64,
    /// The page shown, from 1.
    pub page: usize,
}

/// The problems whoever keeps the portal was not told of yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UntoldProblems {
    /// How many.
    pub count: u64,
    /// The last of them, for [`PageProblemCommand::Told`].
    pub last: ReportId,
}

/// The problems, as the OPAC and the staff list use them.
pub trait PageProblems: Send + Sync {
    /// Who may report now.
    ///
    /// # Errors
    /// When storage fails.
    fn who_reports_problems(&self) -> Result<WhoReports, RecordReportError>;

    /// Saves a problem. The same text on the same page, while it waits, is kept once.
    ///
    /// # Errors
    /// A [`crate::record_reports::ReportRefusal`], or when storage fails.
    fn report_problem(&self, problem: NewProblem) -> Result<(), RecordReportError>;

    /// A page of the list: the problems that wait or, with `all`, every one kept.
    ///
    /// # Errors
    /// When storage fails.
    fn problems(&self, all: bool, page: usize) -> Result<ProblemsPage, RecordReportError>;

    /// How many problems wait.
    ///
    /// # Errors
    /// When storage fails.
    fn waiting_problems(&self) -> Result<u64, RecordReportError>;

    /// Marks a problem as solved, or as waiting again.
    ///
    /// # Errors
    /// A [`crate::record_reports::ReportRefusal`], or when storage fails.
    fn solve_problem(
        &self,
        actor: StaffId,
        problem: ReportId,
        solved: bool,
        at: Timestamp,
    ) -> Result<(), RecordReportError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(address: &str) -> Option<String> {
        PublicPage::new(address).map(|page| page.as_str().to_owned())
    }

    #[test]
    fn only_the_search_keeps_what_comes_after_the_path() {
        assert_eq!(page("/record/7?tab=1#items").as_deref(), Some("/record/7"));
        assert_eq!(
            page("/search?q=dom+casmurro#r").as_deref(),
            Some("/search?q=dom+casmurro")
        );
        assert_eq!(
            page("/conta/senha?chave=segredo").as_deref(),
            Some("/conta/senha")
        );
    }

    #[test]
    fn an_address_of_the_staff_or_of_another_site_is_no_page_of_the_opac() {
        for address in [
            "",
            "search",
            "//example.org/",
            "/\\example.org",
            "/equipe",
            "/equipe/leitores/3",
            "https://example.org/",
            "/record/7\n",
        ] {
            assert_eq!(page(address), None, "{address}");
        }
        assert_eq!(page("/equipes").as_deref(), Some("/equipes"));
    }

    #[test]
    fn a_long_search_keeps_only_its_path_and_a_long_path_is_refused() {
        let words = "a".repeat(MAX_PAGE);
        assert_eq!(
            page(&format!("/search?q={words}")).as_deref(),
            Some("/search")
        );
        assert_eq!(page(&format!("/{words}")), None);
    }

    #[test]
    fn the_audit_log_has_only_the_moment() {
        let command = PageProblemCommand::Report(NewProblem {
            page: PublicPage::new("/search?q=segredo"),
            text: "A busca não abre.".to_owned(),
            patron: Some(PatronId(3)),
            signed_in: true,
            at: Timestamp::UNIX_EPOCH,
        });
        assert_eq!(
            serde_json::to_string(&command).unwrap(),
            r#"{"Report":{"at":"1970-01-01T00:00:00Z"}}"#
        );
    }
}
