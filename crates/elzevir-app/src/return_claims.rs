// SPDX-License-Identifier: GPL-3.0-or-later
//! Claims of patrons who say a book on loan was already returned
//! (docs/specs/circulation/return-claims.md).

use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_domain::return_claim::{ClaimCharge, ClaimOutcome};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::circulation_rules::CirculationDeskError;
use crate::item_status::LostFound;
use crate::loans::LoanId;

/// Most characters of the note of a claim.
pub const MAX_NOTE_CHARS: usize = 1_000;

/// A claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReturnClaimId(pub i64);

/// Opens a claim on a loan (items 1 to 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeClaim {
    /// Whose loan the page showed; another patron's loan is refused.
    pub patron: PatronId,
    /// The loan.
    pub loan: LoanId,
    /// The Item the page showed.
    pub item: ItemId,
    /// What the staff wrote about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Charge the patron for the loss, heard only when the library's choice is to ask.
    #[serde(default)]
    pub charge: bool,
    /// Give back an earlier charge for the loss of this Item (item 7).
    #[serde(default)]
    pub give_back: bool,
    /// The desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

impl MakeClaim {
    /// The note as stored: trimmed, and none when empty.
    ///
    /// # Errors
    ///
    /// [`ReturnClaimRefusal::NoteTooLong`].
    pub fn checked_note(&self) -> Result<Option<&str>, ReturnClaimRefusal> {
        let Some(note) = self.note.as_deref().map(str::trim) else {
            return Ok(None);
        };
        let length = note.chars().count();
        if length > MAX_NOTE_CHARS {
            return Err(ReturnClaimRefusal::NoteTooLong { length });
        }
        Ok(Some(note).filter(|note| !note.is_empty()))
    }
}

/// How the staff settle a claim by hand. Finding the Item settles it by itself (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimSettlement {
    /// The Item is given up (item 11).
    Lost {
        /// The lost status it gets.
        status: i64,
    },
    /// The claim was recorded by mistake (item 14).
    Withdrawn,
    /// The Item found was brought by the patron (item 10): only of a claim already found.
    BroughtByPatron,
}

/// Settles a claim by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleClaim {
    /// Whose claim the page showed.
    pub patron: PatronId,
    /// The claim.
    pub claim: ReturnClaimId,
    /// The Item the page showed.
    pub item: ItemId,
    /// How.
    pub how: ClaimSettlement,
    /// The desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What the staff do with claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnClaimCommand {
    /// Opens one.
    Make(MakeClaim),
    /// Settles one.
    Settle(SettleClaim),
}

impl ReturnClaimCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Make(_) => "circ.claim_returned",
            Self::Settle(_) => "circ.settle_return_claim",
        }
    }

    /// The desk that sends it.
    #[must_use]
    pub const fn desk(&self) -> BranchId {
        match self {
            Self::Make(make) => make.desk,
            Self::Settle(settle) => settle.desk,
        }
    }

    /// The patron and the Item the claim is about.
    #[must_use]
    pub const fn about(&self) -> (PatronId, ItemId) {
        match self {
            Self::Make(make) => (make.patron, make.item),
            Self::Settle(settle) => (settle.patron, settle.item),
        }
    }
}

/// What a claim, or settling one, did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimDone {
    /// The claim.
    pub claim: ReturnClaimId,
    /// What the patron was charged.
    pub charged: Vec<(DebitType, Money)>,
    /// What was forgiven of the overdue fine, when the library forgives it at a loss.
    pub forgiven: Option<Money>,
    /// What was given back.
    pub given_back: LostFound,
}

/// Why a claim, or settling one, was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReturnClaimRefusal {
    /// The patron has no such loan: it ended meanwhile, or never was.
    #[error("the patron has no such loan")]
    NotOnLoan,
    /// The loan already has a claim (item 1).
    #[error("the loan has a claim since {on}")]
    AlreadyClaimed {
        /// The day it was made.
        on: Date,
    },
    /// The note is longer than [`MAX_NOTE_CHARS`].
    #[error("the note has {length} characters, more than {MAX_NOTE_CHARS}")]
    NoteTooLong {
        /// How many characters it has.
        length: usize,
    },
    /// The patron has no such claim.
    #[error("the patron has no such claim")]
    UnknownClaim,
    /// The claim is not in the state this settlement asks for: somebody settled it, or the
    /// Item turned up, meanwhile.
    #[error("the claim was already settled, or is still open")]
    Stale {
        /// How it was settled, if it was.
        outcome: Option<ClaimOutcome>,
    },
}

impl ReturnClaimRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NotOnLoan => "return-claim-error-loan",
            Self::AlreadyClaimed { .. } => "return-claim-error-claimed",
            Self::NoteTooLong { .. } => "return-claim-error-note",
            Self::UnknownClaim => "return-claim-error-unknown",
            Self::Stale { outcome: None } => "return-claim-error-open",
            Self::Stale { outcome: Some(_) } => "return-claim-error-settled",
        }
    }
}

/// The book a claim or a loan is about, as the staff recognize it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimedBook {
    /// The title of the Item's Instance.
    pub title: String,
    /// The Item's barcode, when it has one.
    pub barcode: Option<String>,
    /// The Item's call number, when it has one.
    pub call_number: Option<String>,
}

/// A loan that may be claimed: open, and with no claim but a withdrawn one (item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimableLoan {
    /// Which.
    pub loan: LoanId,
    /// Its Item.
    pub item: ItemId,
    /// The book.
    pub book: ClaimedBook,
    /// When it is due.
    pub due: Zoned,
    /// Whether the patron was already charged for its loss, which the claim may give back
    /// (item 7).
    pub charged: bool,
}

/// What the library chose about claims (item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimChoices {
    /// Whether a claim charges for the loss.
    pub charge: ClaimCharge,
    /// Whether the library charges for a lost Item at all (lost-items.md, item 4).
    pub charges_losses: bool,
    /// The lost status a claimed Item gets.
    pub status: i64,
    /// The record warns above this many claims (item 15).
    pub warning_threshold: u32,
    /// The days an open claim waits before the Item is given up; 0 for no term (item 12).
    pub term_days: u32,
}

/// What the hourly run has to do about claims (items 12 and 16).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClaimsDue {
    /// The claims whose term is over, each to be given up by its own command, so that the
    /// History of the patron and of the Item tell it.
    pub lost: Vec<SettleClaim>,
    /// How many settled claims are past the days they are kept.
    pub old: usize,
}

/// The lost status of an Item whose claim reached its term: the first of the lost statuses,
/// "Lost" in a new Koha and in a new library.
pub const TERM_LOST_STATUS: i64 = 1;

/// A claim, as the patron record and the shelf list show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnClaim {
    /// Which.
    pub id: ReturnClaimId,
    /// Whose.
    pub patron: PatronId,
    /// The Item.
    pub item: ItemId,
    /// The book; `None` once the Item was deleted.
    pub book: Option<ClaimedBook>,
    /// The loan.
    pub loan: LoanId,
    /// Whether the loan is still open.
    pub on_loan: bool,
    /// Whether the claim charged the patron for the loss.
    pub charged: bool,
    /// When it was made.
    pub made: Zoned,
    /// What the staff wrote.
    pub note: Option<String>,
    /// How it was settled and when, if it was.
    pub settled: Option<(ClaimOutcome, Zoned)>,
    /// When an Item given up turned up (item 13).
    pub found: Option<Zoned>,
}

/// Rows of a page of the books to look for.
pub const LOOKED_FOR_PER_PAGE: usize = 50;

/// An Item somebody says is back, to be looked for on the shelves. It says nothing of whose
/// loan it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookedFor {
    /// The claim.
    pub claim: ReturnClaimId,
    /// The book.
    pub book: ClaimedBook,
    /// Its shelving location, when it has one.
    pub location: Option<String>,
    /// When the claim was made.
    pub made: Zoned,
}

/// A page of the books to look for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LookedForPage {
    /// How many there are in all.
    pub total: u64,
    /// Those of the page.
    pub rows: Vec<LookedFor>,
}

/// Reads the claims.
pub trait ReturnClaimReader: Send + Sync {
    /// The claims of a patron, newest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn return_claims(&self, patron: PatronId) -> Result<Vec<ReturnClaim>, CirculationDeskError>;

    /// The patron's loans that may be claimed, the oldest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn claimable_loans(&self, patron: PatronId)
    -> Result<Vec<ClaimableLoan>, CirculationDeskError>;

    /// The Items of open claims that should be at `branch`, or at any branch, in the order
    /// of the shelves: location by location, then by call number (item 27).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn looked_for(
        &self,
        branch: Option<BranchId>,
        page: usize,
    ) -> Result<LookedForPage, CirculationDeskError>;

    /// What the library chose about claims.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn claim_choices(&self) -> Result<ClaimChoices, CirculationDeskError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(note: Option<&str>) -> MakeClaim {
        MakeClaim {
            patron: PatronId(1),
            loan: LoanId(2),
            item: ItemId(3),
            note: note.map(str::to_owned),
            charge: false,
            give_back: false,
            desk: BranchId(1),
            at: "2026-12-23T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        }
    }

    #[test]
    fn a_note_is_trimmed_and_one_with_nothing_in_it_is_none() {
        assert_eq!(make(None).checked_note(), Ok(None));
        assert_eq!(make(Some("  \n")).checked_note(), Ok(None));
        assert_eq!(
            make(Some(" On Monday ")).checked_note(),
            Ok(Some("On Monday"))
        );
        assert!(
            make(Some(&"é".repeat(MAX_NOTE_CHARS)))
                .checked_note()
                .is_ok()
        );
        assert_eq!(
            make(Some(&"é".repeat(MAX_NOTE_CHARS + 1))).checked_note(),
            Err(ReturnClaimRefusal::NoteTooLong {
                length: MAX_NOTE_CHARS + 1
            })
        );
    }
}
