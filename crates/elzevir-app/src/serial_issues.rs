// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving a subscription's issues (docs/specs/serials/receiving.md, items 4 to 17),
//! the daily run that marks late issues and the record of claims
//! (docs/specs/serials/late-issues.md).

use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::names::{NameTable, Numbering};
use elzevir_domain::serial::numbering::FactoryPattern;
use elzevir_domain::serial::receiving::{ChangeRefusal, HistoryLists, IssueEdit, IssueState};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::cords::ItemName;
use crate::item_deletion::DeletedOutcome;
use crate::serial_claims::{ClaimRecord, ClaimRecorded, ClaimRefusal};
use crate::serial_items::{ItemsReasons, MadeItems, ReceivedItems};
use crate::subscriptions::{SubscriptionId, SubscriptionLanguage};

/// An issue of a subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct IssueId(pub i64);

/// An issue as stored (item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// Which issue.
    pub id: IssueId,
    /// Its state.
    pub state: IssueState,
    /// Its planned date.
    pub planned: Option<Date>,
    /// Its published date.
    pub published: Option<Date>,
    /// Which issue of its unit it is.
    pub in_unit: Count,
    /// The counters' values that number it.
    pub values: [i64; 3],
    /// Its number as staff typed it; none means the pattern's number for `values`.
    pub number: Option<String>,
    /// Its "published on" text.
    pub published_on: Option<String>,
    /// Its note.
    pub note: Option<String>,
    /// The version a change sends back.
    pub row_version: i64,
    /// How many Items it has (item 22.1; Koha: `serialitems`).
    pub items: u32,
}

/// What a change does to one issue (items 4 and 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueAction {
    /// The issue becomes what staff sent.
    Edit(IssueEdit),
    /// The issue is deleted (Koha's state 6), with what the form showed of it.
    Delete {
        /// Its number, as the form showed it, which leaves the lists.
        number: String,
        /// Its published date, which the next expected issue is dated from.
        published: Option<Date>,
        /// Its note, which the next expected issue may take (item 20).
        note: Option<String>,
    },
}

/// One issue of a change (item 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueChange {
    /// The issue.
    pub issue: IssueId,
    /// The version the person read.
    pub row_version: i64,
    /// What happens to it.
    pub action: IssueAction,
}

/// An issue and the version the person read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRead {
    /// The issue.
    pub issue: IssueId,
    /// The version the person read.
    pub row_version: i64,
}

/// What "generate next" does to the expected issue (item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Generate {
    /// Marks the expected issue late and creates the next (Koha: no `nbissues`).
    Late,
    /// Marks that many expected issues arrived, one after the other, 1 to 99.
    Arrived(u8),
}

/// A change to a subscription's issues.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueCommand {
    /// Changes issues in the order listed (items 4 to 11).
    Change {
        /// The subscription the issues belong to.
        subscription: SubscriptionId,
        /// The issues, in the order staff listed them.
        changes: Vec<IssueChange>,
        /// Issues the next expected one skips (item 10), 0 to 99.
        skipped: u8,
        /// Whether the next expected issue takes the changed issue's note (item 20; Koha:
        /// `PreserveSerialNotes`).
        carry_notes: bool,
        /// An issue the subscription did not expect, added after the changes as the
        /// receiving form's last line does (items 12 and 29); with it, `changes` may be
        /// empty.
        added: Option<IssueEdit>,
        /// The Items of arrived issues and their settings (items 22 and 23).
        items: ReceivedItems,
        /// When the change is made, for the alerts of new issues it queues
        /// (history-and-alerts.md, item 26); a command logged before the alerts has none,
        /// and none queues no alert.
        #[serde(default)]
        at: Option<Zoned>,
    },
    /// Adds an issue the subscription did not expect (item 12).
    Add {
        /// The subscription.
        subscription: SubscriptionId,
        /// The issue.
        edit: IssueEdit,
    },
    /// Deletes issues from the list of issues, in the order listed (item 13).
    Delete {
        /// The subscription the issues belong to.
        subscription: SubscriptionId,
        /// The issues.
        issues: Vec<IssueRead>,
        /// How numbers staff did not type read, for the lists.
        numbering: Box<Numbering>,
        /// Whether the issues' Items go too, each one the catalog lets go (item 14;
        /// Koha: `delitems`).
        #[serde(default)]
        with_items: bool,
    },
    /// "Generate next" from the list of issues (items 15 and 16).
    Generate {
        /// The subscription.
        subscription: SubscriptionId,
        /// What happens to the expected issue.
        generate: Generate,
        /// Issues each new expected one skips (item 10), 0 to 99.
        skipped: u8,
        /// Whether a new expected issue takes the note of the one before (item 20).
        carry_notes: bool,
        /// Today in the library's time zone, for an issue without a date.
        today: Date,
        /// Whether the planned date of each issue it marks, or creates when none is
        /// expected, is today (Koha: `date_received_today`).
        planned_today: bool,
        /// How numbers staff did not type read, for the lists.
        numbering: Box<Numbering>,
        /// When the change is made, for the alerts of new issues it queues
        /// (history-and-alerts.md, item 26); a command logged before the alerts has none,
        /// and none queues no alert.
        #[serde(default)]
        at: Option<Zoned>,
    },
    /// The daily run: marks late every expected issue past its date and grace period, once
    /// a day (late-issues.md, items 1 to 7).
    MarkLate {
        /// Today in the library's time zone.
        today: Date,
        /// Whether each new expected issue takes the note of the late one (receiving.md,
        /// item 20).
        carry_notes: bool,
        /// How numbers staff did not type read, in each language (item 8).
        numbering: Box<LateNumbering>,
    },
    /// Records a claim whose e-mail went: each issue still claimable is counted, dated and
    /// made claimed (late-issues.md, items 13 and 14).
    Claim(Box<ClaimRecord>),
    /// The issues, Item links and lists of one Koha subscription from the switch
    /// (receiving.md, item 24).
    MigrateKoha(Box<crate::koha_migration::KohaIssues>),
}

/// How numbers staff did not type read in one language: the calendar names and the
/// factory patterns' formulas (late-issues.md, item 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageNumbering {
    /// The day, month and season names.
    pub names: NameTable,
    /// Each factory pattern's formula in the language.
    pub formulas: Vec<(FactoryPattern, String)>,
}

/// How numbers staff did not type read, for every subscription the late run may mark: the
/// writer has no language packs (late-issues.md, item 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LateNumbering {
    /// The library's language, for subscriptions that name none.
    pub library: LanguageNumbering,
    /// Each language a subscription may name.
    pub languages: Vec<(SubscriptionLanguage, LanguageNumbering)>,
}

impl LateNumbering {
    /// The numbering of a subscription in `language` whose pattern is the factory row
    /// `factory` with its formula untouched, or none for a pattern the library wrote.
    #[must_use]
    pub fn numbering(
        &self,
        language: Option<SubscriptionLanguage>,
        factory: Option<FactoryPattern>,
    ) -> Numbering {
        let pack = language
            .and_then(|wanted| {
                self.languages
                    .iter()
                    .find(|(language, _)| *language == wanted)
                    .map(|(_, pack)| pack)
            })
            .unwrap_or(&self.library);
        Numbering {
            names: pack.names.clone(),
            factory_formula: factory.and_then(|wanted| {
                pack.formulas
                    .iter()
                    .find(|(factory, _)| *factory == wanted)
                    .map(|(_, formula)| formula.clone())
            }),
        }
    }
}

/// What one late run did (late-issues.md, items 3, 4 and 7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LateRun {
    /// Whether this was the day's first run; later ones mark nothing.
    pub ran: bool,
    /// The issues marked late, by subscription.
    pub marked: Vec<(SubscriptionId, IssueId)>,
    /// Subscriptions whose issue could not be marked, left as they were.
    pub failed: Vec<SubscriptionId>,
}

impl IssueCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Change { .. } => "serial_issues.change",
            Self::Add { .. } => "serial_issues.add",
            Self::Delete { .. } => "serial_issues.delete",
            Self::Generate { .. } => "serial_issues.generate",
            Self::MarkLate { .. } => "serial_issues.mark_late",
            Self::Claim(_) => "serial_issues.claim",
            Self::MigrateKoha(_) => "serial_issues.migrate_koha",
        }
    }

    /// Whether the command deletes Items, which needs the catalog's permission too
    /// (item 14).
    #[must_use]
    pub const fn deletes_items(&self) -> bool {
        matches!(
            self,
            Self::Delete {
                with_items: true,
                ..
            }
        )
    }
}

/// What a successful issue command returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueOutput {
    /// The issues changed; `next` is the expected issue the change created, if any.
    Changed {
        /// The new expected issue.
        next: Option<IssueId>,
        /// The issue the change added, if it added one.
        added: Option<IssueId>,
        /// The Items made for arrived issues, and the copies whose barcode was taken.
        items: MadeItems,
    },
    /// The unexpected issue was added.
    Added {
        /// Which issue.
        id: IssueId,
    },
    /// The issues were deleted; `next` is the expected issue that replaced a deleted one.
    Deleted {
        /// The new expected issue.
        next: Option<IssueId>,
        /// What happened to each of their Items, when they went too (item 14).
        items: Vec<DeletedOutcome>,
    },
    /// "Generate next" ran; `next` is the expected issue now.
    Generated {
        /// The expected issue.
        next: IssueId,
    },
    /// The late run ran (late-issues.md).
    MarkedLate(LateRun),
    /// A claim was recorded (late-issues.md, item 14).
    Claimed(ClaimRecorded),
    /// A Koha subscription's issues came, or were found again (receiving.md, item 24).
    Switched(IssuesSwitched),
}

/// What the switch did with one Koha subscription's issues (receiving.md, items 24.3 and
/// 24.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssuesSwitched {
    /// Whether an earlier switch already gave the subscription its issues, left as they
    /// are.
    pub again: bool,
    /// The issues written.
    pub written: usize,
    /// The Items linked to their issue.
    pub linked: usize,
    /// The `itemnumber`s of Items the switch did not bring, so left unlinked.
    pub unlinked: Vec<u64>,
}

/// Every reason to refuse one issue's edit (item 5); `issue` is none for a new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueReasons {
    /// The issue, or none for an added one.
    pub issue: Option<IssueId>,
    /// Why.
    pub reasons: Vec<ChangeRefusal>,
}

/// Why an issue command was refused (items 5 and 17).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IssueRefusal {
    /// No such subscription.
    #[error("no such subscription")]
    UnknownSubscription,
    /// The subscription is closed (item 17).
    #[error("the subscription is closed")]
    Closed,
    /// No such issue in the subscription.
    #[error("no such issue")]
    UnknownIssue(IssueId),
    /// Someone changed the issue since it was read (item 5.4).
    #[error("the issue changed meanwhile")]
    Stale(IssueId),
    /// The change lists the same issue twice.
    #[error("the change lists an issue twice")]
    Repeated(IssueId),
    /// It is of a branch where the account does not work, and the library keeps each branch
    /// apart (staff-profiles.md, item 42e).
    #[error("the subscription belongs to a branch where this account does not work")]
    OtherBranch,
    /// The change lists no issue.
    #[error("the change lists no issue")]
    Empty,
    /// More skipped issues than [`elzevir_domain::serial::receiving::MAX_SKIPPED`].
    #[error("too many skipped issues")]
    TooManySkipped,
    /// "Generate next" asked for no issue or more than
    /// [`elzevir_domain::serial::receiving::MAX_SKIPPED`].
    #[error("generate 1 to 99 issues")]
    BadCount,
    /// An issue would become expected while another is (item 5.5); `issue` is none for an
    /// added one.
    #[error("another issue is expected")]
    AnotherExpected(Option<IssueId>),
    /// Edits the domain refuses, every reason of every issue (item 5).
    #[error("the issues need changes")]
    Invalid(Vec<IssueReasons>),
    /// Item blocks that cannot make Items, every reason of every block (item 22.3).
    #[error("the Items of the issues need changes")]
    Items(Vec<ItemsReasons>),
    /// A claim that cannot be sent or recorded (late-issues.md, items 12 and 16).
    #[error(transparent)]
    Claim(ClaimRefusal),
}

impl IssueRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownSubscription => "issue-unknown-subscription",
            Self::Closed => "issue-subscription-closed",
            Self::UnknownIssue(_) => "issue-unknown",
            Self::Stale(_) => "issue-stale",
            Self::Repeated(_) => "issue-repeated",
            Self::OtherBranch => "subscription-other-branch",
            Self::Empty => "issue-none-listed",
            Self::TooManySkipped => "issue-too-many-skipped",
            Self::BadCount => "issue-bad-count",
            Self::AnotherExpected(_) => "issue-another-expected",
            Self::Invalid(_) => "issue-invalid",
            Self::Items(_) => "issue-items-invalid",
            Self::Claim(refusal) => refusal.message_key(),
        }
    }
}

/// An issue read or change failed or was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IssuesError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] IssueRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("issues unavailable: {0}")]
    Unavailable(String),
}

/// A subscription's issues, read and changed.
pub trait SerialIssues: Send + Sync {
    /// The issues of `subscription`, newest first: by published date, then planned date,
    /// an issue without either first, then by most recently made.
    ///
    /// # Errors
    /// [`IssuesError::Unavailable`] when storage fails.
    fn issues(&self, subscription: SubscriptionId) -> Result<Vec<Issue>, IssuesError>;

    /// The Items made from each of `issues`, with the issue, in the order of `issues` and
    /// then as they were made, at most `each` of one issue
    /// (docs/specs/interface/relation-map.md, item 13).
    ///
    /// # Errors
    /// [`IssuesError::Unavailable`] when storage fails.
    fn items_made(
        &self,
        issues: &[IssueId],
        each: u32,
    ) -> Result<Vec<(IssueId, ItemName)>, IssuesError>;

    /// The received and missing lists of `subscription` (item 9), empty when none was kept.
    ///
    /// # Errors
    /// [`IssuesError::Unavailable`] when storage fails.
    fn history(&self, subscription: SubscriptionId) -> Result<HistoryLists, IssuesError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`IssuesError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: IssueCommand,
    ) -> Result<IssueOutput, IssuesError>;
}
