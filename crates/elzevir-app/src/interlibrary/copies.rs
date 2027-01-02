// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of articles from our own shelves (docs/specs/circulation/article-copies.md).
//!
//! Each one is a request whose supplier is the library itself, so the queue, the page, the
//! comments and the privacy are those of [`super::requests`]. What is here is what only they
//! have: which title, on paper or as a file, the rules, and the charge.

use elzevir_domain::article_copies::{CopyFormat, MayCopy};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::interlibrary::{RequestState, Step};
use elzevir_domain::interlibrary_notices::{Reach, RequestNotice};
use elzevir_domain::interlibrary_terms::Accepted;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::requests::{
    AskerSeen, ChargeMade, CommentMade, RequestDetails, RequestError, RequestField, RequestId,
    RequestRefusal, TermsKept,
};
use crate::staff::StaffId;

/// The most files of one copy.
pub const MAX_FILES: usize = 10;

/// The most characters of the address of a file.
pub const MAX_FILE_CHARS: usize = 1_000;

/// What is asked for, and how (items 9 to 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyAsked {
    /// The record it is in.
    pub instance: InstanceId,
    /// The Item it is made from, when one was chosen.
    pub item: Option<ItemId>,
    /// On paper or as a file.
    pub format: CopyFormat,
    /// The chapters.
    pub chapters: String,
    /// Whether the table of contents is enough.
    pub contents_only: bool,
    /// The article, where it is picked up, and what is said to the library.
    pub details: RequestDetails,
}

/// A step of a copy, with what it says (item 15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyStep {
    /// It will be made.
    Approve,
    /// It is being made.
    Make,
    /// It was delivered.
    Deliver {
        /// Where its files are, for one that is a file (item 16).
        files: Vec<String>,
    },
    /// It will not be made.
    Refuse {
        /// Why.
        reason: String,
    },
    /// It is given up.
    Cancel {
        /// Why.
        reason: String,
    },
}

impl CopyStep {
    /// The step it is.
    #[must_use]
    pub const fn step(&self) -> Step {
        match self {
            Self::Approve => Step::Approve,
            Self::Make => Step::Make,
            Self::Deliver { .. } => Step::Deliver,
            Self::Refuse { .. } => Step::Refuse,
            Self::Cancel { .. } => Step::Cancel,
        }
    }

    /// Why, for those that say it.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Refuse { reason } | Self::Cancel { reason } => Some(reason),
            Self::Approve | Self::Make | Self::Deliver { .. } => None,
        }
    }

    /// What the patron is told of it (item 19).
    #[must_use]
    pub const fn notice(&self) -> RequestNotice {
        match self {
            Self::Approve => RequestNotice::CopyApproved,
            Self::Make => RequestNotice::CopyBeingMade,
            Self::Deliver { .. } => RequestNotice::CopyReady,
            Self::Refuse { .. } | Self::Cancel { .. } => RequestNotice::CopyNotMade,
        }
    }
}

/// A change of the copies. A patron is `None` in a log that forgot them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyCommand {
    /// A copy is asked for.
    Ask {
        /// For whom.
        patron: Option<PatronId>,
        /// The branch of the desk; `None` on the OPAC (item 7).
        desk: Option<BranchId>,
        /// What.
        asked: Box<CopyAsked>,
        /// What whoever asks read that it costs.
        fee: Option<Money>,
        /// Whether the desk goes past the limit (section 7).
        past_limit: bool,
        /// The terms accepted, when the library has them (item 12).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terms: Option<Accepted>,
        /// When.
        at: Zoned,
    },
    /// The staff takes a step.
    Take {
        /// Of which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// Which one.
        step: CopyStep,
        /// When.
        at: Zoned,
    },
    /// The staff corrects what was described.
    Change {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: Box<RequestDetails>,
        /// The chapters.
        chapters: String,
        /// Whether the table of contents is enough.
        contents_only: bool,
    },
    /// The staff adds a comment.
    Comment {
        /// On which request.
        request: RequestId,
        /// What it says.
        text: String,
        /// The day.
        on: Date,
    },
    /// The patron wants it no more (item 17).
    GiveUp {
        /// Who asked.
        patron: Option<PatronId>,
        /// Which request.
        request: RequestId,
        /// When.
        at: Zoned,
    },
}

impl CopyCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Ask { .. } => "article_copies.ask",
            Self::Take { .. } => "article_copies.take_step",
            Self::Change { .. } => "article_copies.change",
            Self::Comment { .. } => "article_copies.comment",
            Self::GiveUp { .. } => "article_copies.give_up",
        }
    }
}

/// Why a copy is not asked for or delivered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CopyRefusal {
    /// The record is not there.
    #[error("no such record")]
    UnknownTitle,
    /// The rules let this patron have no copy of it (item 2).
    #[error("the rules let this patron have no copy of it")]
    NotOfThis,
    /// An Item has to be chosen (item 4).
    #[error("an Item has to be chosen")]
    ChooseItem,
    /// The library chooses the Item (item 4).
    #[error("the library chooses the Item")]
    TitleAlone,
    /// The Item chosen is not one that may be asked for.
    #[error("the Item is not one that may be copied")]
    NotThisItem,
    /// There is no room under the limit of the category (item 5).
    #[error("no room under the limit of {0}")]
    OverLimit(u32),
    /// It costs another amount now (section 7).
    #[error("the fee is {0:?} now")]
    FeeNow(Option<Money>),
    /// The library does not make it this way (item 11).
    #[error("the library makes none as {0:?}")]
    NotThisWay(CopyFormat),
    /// The library asks for a text that was not written (item 10).
    #[error("the library asks for the {0:?}")]
    Wanted(RequestField),
    /// An address of a file is no web address, is too long, or there are too many (item 16).
    #[error("the address of a file is not taken")]
    BadFile,
}

/// The addresses of the files of a copy, as stored: one in each line of `text`, none twice.
///
/// # Errors
///
/// [`CopyRefusal::BadFile`] when one is no web address, is too long, or there are too many.
pub fn files_of(text: &str) -> Result<Vec<String>, CopyRefusal> {
    let mut files: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let web = ["https://", "http://"].iter().any(|scheme| {
            line.strip_prefix(scheme)
                .is_some_and(|rest| !rest.is_empty())
        });
        let odd = |c: char| c.is_whitespace() || c.is_control();
        if !web || line.chars().count() > MAX_FILE_CHARS || line.chars().any(odd) {
            return Err(CopyRefusal::BadFile);
        }
        if !files.iter().any(|known| known == line) {
            files.push(line.to_owned());
        }
    }
    if files.len() > MAX_FILES {
        return Err(CopyRefusal::BadFile);
    }
    Ok(files)
}

/// What only a copy from our shelves has, as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyKept {
    /// The record, while it is there.
    pub instance: Option<InstanceId>,
    /// The title of the record.
    pub title: String,
    /// The Item chosen, while it is there: its barcode and call number.
    pub item: Option<(String, String)>,
    /// On paper or as a file.
    pub format: CopyFormat,
    /// The chapters.
    pub chapters: String,
    /// Whether the table of contents is enough.
    pub contents_only: bool,
    /// Where its files are.
    pub files: Vec<String>,
}

/// An Item that may be chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyItem {
    /// Which one.
    pub id: ItemId,
    /// Its barcode.
    pub barcode: String,
    /// Its call number.
    pub call_number: String,
    /// What says which part of a set or which issue it is.
    pub volume: String,
    /// The branch it is at.
    pub branch: String,
}

/// What a patron may ask for of a record, and what it costs (section 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyOffer {
    /// The title of the record.
    pub title: String,
    /// Its ISBN or ISSN; empty when it has none.
    pub number: String,
    /// What may be asked.
    pub may: MayCopy,
    /// The Items that may be chosen.
    pub items: Vec<CopyItem>,
    /// What one costs.
    pub fee: Option<Money>,
    /// The limit there is no room under.
    pub reached: Option<u32>,
    /// The branch of the patron.
    pub branch: BranchId,
    /// What the library asks to be filled in (item 10).
    pub wanted: Vec<RequestField>,
    /// How the library makes them, in the order it offers (item 11).
    pub formats: Vec<CopyFormat>,
}

/// The parts of the queue (item 21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CopyShow {
    /// Asked for, and nobody decided.
    Asked,
    /// Approved, to be made.
    ToMake,
    /// Being made.
    BeingMade,
    /// Those that ended, the last one first.
    Ended,
}

impl CopyShow {
    /// Every one, in the order of the queue.
    pub const ALL: [Self; 4] = [Self::Asked, Self::ToMake, Self::BeingMade, Self::Ended];

    /// Where a copy in `state` is.
    #[must_use]
    pub const fn of(state: RequestState) -> Self {
        match state {
            RequestState::Asked => Self::Asked,
            RequestState::Approved => Self::ToMake,
            open if open.is_open() => Self::BeingMade,
            _ => Self::Ended,
        }
    }
}

/// What the page of the queue asks for (item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyQuery {
    /// Who asks, for what they may see.
    pub asked_by: StaffId,
    /// Only these; `None` for every open one.
    pub show: Option<CopyShow>,
    /// The words, the number of a request, or a card number.
    pub words: String,
    /// Only those picked up at this branch.
    pub branch: Option<BranchId>,
    /// How many to skip.
    pub offset: usize,
}

/// A copy in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyRow {
    /// Which request.
    pub id: RequestId,
    /// Where it is.
    pub state: RequestState,
    /// The title of the article.
    pub title: String,
    /// The author of the article.
    pub author: String,
    /// Who asked.
    pub asker: AskerSeen,
    /// The name of the branch where it is picked up.
    pub branch: String,
    /// The day it was asked.
    pub asked_on: Date,
    /// What it is made from, and how.
    pub kept: CopyKept,
}

/// A page of the queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyQueue {
    /// How many there are in each part, in the order of [`CopyShow::ALL`].
    pub counts: [u64; CopyShow::ALL.len()],
    /// Those of the page.
    pub rows: Vec<CopyRow>,
}

impl CopyQueue {
    /// How many there are of `show`; `None` for every open one.
    #[must_use]
    pub fn total(&self, show: Option<CopyShow>) -> u64 {
        CopyShow::ALL
            .into_iter()
            .zip(self.counts)
            .filter(|(of, _)| show.map_or(*of != CopyShow::Ended, |show| show == *of))
            .map(|(_, count)| count)
            .sum()
    }
}

/// A copy with everything its page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyPage {
    /// What the queue shows of it.
    pub row: CopyRow,
    /// The article, where it is picked up, and the note of the staff.
    pub details: RequestDetails,
    /// What the patron told the library on the OPAC.
    pub patron_note: String,
    /// Why it was refused or given up.
    pub reason: String,
    /// The day it ended.
    pub finished_on: Option<Date>,
    /// Whether it was asked on the OPAC.
    pub from_portal: bool,
    /// The comments, the first one first.
    pub comments: Vec<CommentMade>,
    /// The terms that were accepted for it.
    pub terms: Option<TermsKept>,
    /// What was charged for it, for who sees the patron.
    pub charges: Vec<ChargeMade>,
    /// Whether the patron who asked can be told; `None` when no patron is there.
    pub reach: Option<Reach>,
    /// The version, for a change.
    pub row_version: i64,
}

/// A copy, as the one who asked sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnCopy {
    /// What the queue shows of it. The asker is not said: it is who reads.
    pub row: CopyRow,
    /// The article, and what they told the library.
    pub details: RequestDetails,
    /// Why it was refused or given up.
    pub reason: String,
    /// What was charged for it, and what is left to pay.
    pub charged: Option<(Money, Money)>,
}

/// Port: the copies from our shelves. The store implements it.
pub trait ArticleCopies: Send + Sync {
    /// A page of the queue.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn copy_queue(&self, query: &CopyQuery) -> Result<CopyQueue, RequestError>;

    /// A copy; `None` when there is none, or it is of a branch where `actor` does not work.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn copy(&self, actor: StaffId, request: RequestId) -> Result<Option<CopyPage>, RequestError>;

    /// The copies of a patron: the open ones first, then the latest.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn own_copies(&self, patron: PatronId) -> Result<Vec<OwnCopy>, RequestError>;

    /// The patron with this card number, when `actor` sees them.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn copy_patron(&self, actor: StaffId, card: &str) -> Result<Option<PatronId>, RequestError>;

    /// The record an article is in, when `instance` has no Item of its own and is in only
    /// one, and the library follows it (item 13).
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn copy_host(&self, instance: InstanceId) -> Result<Option<InstanceId>, RequestError>;

    /// Which of `instances` lead to asking for a copy on the OPAC, for `patron`, or for
    /// somebody of any category before they sign in; in the results of a search, all of them
    /// when the library chose so (item 14).
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn copy_links(
        &self,
        patron: Option<PatronId>,
        instances: &[InstanceId],
        in_results: bool,
    ) -> Result<std::collections::HashSet<InstanceId>, RequestError>;

    /// What `patron` may ask for of `instance`, at the desk of a branch or on the OPAC;
    /// `None` when either is not there, or the record is not for who asks on the OPAC.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn copy_offer(
        &self,
        patron: PatronId,
        instance: InstanceId,
        desk: Option<BranchId>,
        today: Date,
    ) -> Result<Option<CopyOffer>, RequestError>;

    /// Applies `command`, for a member of the staff or for a patron. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn write_copy(
        &self,
        actor: Option<StaffId>,
        command: CopyCommand,
    ) -> Result<RequestId, RequestError>;
}

impl From<CopyRefusal> for RequestError {
    fn from(refusal: CopyRefusal) -> Self {
        Self::Refused(RequestRefusal::Copy(refusal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_a_copy_are_web_addresses_told_once() {
        let files = files_of(" https://a.example/1.pdf \n\nhttps://a.example/1.pdf\nhttp://b/2");
        assert_eq!(
            files,
            Ok(vec![
                "https://a.example/1.pdf".to_owned(),
                "http://b/2".to_owned()
            ])
        );
        assert_eq!(files_of(""), Ok(Vec::new()));
        let long = format!("https://{}", "x".repeat(MAX_FILE_CHARS));
        let many: String = (0..=MAX_FILES)
            .map(|at| ["https://a/", &at.to_string(), "\n"].concat())
            .collect();
        for bad in [
            "a.pdf",
            "https://",
            "javascript:1",
            "https://a b",
            &long,
            &many,
        ] {
            assert_eq!(files_of(bad), Err(CopyRefusal::BadFile), "{bad}");
        }
    }

    #[test]
    fn a_copy_says_why_when_its_step_does() {
        let reason = String::new;
        for step in [
            CopyStep::Approve,
            CopyStep::Make,
            CopyStep::Deliver { files: Vec::new() },
            CopyStep::Refuse { reason: reason() },
            CopyStep::Cancel { reason: reason() },
        ] {
            assert_eq!(step.reason().is_some(), step.step().says_why(), "{step:?}");
        }
    }
}
