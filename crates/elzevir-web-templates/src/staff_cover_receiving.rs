// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving serial issues by their covers (docs/specs/serials/receiving.md, items 35 to
//! 42): the page, and the answer to one reading.

use askama::Template;

use crate::I18n;

/// How a reading ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverOutcome {
    /// An issue was received.
    Received,
    /// The issue was here already.
    Again,
    /// A person has to say which issue it is.
    Asking,
    /// Nothing was received.
    Refused,
}

impl CoverOutcome {
    /// The name the script counts it by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Received => "done",
            Self::Again => "again",
            Self::Asking => "asking",
            Self::Refused => "refused",
        }
    }

    /// The sign beside the text, so the outcome does not rest on color alone.
    #[must_use]
    pub const fn sign(self) -> &'static str {
        match self {
            Self::Received => "✓",
            Self::Again => "=",
            Self::Asking => "?",
            Self::Refused => "✕",
        }
    }
}

/// What one reading did, in one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverLine {
    /// The code as read.
    pub code: String,
    /// The title and its subscription's page, once known.
    pub title: Option<(String, String)>,
    /// How it ended.
    pub outcome: CoverOutcome,
    /// What happened, in words.
    pub text: String,
    /// What else to know: reasons, barcodes taken, readers who asked for a notice.
    pub details: Vec<String>,
    /// The issue expected next.
    pub next: Option<String>,
    /// Where to go from here: address and text.
    pub links: Vec<(String, String)>,
}

impl CoverLine {
    /// The line of `code` with only its outcome in words.
    #[must_use]
    pub fn of(code: &str, outcome: CoverOutcome, text: String) -> Self {
        Self {
            code: code.to_owned(),
            title: None,
            outcome,
            text,
            details: Vec::new(),
            next: None,
            links: Vec::new(),
        }
    }
}

/// An issue the cover may be for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverOption {
    /// What the form sends for it.
    pub value: String,
    /// Its number.
    pub number: String,
    /// Its date, as shown.
    pub day: String,
    /// Its state, in words.
    pub state: String,
    /// The state's chip class.
    pub state_class: &'static str,
    /// The branch its subscription sends it to.
    pub branch: String,
    /// Whether it is chosen when the choice opens.
    pub chosen: bool,
}

/// Another answer about the cover: the expected issue did not come, or it is a supplement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverOther {
    /// What the form sends for it.
    pub value: String,
    /// The answer, in words.
    pub text: String,
    /// The branch its subscription sends it to.
    pub branch: String,
}

/// The choice of the issue a cover is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverChoice {
    /// The code the choice is for.
    pub code: String,
    /// The title.
    pub title: String,
    /// Whether the cover's add-on names none of the issues, so none is chosen.
    pub unmatched: bool,
    /// The issues.
    pub options: Vec<CoverOption>,
    /// The expected issues that may not have come, one per subscription.
    pub absent: Vec<CoverOther>,
    /// A supplement or special issue, one answer per subscription.
    pub supplements: Vec<CoverOther>,
}

/// The answer to one reading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverAnswer {
    /// What it did; none before the first reading.
    pub line: Option<CoverLine>,
    /// The choice it leaves open.
    pub choice: Option<CoverChoice>,
}

impl CoverAnswer {
    /// An answer that leaves nothing to choose.
    #[must_use]
    pub const fn line(line: CoverLine) -> Self {
        Self {
            line: Some(line),
            choice: None,
        }
    }

    /// The answer alone, for the script.
    #[must_use]
    pub const fn part<'a>(&'a self, t: &'a I18n) -> CoverAnswerPart<'a> {
        CoverAnswerPart { t, answer: self }
    }
}

/// The answer to one reading, alone.
#[derive(Template)]
#[template(path = "staff_cover_answer.html")]
pub struct CoverAnswerPart<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The answer.
    pub answer: &'a CoverAnswer,
}

/// `GET` and `POST /equipe/periodicos/receber`.
#[derive(Template)]
#[template(path = "staff_cover_receiving.html")]
pub struct StaffCoverReceiving<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The answer to the reading just made.
    pub answer: CoverAnswer,
}

impl StaffCoverReceiving<'_> {
    /// The count of the sequence, with places the script fills.
    fn count(&self) -> String {
        self.t.get_texts(
            "cover-count",
            &[
                ("done", "{done}"),
                ("asking", "{asking}"),
                ("refused", "{refused}"),
            ],
        )
    }

    /// The line of a reading the server did not answer, with a place for its code.
    fn failed(&self) -> String {
        self.t.get_with("bar-strip-failed", "code", "{code}")
    }
}
