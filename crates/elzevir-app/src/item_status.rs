// SPDX-License-Identifier: GPL-3.0-or-later
//! The statuses that take an Item out of circulation, their names, and changing them at
//! the desk (docs/specs/circulation/lost-items.md, part a).

use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::withdrawal::WithdrawalBlock;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

/// Highest number a status takes (item 2).
pub const MAX_STATUS_NUMBER: i64 = 99;
/// Longest name of a status number (item 2).
pub const MAX_STATUS_LABEL: usize = 80;

/// A kind of status an Item has (items 1 and 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StatusKind {
    /// Lost (Koha: `itemlost`, authorised values `LOST`).
    Lost,
    /// Damaged (Koha: `damaged`, `DAMAGED`).
    Damaged,
    /// Withdrawn (Koha: `withdrawn`, `WITHDRAWN`).
    Withdrawn,
    /// Not for loan (Koha: `notforloan`, `NOT_LOAN`); named here, changed in the catalog.
    NotForLoan,
    /// Restricted (Koha: `restricted`, `RESTRICTED`); named here, changed in the catalog.
    Restricted,
}

impl StatusKind {
    /// Every kind, in the order the pages list them.
    pub const ALL: [Self; 5] = [
        Self::Lost,
        Self::Damaged,
        Self::Withdrawn,
        Self::NotForLoan,
        Self::Restricted,
    ];

    /// The kinds that an inventory counts by and that a rule of renewal names, as in Koha.
    pub const IN_RULES: [Self; 4] = [Self::Lost, Self::Damaged, Self::Withdrawn, Self::NotForLoan];

    /// The kinds the desk changes (item 3).
    pub const AT_THE_DESK: [Self; 3] = [Self::Lost, Self::Damaged, Self::Withdrawn];

    /// The stored code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Lost => "lost",
            Self::Damaged => "damaged",
            Self::Withdrawn => "withdrawn",
            Self::NotForLoan => "not_for_loan",
            Self::Restricted => "restricted",
        }
    }

    /// The kind a stored code names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// The name a library gives one status number (item 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusName {
    /// The kind.
    pub kind: StatusKind,
    /// The number, from 1 to [`MAX_STATUS_NUMBER`].
    pub number: i64,
    /// The name, 1 to [`MAX_STATUS_LABEL`] characters.
    pub label: String,
}

/// A change to the status names (item 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusNameChange {
    /// Names a number, or renames it.
    Set(StatusName),
    /// Removes a name; the number keeps its generic name.
    Remove {
        /// The kind.
        kind: StatusKind,
        /// The number.
        number: i64,
    },
}

/// Changes one status of an Item at the desk (items 3 to 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStatusChange {
    /// The Item.
    pub item: ItemId,
    /// Which status; one of [`StatusKind::AT_THE_DESK`].
    pub kind: StatusKind,
    /// The number the page showed, so that a change made meanwhile is not lost.
    pub from: i64,
    /// The new number, 0 or a status number.
    pub to: i64,
    /// The branch of who changes it, whose rules charge or give back where the network chose
    /// so (docs/specs/circulation/branch-rules.md, item 9). `None` when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<BranchId>,
    /// What the desk says that the lost Item is worth, when neither it nor its policy has a
    /// replacement price (item 4b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Money>,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// Why a loss did not charge the replacement of the Item (item 4b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotCharged {
    /// Neither the Item nor its policy has a replacement price, and the desk gave none.
    NoPrice {
        /// What the Item cost, when that is known.
        bought_for: Option<Money>,
    },
    /// The library chose not to charge a loss (`circulation.debt.charge_lost_items`).
    ByChoice,
    /// This loan was already charged for it.
    Already,
}

/// What finding a lost Item did to the charges of its loss (items 9 to 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LostFound {
    /// The replacement price given back (`LOST_FOUND`).
    pub lost_refunded: Option<Money>,
    /// The processing fee given back (`PROCESSING_FOUND`).
    pub processing_refunded: Option<Money>,
    /// The fine stopped by the loss counts again (`restore`).
    pub restored: bool,
    /// The fine of the last loan charged up to the return (`charge`).
    pub charged: Option<Money>,
    /// Why nothing was given back, when a term of the library kept a charge (item 16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_refund: Option<NoRefund>,
    /// How much of the charge the patron had settled without money, with another copy or a
    /// compensation. It is not given back by itself: the staff decide (item 11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_kind: Option<Money>,
    /// How much of what the patron owes the refunds paid, when the library uses credits by
    /// itself (account.md, item 40).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits_used: Option<Money>,
    /// How many late loans were renewed because the refunds paid their fine
    /// (docs/specs/circulation/renewal.md, item 6d).
    #[serde(default, skip_serializing_if = "none_renewed")]
    pub renewed: u32,
}

/// Whether the refunds renewed no loan, which the history then leaves out.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
const fn none_renewed(renewed: &u32) -> bool {
    *renewed == 0
}

/// The term of the library that kept the charge of a found Item
/// (docs/specs/circulation/lost-items.md, item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoRefund {
    /// The Item came back too late (`circulation.debt.lost_refund_days`).
    CameBackLate {
        /// How many days it was lost.
        days: u32,
        /// The library's term.
        limit: u32,
    },
    /// Its charge was paid too long ago (`circulation.debt.paid_lost_refund_days`).
    PaidLongAgo {
        /// How many days ago.
        days: u32,
        /// The library's term.
        limit: u32,
    },
}

/// What changing a status did.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ItemStatusChanged {
    /// What the patron was charged, when an Item on loan was lost (item 4).
    pub charged: Vec<(DebitType, Money)>,
    /// Why the replacement was not charged, when an Item on loan was lost (item 4b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_charged: Option<NotCharged>,
    /// The overdue fine forgiven, when the library forgives it at the loss (item 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forgiven: Option<Money>,
    /// Whether a loan ended (item 4).
    pub loan_ended: bool,
    /// Whether an open transfer was cancelled (item 4).
    pub transfer_cancelled: bool,
    /// Whether the hold that had the Item went back to the head of the queue, for the Item is
    /// lost, withdrawn or no longer for loan (docs/specs/circulation/holds.md, item 16b).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold_back: bool,
    /// What finding the Item did, when it was lost and is not any more (item 9).
    pub found: LostFound,
}

/// Why a status change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum ItemStatusRefusal {
    /// No Item has this id or barcode.
    #[error("no such item")]
    UnknownItem,
    /// The status changed since the page was shown.
    #[error("the item's status changed meanwhile")]
    Stale,
    /// A number below 0 or above [`MAX_STATUS_NUMBER`], or a kind the desk does not change.
    #[error("not a status number")]
    BadNumber,
    /// What the desk says that the Item is worth is not an amount above zero.
    #[error("the replacement price is not an amount above zero")]
    BadPrice,
    /// A name that is empty or too long.
    #[error("a status name has 1 to 80 characters")]
    BadLabel,
    /// Another number of the same kind has this name.
    #[error("another status has this name")]
    LabelTaken,
    /// The library chose not to withdraw an Item in this situation (item 6).
    #[error("the library withdraws no item in this situation: {}", .0.koha_name())]
    NotWithdrawn(WithdrawalBlock),
    /// The Item is of a branch where the account does not work, and the library keeps the
    /// Items of each branch to who works there (staff-profiles.md, item 42e).
    #[error("the item belongs to a branch where this account does not work")]
    OtherBranch,
}

impl ItemStatusRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownItem => "item-status-error-unknown",
            Self::Stale => "item-status-error-stale",
            Self::BadNumber => "item-status-error-number",
            Self::BadPrice => "item-status-error-price",
            Self::OtherBranch => "item-status-error-other-branch",
            Self::BadLabel => "item-status-error-label",
            Self::LabelTaken => "item-status-error-taken",
            Self::NotWithdrawn(WithdrawalBlock::OnLoan) => "item-status-error-withdraw-on-loan",
            Self::NotWithdrawn(WithdrawalBlock::InTransit) => {
                "item-status-error-withdraw-in-transit"
            }
        }
    }
}

/// The name change as stored: the label trimmed.
///
/// # Errors
///
/// [`ItemStatusRefusal::BadNumber`] or [`ItemStatusRefusal::BadLabel`].
pub fn checked_name(change: &StatusNameChange) -> Result<StatusNameChange, ItemStatusRefusal> {
    let number_ok = |number: i64| (1..=MAX_STATUS_NUMBER).contains(&number);
    match change {
        StatusNameChange::Set(name) => {
            if !number_ok(name.number) {
                return Err(ItemStatusRefusal::BadNumber);
            }
            let label = name.label.trim();
            if label.is_empty() || label.chars().count() > MAX_STATUS_LABEL {
                return Err(ItemStatusRefusal::BadLabel);
            }
            Ok(StatusNameChange::Set(StatusName {
                kind: name.kind,
                number: name.number,
                label: label.to_owned(),
            }))
        }
        StatusNameChange::Remove { kind, number } if number_ok(*number) => {
            Ok(StatusNameChange::Remove {
                kind: *kind,
                number: *number,
            })
        }
        StatusNameChange::Remove { .. } => Err(ItemStatusRefusal::BadNumber),
    }
}

/// Whether the desk may set this status to this number (item 3).
///
/// # Errors
///
/// [`ItemStatusRefusal::BadNumber`].
pub fn checked_change(change: &ItemStatusChange) -> Result<(), ItemStatusRefusal> {
    let at_the_desk = StatusKind::AT_THE_DESK.contains(&change.kind);
    if !at_the_desk || !(0..=MAX_STATUS_NUMBER).contains(&change.to) {
        return Err(ItemStatusRefusal::BadNumber);
    }
    if change.price.is_some_and(|price| price.0 <= 0) {
        return Err(ItemStatusRefusal::BadPrice);
    }
    Ok(())
}

/// One status of an Item, as the desk shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStatusLine {
    /// The kind.
    pub kind: StatusKind,
    /// The number; 0 when the status does not apply.
    pub number: i64,
    /// Since when, when it applies and the moment is known.
    pub since: Option<Zoned>,
}

/// An Item as the status page shows it, without its patron (item 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemAtTheDesk {
    /// The Item.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: String,
    /// The Instance's title.
    pub title: String,
    /// The call number.
    pub call_number: Option<String>,
    /// Where it is.
    pub holding: BranchId,
    /// The branch it belongs to.
    pub home: BranchId,
    /// The name of where it is.
    pub holding_name: String,
    /// When its loan is due, while it is on loan.
    pub due: Option<Zoned>,
    /// Lost, damaged and withdrawn, in that order.
    pub statuses: Vec<ItemStatusLine>,
    /// Why losing it now would not charge its replacement, while it is on loan (item 4b).
    pub not_charged: Option<NotCharged>,
}

/// Who returned an Item, among the last ones the library keeps
/// (docs/specs/circulation/lgpd.md, item 57).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastBorrower {
    /// The patron.
    pub patron: elzevir_domain::patron::PatronId,
    /// The day of the return.
    pub returned: jiff::civil::Date,
}

/// Reads for the status pages.
pub trait ItemStatusDesk: Send + Sync {
    /// Every status name, by kind and number.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn status_names(
        &self,
    ) -> Result<Vec<StatusName>, crate::circulation_rules::CirculationDeskError>;

    /// The rules of the status an Item gets when it passes the desk
    /// (docs/specs/circulation/lost-items.md, item 2a), by moment, policy and status.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn desk_statuses(
        &self,
    ) -> Result<
        Vec<crate::desk_statuses::DeskStatusRule>,
        crate::circulation_rules::CirculationDeskError,
    >;

    /// The statuses below zero whose Items fill no hold (holds.md, item 13), in order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn statuses_without_holds(
        &self,
    ) -> Result<Vec<i64>, crate::circulation_rules::CirculationDeskError>;

    /// The "not for loan" statuses whose Items are read at the library, in order
    /// (docs/specs/opac/search-and-record.md, item 4a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn statuses_read_here(
        &self,
    ) -> Result<Vec<i64>, crate::circulation_rules::CirculationDeskError>;

    /// Who returned the Item last, the latest first, as many as the library keeps now: none
    /// where it keeps none (docs/specs/circulation/lgpd.md, item 57).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn last_borrowers(
        &self,
        item: ItemId,
    ) -> Result<Vec<LastBorrower>, crate::circulation_rules::CirculationDeskError>;

    /// What an Item has when its loan is not renewed (docs/specs/circulation/renewal.md,
    /// item 9b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn no_renewals(
        &self,
    ) -> Result<Vec<crate::no_renewal::NoRenewal>, crate::circulation_rules::CirculationDeskError>;

    /// The rules of where an Item is kept once it passes the desk
    /// (docs/specs/circulation/lost-items.md, item 2b), by branch.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn shelf_rules(
        &self,
    ) -> Result<Vec<crate::shelf_rules::ShelfRule>, crate::circulation_rules::CirculationDeskError>;

    /// The pieces of an Item, `None` when it is not in the catalog
    /// (docs/specs/circulation/kits.md, item 5).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item_pieces(
        &self,
        item: ItemId,
    ) -> Result<Option<crate::kit_pieces::ItemPieces>, crate::circulation_rules::CirculationDeskError>;

    /// A page of the kits with a piece missing (docs/specs/circulation/kits.md, item 11).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn incomplete_kits(
        &self,
        asked: crate::kit_pieces::KitsAsked,
    ) -> Result<crate::kit_pieces::IncompleteKits, crate::circulation_rules::CirculationDeskError>;

    /// The Item with this barcode, if any.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item_at_the_desk(
        &self,
        barcode: &str,
    ) -> Result<Option<ItemAtTheDesk>, crate::circulation_rules::CirculationDeskError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(kind: StatusKind, to: i64) -> ItemStatusChange {
        ItemStatusChange {
            desk: None,
            item: ItemId(1),
            kind,
            from: 0,
            to,
            price: None,
            at: jiff::Timestamp::UNIX_EPOCH.to_zoned(jiff::tz::TimeZone::UTC),
        }
    }

    #[test]
    fn the_desk_changes_three_kinds_within_the_range() {
        for kind in StatusKind::AT_THE_DESK {
            assert_eq!(checked_change(&change(kind, 0)), Ok(()));
            assert_eq!(checked_change(&change(kind, 99)), Ok(()));
            assert_eq!(
                checked_change(&change(kind, 100)),
                Err(ItemStatusRefusal::BadNumber)
            );
            assert_eq!(
                checked_change(&change(kind, -1)),
                Err(ItemStatusRefusal::BadNumber)
            );
        }
        for named_only in [StatusKind::NotForLoan, StatusKind::Restricted] {
            assert_eq!(
                checked_change(&change(named_only, 1)),
                Err(ItemStatusRefusal::BadNumber)
            );
        }
    }

    #[test]
    fn names_are_trimmed_and_bounded() {
        let set = |number, label: &str| {
            checked_name(&StatusNameChange::Set(StatusName {
                kind: StatusKind::Lost,
                number,
                label: label.to_owned(),
            }))
        };
        assert_eq!(
            set(1, "  Lost  "),
            Ok(StatusNameChange::Set(StatusName {
                kind: StatusKind::Lost,
                number: 1,
                label: "Lost".to_owned(),
            }))
        );
        assert_eq!(set(1, "   "), Err(ItemStatusRefusal::BadLabel));
        assert_eq!(set(1, &"x".repeat(81)), Err(ItemStatusRefusal::BadLabel));
        assert!(set(1, &"x".repeat(80)).is_ok());
        assert_eq!(set(0, "Lost"), Err(ItemStatusRefusal::BadNumber));
        assert_eq!(set(100, "Lost"), Err(ItemStatusRefusal::BadNumber));
        for kind in StatusKind::ALL {
            assert_eq!(StatusKind::from_code(kind.code()), Some(kind));
        }
    }
}
