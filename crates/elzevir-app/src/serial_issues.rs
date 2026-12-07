// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving a subscription's issues (docs/specs/serials/receiving.md, items 4 to 17).

use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::receiving::{ChangeRefusal, HistoryLists, IssueEdit, IssueState};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::subscriptions::SubscriptionId;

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
}

/// One issue of a change (item 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueChange {
    /// The issue.
    pub issue: IssueId,
    /// The version the person read.
    pub row_version: i64,
    /// What it becomes.
    pub edit: IssueEdit,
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
    },
    /// Adds an issue the subscription did not expect (item 12).
    Add {
        /// The subscription.
        subscription: SubscriptionId,
        /// The issue.
        edit: IssueEdit,
    },
}

impl IssueCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Change { .. } => "serial_issues.change",
            Self::Add { .. } => "serial_issues.add",
        }
    }
}

/// What a successful issue command returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueOutput {
    /// The issues changed; `next` is the expected issue the change created, if any.
    Changed {
        /// The new expected issue.
        next: Option<IssueId>,
    },
    /// The unexpected issue was added.
    Added {
        /// Which issue.
        id: IssueId,
    },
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
    /// The change lists no issue.
    #[error("the change lists no issue")]
    Empty,
    /// More skipped issues than [`elzevir_domain::serial::receiving::MAX_SKIPPED`].
    #[error("too many skipped issues")]
    TooManySkipped,
    /// An issue would become expected while another is (item 5.5); `issue` is none for an
    /// added one.
    #[error("another issue is expected")]
    AnotherExpected(Option<IssueId>),
    /// Edits the domain refuses, every reason of every issue (item 5).
    #[error("the issues need changes")]
    Invalid(Vec<IssueReasons>),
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
            Self::Empty => "issue-none-listed",
            Self::TooManySkipped => "issue-too-many-skipped",
            Self::AnotherExpected(_) => "issue-another-expected",
            Self::Invalid(_) => "issue-invalid",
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
