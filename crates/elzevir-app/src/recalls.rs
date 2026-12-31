// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking for a loan to be returned sooner, for a hold that waits
//! (docs/specs/circulation/recall.md; ADR 0042).

use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::recall::RecallRefusal;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

/// Identifies a loan, as the recall names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LoanId(pub i64);

/// A hold asks for the loan it was shown to be returned sooner (item 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskRecall {
    /// The hold.
    pub hold: HoldId,
    /// The loan the page showed; another one in its place refuses.
    pub loan: LoanId,
    /// The due date the loan had on the page.
    pub due: Zoned,
    /// Now.
    pub at: Zoned,
    /// The patron who asks for their own hold; `None` when the staff ask (item 32).
    #[serde(default)]
    pub patron: Option<PatronId>,
}

/// A write about recalls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecallCommand {
    /// Asks for a loan to be returned sooner.
    Ask(AskRecall),
    /// Takes the request of a hold back; the due date stays as it is (item 15).
    Withdraw(HoldId),
    /// The patron takes the request of their own hold back (item 32).
    OwnWithdraw {
        /// The hold.
        hold: HoldId,
        /// Whose it is; `None` once the history forgot them.
        patron: Option<PatronId>,
    },
}

impl RecallCommand {
    /// The kind of the write in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Ask(_) => "recalls.ask",
            Self::Withdraw(_) | Self::OwnWithdraw { .. } => "recalls.withdraw",
        }
    }

    /// The hold it is about.
    #[must_use]
    pub const fn hold(&self) -> HoldId {
        match self {
            Self::Ask(asked) => asked.hold,
            Self::Withdraw(hold) | Self::OwnWithdraw { hold, .. } => *hold,
        }
    }

    /// The patron who does it for their own hold; `None` when the staff do.
    #[must_use]
    pub const fn by_patron(&self) -> Option<PatronId> {
        match self {
            Self::Ask(asked) => asked.patron,
            Self::Withdraw(_) => None,
            Self::OwnWithdraw { patron, .. } => *patron,
        }
    }
}

/// What a recall would do, before anybody confirms it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallPreview {
    /// The hold.
    pub hold: HoldId,
    /// The title.
    pub title: String,
    /// Its Instance.
    pub instance: InstanceId,
    /// The Item on loan, by its barcode.
    pub barcode: String,
    /// Its loan.
    pub loan: LoanId,
    /// When the loan is due.
    pub due: Zoned,
    /// The sooner due date; `None` when the loan is already due by then.
    pub sooner: Option<Zoned>,
    /// How many holds the one that recalls passes, to be the first (item 9).
    pub passes: usize,
}

/// What a write about recalls did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecallDone {
    /// Whose hold it is.
    pub patron: PatronId,
    /// Who has the Item.
    pub borrower: PatronId,
    /// The Item.
    pub item: ItemId,
    /// When the loan was due before.
    pub before: Zoned,
    /// When it is due now.
    pub due: Zoned,
    /// The holds the one that recalls passed.
    pub passed: Vec<HoldId>,
    /// Whether a message goes to the borrower (item 28).
    pub told: bool,
}

/// An open recall (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRecall {
    /// The hold.
    pub hold: HoldId,
    /// The loan.
    pub loan: LoanId,
    /// The title.
    pub title: String,
    /// Its Instance.
    pub instance: InstanceId,
    /// The Item on loan.
    pub barcode: String,
    /// When it is due.
    pub due: Zoned,
    /// When it was due before the recall.
    pub before: Zoned,
    /// When it was asked for.
    pub asked_at: Zoned,
}

/// What the page of a hold says of its recall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecallOfHold {
    /// It is open.
    Open(OpenRecall),
    /// It may be asked for.
    Possible(RecallPreview),
    /// It may not.
    Refused {
        /// The title.
        title: String,
        /// Its Instance.
        instance: InstanceId,
        /// Why.
        refusal: RecallRefusal,
    },
}

/// Where a hold of a queue stands about asking for a loan to be returned sooner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowRecall {
    /// Its turn to ask came; the page of the recall says whether the rules allow it.
    Offered,
    /// It asked, for a loan due then.
    Asked(Zoned),
}

/// Why a write about recalls was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecallRefused {
    /// The rules of the recall refuse it.
    #[error(transparent)]
    Rules(#[from] RecallRefusal),
    /// The loan or its due date changed since the page showed it.
    #[error("the loan changed since it was shown")]
    Changed,
    /// The hold has no open recall.
    #[error("the hold has no open recall")]
    NoRecall,
}

impl RecallRefused {
    /// The Fluent key of the refusal.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Changed => "recall-error-changed",
            Self::NoRecall => "recall-error-none",
            Self::Rules(refusal) => match refusal {
                RecallRefusal::NotInQueue => "recall-error-not-in-queue",
                RecallRefusal::NotNow => "recall-error-not-now",
                RecallRefusal::NotAllowed { .. } => "recall-error-not-allowed",
                RecallRefusal::TooMany { .. } => "recall-error-too-many",
                RecallRefusal::TooManyOnRecord { .. } => "recall-error-too-many-title",
                RecallRefusal::OnShelf { .. } => "recall-error-on-shelf",
                RecallRefusal::NothingOnLoan => "recall-error-nothing-out",
                RecallRefusal::AlreadyRecalled => "recall-error-already",
                RecallRefusal::NotFirst { .. } => "recall-error-not-first",
            },
        }
    }
}
