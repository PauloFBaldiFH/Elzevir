// SPDX-License-Identifier: GPL-3.0-or-later
//! The works authors send to the repository of the institution
//! (docs/specs/repository/academic-output.md, sections 4 and 5).
//!
//! What was sent is not in the catalog: it is a record of its own, tied to the patron who
//! wrote it, until the library approves it.

mod desk;
pub mod review;
mod work;

pub use desk::{KeptSubmissions, OpenedFile, SentUpload, Spool, Spooled, SubmissionDesk};
pub use work::{AskedEmbargo, MAX_LINE, MAX_SUMMARY, MAX_YEAR, SentWork, WorkForm, WorkProblem};

use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::repository::{ObjectInfo, RepositoryError};

/// Most works a patron keeps unfinished at once (item 18).
pub const MAX_DRAFTS: usize = 5;

/// How many days a draft nobody touches is kept (item 18).
pub const DRAFT_DAYS: i64 = 90;

/// Most supplements beside the main file (item 17).
pub const MAX_SUPPLEMENTS: usize = 10;

/// Number of what an author sends, never given again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SubmissionId(pub i64);

/// Number of a file of it, never given again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SubmissionFileId(pub i64);

/// Where a work stands (items 18 and 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionState {
    /// Still being written: only its author knows of it.
    Draft,
    /// Sent, for the library to look at.
    Waiting,
    /// Taken back by its author before anybody decided.
    Withdrawn,
    /// Sent back by the library, for its author to change (item 26).
    ToCorrect,
    /// In the catalog, with its deposit (item 25).
    Approved,
    /// Not taken (item 27).
    Refused,
}

impl SubmissionState {
    /// Every one of them.
    pub const ALL: [Self; 6] = [
        Self::Draft,
        Self::Waiting,
        Self::Withdrawn,
        Self::ToCorrect,
        Self::Approved,
        Self::Refused,
    ];

    /// Its stable name.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Waiting => "waiting",
            Self::Withdrawn => "withdrawn",
            Self::ToCorrect => "to_correct",
            Self::Approved => "approved",
            Self::Refused => "refused",
        }
    }

    /// The one named `code`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.code() == code)
    }

    /// Whether its author still changes it (item 20).
    #[must_use]
    pub const fn may_change(self) -> bool {
        matches!(self, Self::Draft | Self::ToCorrect)
    }

    /// Whether its author takes it back.
    #[must_use]
    pub const fn may_withdraw(self) -> bool {
        matches!(self, Self::Waiting | Self::ToCorrect)
    }

    /// Whether its author throws it away: once sent, it is taken back instead.
    #[must_use]
    pub const fn may_discard(self) -> bool {
        matches!(self, Self::Draft)
    }
}

/// What a file of a work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentRole {
    /// The work.
    Main,
    /// What goes with it.
    Supplement,
}

/// A file of a work, whose bytes the store of objects keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentFile {
    /// Its number.
    pub id: SubmissionFileId,
    /// What it is.
    pub role: SentRole,
    /// The name it was sent with.
    pub name: String,
    /// Its media type, which its first bytes confirm.
    pub media_type: String,
    /// Its bytes.
    pub object: ObjectInfo,
}

/// A file to keep, already in the store of objects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSentFile {
    /// What it is.
    pub role: SentRole,
    /// The name it was sent with.
    pub name: String,
    /// Its media type.
    pub media_type: &'static str,
    /// Its bytes.
    pub object: ObjectInfo,
}

/// What the author accepted before sending: the text as it was, and when (item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    /// The text.
    pub text: String,
    /// When.
    pub at: Timestamp,
}

/// A work as its author sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    /// Its number.
    pub id: SubmissionId,
    /// Which change of it this is, against two windows open.
    pub version: i64,
    /// Where it stands.
    pub state: SubmissionState,
    /// What was written.
    pub work: SentWork,
    /// Its files: the main one first, then in the order they came.
    pub files: Vec<SentFile>,
    /// When it was last changed.
    pub changed_at: Timestamp,
    /// The day it was sent.
    pub sent_on: Option<Date>,
    /// What the author accepted.
    pub declared: Option<Declared>,
}

impl Submission {
    /// The main file.
    #[must_use]
    pub fn main_file(&self) -> Option<&SentFile> {
        self.files.iter().find(|file| file.role == SentRole::Main)
    }
}

/// Whether a patron sends works, and why not (item 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendBar {
    /// The library did not tick their category.
    Category,
    /// Their enrolment ended on this day.
    Expired(Date),
    /// They are restricted.
    Restricted,
}

/// What an author does with a work of theirs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmissionAction {
    /// Begins one.
    Begin(Box<SentWork>),
    /// Writes it again, over the change `version`.
    Write {
        /// Which one.
        id: SubmissionId,
        /// The change they had in front of them.
        version: i64,
        /// What it says from now on.
        work: Box<SentWork>,
    },
    /// Adds a file; another main file takes the place of the one before.
    Attach {
        /// Which work.
        id: SubmissionId,
        /// The file.
        file: NewSentFile,
    },
    /// Takes a file off.
    Detach {
        /// Which work.
        id: SubmissionId,
        /// Which file.
        file: SubmissionFileId,
    },
    /// Sends it to the library, having accepted `declaration` (items 19 and 20).
    Send {
        /// Which one.
        id: SubmissionId,
        /// The change they had in front of them.
        version: i64,
        /// The text they ticked, as the page showed it.
        declaration: String,
        /// The day.
        on: Date,
    },
    /// Takes back one that waits.
    Withdraw(SubmissionId),
    /// Throws a draft away, with its files.
    Discard(SubmissionId),
}

/// A change to the works of who is signed in on the OPAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmissionCommand {
    /// Who.
    pub patron: PatronId,
    /// What they do.
    pub action: SubmissionAction,
    /// When.
    pub at: Timestamp,
    /// The day, in the time zone of the library.
    pub today: Date,
}

impl SubmissionCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self.action {
            SubmissionAction::Begin(_) => "submissions.begin",
            SubmissionAction::Write { .. } => "submissions.write",
            SubmissionAction::Attach { .. } => "submissions.attach",
            SubmissionAction::Detach { .. } => "submissions.detach",
            SubmissionAction::Send { .. } => "submissions.send",
            SubmissionAction::Withdraw(_) => "submissions.withdraw",
            SubmissionAction::Discard(_) => "submissions.discard",
        }
    }

    /// What the log keeps: which work and what was done, and neither who nor a word of what
    /// was written, which is personal data of the author until the library approves it
    /// (item 22).
    #[must_use]
    pub fn audit_payload(&self) -> serde_json::Value {
        use serde_json::json;
        match self.action {
            SubmissionAction::Begin(_) => json!({}),
            SubmissionAction::Write { id, .. }
            | SubmissionAction::Attach { id, .. }
            | SubmissionAction::Send { id, .. }
            | SubmissionAction::Withdraw(id)
            | SubmissionAction::Discard(id) => json!({"submission": id.0}),
            SubmissionAction::Detach { id, file } => json!({"submission": id.0, "file": file.0}),
        }
    }
}

/// Why a change was refused (item 31).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubmissionRefusal {
    /// The patron does not send works.
    #[error("the patron does not send works: {0:?}")]
    MayNotSend(SendBar),
    /// There is no such work of theirs.
    #[error("there is no such work of this patron")]
    Unknown,
    /// It is not in a state that lets them do this.
    #[error("this is not done to a work that is {0:?}")]
    NotNow(SubmissionState),
    /// It changed since the page was opened.
    #[error("the work changed meanwhile")]
    Changed,
    /// They have too many unfinished.
    #[error("there are {MAX_DRAFTS} unfinished works already")]
    TooManyDrafts,
    /// What was written does not go as it is.
    #[error("the work is not complete: {0:?}")]
    Work(Vec<WorkProblem>),
    /// It has no main file.
    #[error("there is no main file")]
    NoMainFile,
    /// It has too many supplements.
    #[error("there are {MAX_SUPPLEMENTS} supplements already")]
    TooManySupplements,
    /// The declaration was not ticked, or the library changed it meanwhile.
    #[error("the declaration was not accepted as it is")]
    Declaration,
}

/// Why something was not done.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubmissionError {
    /// A rule refused it.
    #[error(transparent)]
    Refused(#[from] SubmissionRefusal),
    /// The file was refused.
    #[error(transparent)]
    File(#[from] FileRefusal),
    /// The store of objects refused it.
    #[error("the file was not kept: {}", .0.code())]
    Kept(RepositoryError),
    /// The storage did not answer.
    #[error("the works sent are unavailable: {0}")]
    Unavailable(String),
}

/// Why a file is not taken (item 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FileRefusal {
    /// It is empty.
    #[error("the file is empty")]
    Empty,
    /// It is over the limit of the library, in megabytes.
    #[error("the file is over {0} MB")]
    TooLarge(u32),
    /// The main file must be a PDF.
    #[error("the main file is a PDF")]
    OnlyPdf,
    /// Its name ends in a type that is not taken.
    #[error("this type of file is not taken")]
    Type,
    /// Its bytes are not what its name says.
    #[error("the content is not what the name says")]
    Content,
}

/// Where a patron stands before beginning a work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorStanding {
    /// Their name as a catalog writes it, the surname first, for the first author.
    pub name: String,
    /// Why they do not begin one.
    pub bar: Option<SendBar>,
}

/// What the library asks of a work (section 4), read with the choices of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRules {
    /// The kinds of work, as the page shows them.
    pub kinds: Vec<String>,
    /// How many months an author asks an embargo for; `0` when they do not ask.
    pub embargo_months: u32,
    /// The most megabytes of a file.
    pub file_megabytes: u32,
    /// Whether the main file is a PDF and nothing else.
    pub only_pdf: bool,
    /// The declaration to accept.
    pub declaration: String,
}

/// Port: the works of who is signed in. The store implements it.
pub trait SubmissionRegister: Send + Sync {
    /// Where `patron` stands on `today`; `None` when they are not there.
    ///
    /// # Errors
    /// [`SubmissionError::Unavailable`] when storage fails.
    fn standing(
        &self,
        patron: PatronId,
        today: Date,
    ) -> Result<Option<AuthorStanding>, SubmissionError>;

    /// The works of `patron`, the last changed first.
    ///
    /// # Errors
    /// [`SubmissionError::Unavailable`] when storage fails.
    fn own_works(&self, patron: PatronId) -> Result<Vec<Submission>, SubmissionError>;

    /// The work `id`, when it is of `patron`.
    ///
    /// # Errors
    /// [`SubmissionError::Unavailable`] when storage fails.
    fn own_work(
        &self,
        patron: PatronId,
        id: SubmissionId,
    ) -> Result<Option<Submission>, SubmissionError>;

    /// Applies `command`, and gives the work it changed. Blocking.
    ///
    /// # Errors
    /// Why it was refused, or that it could not be written.
    fn change_works(&self, command: SubmissionCommand) -> Result<SubmissionId, SubmissionError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_reads_back_from_its_name() {
        for state in SubmissionState::ALL {
            assert_eq!(SubmissionState::from_code(state.code()), Some(state));
        }
        assert_eq!(SubmissionState::from_code("lost"), None);
    }

    #[test]
    fn the_log_keeps_no_word_of_the_author() {
        let work = SentWork {
            title: "Título inventado".to_owned(),
            ..SentWork::default()
        };
        let command = SubmissionCommand {
            patron: PatronId(7),
            action: SubmissionAction::Write {
                id: SubmissionId(3),
                version: 1,
                work: Box::new(work),
            },
            at: Timestamp::UNIX_EPOCH,
            today: jiff::civil::date(2027, 1, 4),
        };
        assert_eq!(command.kind(), "submissions.write");
        assert_eq!(command.audit_payload().to_string(), r#"{"submission":3}"#);
    }
}
