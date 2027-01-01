// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a checkout made by mistake: the loan, the Item, the borrower's hold and the
//! statistics as if it had not been made ([ADR 0024](../../../docs/adr/0024-undoing-a-checkout.md);
//! docs/specs/circulation/checkout.md, items 38 to 43).

use elzevir_domain::catalog::{BranchId, InstanceId, SublocationId, WorkId};
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

use crate::desk_exceptions::{DeskException, DeskExceptionRefusal};
use crate::loans::LoanId;
use crate::return_claims::ReturnClaimId;

/// What a checkout found and changed, so that undoing it can put it back (item 40). The
/// checkout answers with it, and whoever may offer the undo keeps it: nothing of it is
/// stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeforeCheckout {
    /// The branch that held the Item.
    pub holding_branch: BranchId,
    /// The Item's lost status, which a checkout clears (0 is none).
    pub lost: i64,
    /// Since when it was lost, as stored.
    pub lost_on: Option<String>,
    /// Whether finding the lost Item gave money back or charged a fine: such a checkout is
    /// not undone (item 41).
    pub settled: bool,
    /// The day of the patron's latest checkout before this one, as stored.
    pub last_issued_on: Option<String>,
    /// The borrower's hold the checkout filled.
    pub hold: Option<Box<FilledHold>>,
    /// The status and the location, which the library's rules may change at a checkout.
    #[serde(default)]
    pub stood: Stood,
    /// The hold of someone else the Item was set aside for, as it was: the checkout put it
    /// back at the head of the queue (docs/specs/circulation/holds.md, item 16a).
    #[serde(default)]
    pub put_back: Option<Box<FilledHold>>,
    /// The transfer of the Item that the checkout ended
    /// (docs/specs/circulation/transfers.md, item 8a).
    #[serde(default)]
    pub transfer: Option<i64>,
    /// What the loss of the Item had left open, which the checkout closed without a credit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<Box<OpenLoss>>,
    /// The patron's on-site loan of the Item that became this one
    /// (docs/specs/circulation/checkout.md, item 23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_site: Option<EndedOnSite>,
}

/// The charges and the claim of a loss before the Item was found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenLoss {
    /// The charges not yet settled by a finding.
    pub charges: Vec<OpenCharge>,
    /// The claim that the Item had been returned, and whether it was still open.
    pub claim: Option<(ReturnClaimId, bool)>,
}

/// A charge of a loss, as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenCharge {
    /// Its `account_lines.id`.
    pub line: i64,
    /// Its status.
    pub status: Option<String>,
    /// When it last changed.
    pub updated_at: String,
}

/// An on-site loan that a checkout ended, which stays among the returned ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndedOnSite {
    /// The loan.
    pub loan: LoanId,
    /// Whether it would renew itself.
    pub auto_renew: bool,
    /// Whether the checkout notice that had not gone out named it.
    pub in_notice: bool,
    /// Whether it was late: its end charged or suspended as the rules say, so the checkout is not
    /// undone (item 41).
    pub late: bool,
}

/// The status of an Item and where it stood, which the rules of the desk change (lost-items.md)
/// and an undone checkout gives back (docs/specs/circulation/checkout.md, item 40).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stood {
    /// Its not-for-loan status (0 is none).
    pub not_for_loan: i64,
    /// Its location.
    pub at: Option<SublocationId>,
    /// Whether it was only passing through that location.
    pub passing: bool,
    /// Its own location, while it passes through another.
    pub own: Option<SublocationId>,
}

/// A hold a checkout filled, whole, with the row of the ended holds it became.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilledHold {
    /// Which hold.
    pub id: HoldId,
    /// Its row among the ended holds; 0 for one that did not end.
    pub ended: i64,
    /// The Instance it is for.
    pub instance: i64,
    /// The Item it asked for or was set aside, if any.
    pub item: Option<i64>,
    /// Where the patron wanted to pick it up.
    pub pickup: BranchId,
    /// Its place in the queue (0 once set aside).
    pub priority: i64,
    /// The day it was placed for, as stored.
    pub placed_on: String,
    /// When it was placed, as stored.
    pub created_at: String,
    /// Whether it asked for that one Item.
    pub item_level: bool,
    /// Koha's `found`: `W` waiting, `T` in transit, or still in the queue.
    pub found: Option<String>,
    /// Since when it waited for pickup, as stored.
    pub waiting_since: Option<String>,
    /// Its last day for pickup, as stored.
    pub expires_on: Option<String>,
    /// Whether it was suspended.
    pub suspended: bool,
    /// Until when it was suspended, as stored.
    pub suspended_until: Option<String>,
    /// The channel it was placed through, as stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<i64>,
    /// The day it starts on, when it is for a later day, as stored.
    #[serde(default)]
    pub starts_on: Option<String>,
    /// The last day the patron wants it, as stored.
    #[serde(default)]
    pub wanted_until: Option<String>,
    /// The note on it.
    #[serde(default)]
    pub note: Option<String>,
    /// The day the run gave it the Item of an expired hold, as stored.
    #[serde(default)]
    pub passed_on: Option<String>,
    /// The desk of the branch it waited at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_desk: Option<i64>,
    /// The volume it asked for (volume-holds.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    /// The loan it asked to be returned sooner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recall: Option<FilledRecall>,
    /// The request it was part of, whose other holds the checkout ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<FilledRequest>,
}

/// The recall a hold had made (docs/specs/circulation/recall.md), as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilledRecall {
    /// The loan.
    pub loan: i64,
    /// When it was asked for.
    pub asked_at: String,
    /// When the loan was due before.
    pub due_before: String,
}

/// A request for any edition that a checkout met (docs/specs/circulation/any-edition.md,
/// item 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilledRequest {
    /// The Work, unless it came from another system.
    pub work: Option<WorkId>,
    /// The day it was placed, as stored.
    pub placed_on: String,
    /// Its holds on the other editions, as they were.
    pub others: Vec<FilledHold>,
    /// The editions the patron had taken out of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taken_out: Vec<InstanceId>,
}

/// A request to undo a checkout, from the desk only (item 38).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoCheckout {
    /// Who borrowed.
    pub patron: PatronId,
    /// The branch of the desk that undoes, which the account must reach.
    pub desk: BranchId,
    /// The Item's barcode.
    pub barcode: String,
    /// The loan the checkout made.
    pub loan: LoanId,
    /// What the checkout found.
    pub before: BeforeCheckout,
    /// Why, from the reasons of the desk exceptions (item 39).
    pub reason: DeskException,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// A checkout that was undone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckoutUndone {
    /// The borrower's hold that is back in the queue or waiting for pickup.
    pub hold: Option<HoldId>,
    /// The hold of someone else that has the Item set aside again.
    pub aside_again: Option<HoldId>,
    /// Whether the on-site loan that the checkout ended is open again.
    pub on_site_again: bool,
}

/// What happened to a loan or its Item after the checkout, which leaves the check-in as the
/// only way back (item 41).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HappenedSince {
    /// The loan was renewed, or the automatic renewal already tried.
    Renewed,
    /// A fine or a fee of the loan is on the account.
    Charged,
    /// A notice about the due date went to the patron.
    Noticed,
    /// Another operation was made on the Item.
    ItemChanged,
}

/// Why a checkout was not undone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UndoRefusal {
    /// The loan is not open any more: it was returned, or already undone.
    #[error("the loan is not open")]
    NotOnLoan,
    /// Something else happened after the checkout.
    #[error("something else happened after the checkout")]
    Happened(HappenedSince),
    /// The checkout found a lost Item and settled its charges.
    #[error("the checkout settled the charges of a lost item")]
    LossSettled,
    /// The checkout ended a late on-site loan of the patron, with what the rules do about it.
    #[error("the checkout ended a late on-site loan")]
    OnSiteLate,
    /// The account did not make the checkout and lacks the desk exception permission.
    #[error("only who lent, or an account with the desk exception permission, undoes it")]
    NotPermitted,
    /// The reason was refused.
    #[error(transparent)]
    Reason(#[from] DeskExceptionRefusal),
}

impl UndoRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NotOnLoan => "undo-checkout-error-not-on-loan",
            Self::Happened(HappenedSince::Renewed) => "undo-checkout-error-renewed",
            Self::Happened(HappenedSince::Charged) => "undo-checkout-error-charged",
            Self::Happened(HappenedSince::Noticed) => "undo-checkout-error-noticed",
            Self::Happened(HappenedSince::ItemChanged) => "undo-checkout-error-item-changed",
            Self::LossSettled => "undo-checkout-error-loss-settled",
            Self::OnSiteLate => "undo-checkout-error-on-site-late",
            Self::NotPermitted => "undo-checkout-error-not-permitted",
            Self::Reason(DeskExceptionRefusal::ReasonRequired) => "undo-checkout-error-reason",
            Self::Reason(DeskExceptionRefusal::NoteRequired) => "undo-checkout-error-note",
            Self::Reason(refusal) => refusal.message_key(),
        }
    }
}
