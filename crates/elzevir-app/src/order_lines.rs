// SPDX-License-Identifier: GPL-3.0-or-later
//! Order lines, as commands and a read port (docs/specs/acquisitions/orders.md, items 10,
//! 11, 13 and 16).
//!
//! The rules of one line and its prices are pure, in
//! [`elzevir_domain::acquisitions::order_line`]; the writer checks the basket, who may
//! manage it, the record, the fund, the currency and the version read in the command's
//! transaction, and computes the prices with the currency's rate and the vendor's tax
//! setting at that moment.

use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::currency::{CurrencyCode, ExchangeRate};
use elzevir_domain::acquisitions::distribution::BranchCopies;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::{
    LineDraft, LinePrices, LineRefusal, LineStatus, LineTerms,
};
use elzevir_domain::acquisitions::totals::{FundWarning, LineCost, PriceRounding};
use elzevir_domain::catalog::InstanceId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::accounts::SendId;
use crate::baskets::BasketId;
use crate::catalog::NewRecord;
use crate::holds::HoldId;
use crate::order_line_items::{ItemsRefusal, OrderItems};
use crate::purchase_suggestions::{Suggestion, SuggestionId};
use crate::staff::StaffId;
use crate::subscriptions::SubscriptionId;
use crate::suggestion_cost::{CostChoices, SuggestionCost};

/// Internal identifier of an order line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LineId(pub i64);

/// What staff fill in for a line besides its record: the fund, the currency of the list
/// price and the terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineOrder {
    /// The fund that pays (item 11).
    pub fund: FundId,
    /// The currency of the list price; `None` takes the vendor's list currency, or else
    /// the library's active one.
    pub currency: Option<CurrencyCode>,
    /// The terms.
    pub terms: LineDraft,
    /// Whether the writer first warns about the fund's limits (item 17).
    #[serde(default)]
    pub fund_check: FundCheck,
    /// The Items the line makes now, when its basket makes them on ordering (item 18).
    #[serde(default)]
    pub items: OrderItems,
    /// How many of its copies go to each branch (item 18a); `None` keeps what the line has.
    #[serde(default)]
    pub branches: Option<Vec<BranchCopies>>,
}

/// Whether the writer warns before saving a line that takes its fund past what it has
/// left or past its warning thresholds (item 17; Koha: `addorder.pl`,
/// `confirm_budget_exceeding`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FundCheck {
    /// Saves without warning: staff saw the warning and confirmed, or nothing asks.
    #[default]
    Confirmed,
    /// Refuses with the warnings, summing the fund with tax or without it
    /// (docs/specs/acquisitions/budgets.md, item 19).
    Warn {
        /// Whether the fund's sums include tax.
        include_tax: bool,
    },
}

/// The warnings of a line's fund, at most two: costing more than is left gives that one
/// alone; otherwise the percentage, the amount or both (budgets.md, item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FundWarned {
    /// The first warning.
    pub first: FundWarning,
    /// The second, when both thresholds are passed.
    pub second: Option<FundWarning>,
}

impl FundWarned {
    /// The warnings of `warnings`, or `None` when there are none.
    #[must_use]
    pub fn of(warnings: &[FundWarning]) -> Option<Self> {
        let (first, rest) = warnings.split_first()?;
        Some(Self {
            first: *first,
            second: rest.first().copied(),
        })
    }

    /// Each warning, in order.
    pub fn each(self) -> impl Iterator<Item = FundWarning> {
        std::iter::once(self.first).chain(self.second)
    }
}

/// The accepted purchase suggestion a new line is ordered for (item 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FromSuggestion {
    /// The suggestion, which becomes ordered and names the line's record.
    pub suggestion: SuggestionId,
    /// Now in the library time zone: the day the status change records, and the moment
    /// the reader's notice is queued (suggestions.md, item 24).
    pub at: Zoned,
}

/// An accepted suggestion as a new line starts from it (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionToOrder {
    /// The suggestion.
    pub suggestion: Suggestion,
    /// Its fund and price (docs/specs/acquisitions/budgets.md, item 21).
    pub cost: SuggestionCost,
}

/// A change to the order lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineCommand {
    /// Adds a line for an existing record to an open basket (items 10 and 13; Koha:
    /// `addorder.pl`).
    Add {
        /// The basket.
        basket: BasketId,
        /// The record bought.
        instance: InstanceId,
        /// The fund, currency and terms.
        order: LineOrder,
        /// The library's rounding, for the tax value (item 16).
        rounding: PriceRounding,
        /// The library's today, the day it is created on.
        today: Date,
        /// The suggestion it is ordered for, if any.
        #[serde(default)]
        suggestion: Option<FromSuggestion>,
        /// The subscription it pays for, if any (item 25): the line makes no Items, the
        /// issues do.
        #[serde(default)]
        subscription: Option<SubscriptionId>,
        /// The sending of the form, so that the same one sent twice is done once
        /// (docs/specs/acquisitions/orders.md, item 29).
        #[serde(default)]
        send: Option<SendId>,
    },
    /// Adds a line for a new record, stored with it in one write so that a refused line
    /// leaves no record behind (item 12; Koha: `addorder.pl`, which calls `AddBiblio`
    /// first).
    AddWithRecord {
        /// The basket.
        basket: BasketId,
        /// The record bought, as [`crate::order_record::ShortRecord::record`] makes it.
        record: Box<NewRecord>,
        /// The fund, currency and terms.
        order: LineOrder,
        /// The library's rounding, for the tax value (item 16).
        rounding: PriceRounding,
        /// The library's today, the day it is created on.
        today: Date,
        /// The suggestion it is ordered for, if any.
        #[serde(default)]
        suggestion: Option<FromSuggestion>,
        /// The sending of the form, so that the same one sent twice is done once
        /// (docs/specs/acquisitions/orders.md, item 29).
        #[serde(default)]
        send: Option<SendId>,
    },
    /// Saves a line of an open basket with new terms, priced again at the currency's
    /// rate now (item 10).
    Edit {
        /// The line.
        id: LineId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        order: LineOrder,
        /// The library's rounding.
        rounding: PriceRounding,
    },
    /// Takes a line out of an open basket (item 10); the suggestion it was ordered for
    /// is accepted again (item 14).
    Remove {
        /// The line.
        id: LineId,
        /// The version the person read.
        row_version: i64,
        /// Now in the library time zone, for the suggestion's status change.
        at: Zoned,
    },
    /// Cancels a line that is not cancelled, of an open or closed basket (item 19): its
    /// Items deleted when nothing keeps them, its suggestion accepted again, and its
    /// record deleted on request when nothing uses it. Koha:
    /// `Koha::Acquisition::Order::cancel`, `cancelorder.pl`.
    Cancel(crate::order_cancellations::LineCancel),
    /// Adds, renames or removes a reason of the library's list for cancelling a line
    /// (item 19; Koha: `ORDER_CANCELLATION_REASON`).
    ChangeCancelReason(crate::order_cancellations::CancelReasonChange),
    /// Adds, changes or deletes a column model of the baskets' spreadsheets
    /// (docs/specs/acquisitions/order-sheets.md, item 8; Koha: `csv_profiles`).
    ChangeSheetModel(crate::order_sheets::SheetModelChange),
    /// Moves a line that has not been received to another open basket (item 20): it is
    /// cancelled and a copy with its record, fund, terms, prices, Items and suggestion
    /// takes its place. Koha: `TransferOrder`.
    Transfer(crate::order_transfers::LineTransfer),
    /// Copies chosen lines of any basket into an open basket as new lines (item 21):
    /// the same record, terms and prices, the fund and notes given or each line's, and
    /// the Items without barcodes. Koha: `Koha::Acquisition::Order::duplicate_to`.
    Duplicate(crate::order_duplicates::LineDuplication),
    /// Writes Koha's order lines with their Items, subscriptions, transfers and
    /// cancellations, each once (item 27).
    MigrateKoha(Vec<crate::koha_migration::KohaOrderLine>),
}

impl LineCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "acquisitions.add_order_line",
            Self::AddWithRecord { .. } => "acquisitions.add_order_line_and_record",
            Self::Edit { .. } => "acquisitions.edit_order_line",
            Self::Remove { .. } => "acquisitions.remove_order_line",
            Self::Cancel(_) => "acquisitions.cancel_order_line",
            Self::ChangeCancelReason(_) => "acquisitions.change_cancel_reason",
            Self::ChangeSheetModel(_) => "acquisitions.change_sheet_model",
            Self::Transfer(_) => "acquisitions.transfer_order_line",
            Self::Duplicate(_) => "acquisitions.duplicate_order_lines",
            Self::MigrateKoha(_) => "acquisitions.migrate_koha_order_lines",
        }
    }
}

/// What an order line write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineOutput {
    /// The line is saved, at this version.
    Saved {
        /// The line.
        id: LineId,
        /// Its version now.
        row_version: i64,
        /// The hold placed for the reader who suggested the purchase, by the library's
        /// choice (suggestions.md, item 24a).
        holds: Vec<HoldId>,
    },
    /// The line is gone.
    Removed(LineId),
    /// The line is cancelled, with what became of its Items and record (item 19).
    Cancelled(Box<crate::order_cancellations::Cancellation>),
    /// The list of reasons for cancelling is changed (item 19).
    CancelReasonChanged,
    /// The models of the baskets' spreadsheets are changed (order-sheets.md, item 8).
    SheetModelChanged,
    /// The line moved to another basket.
    Transferred(crate::order_transfers::Transferred),
    /// The copies, in the order their lines were given.
    Duplicated(Vec<LineId>),
    /// Koha's order lines were written (item 27).
    Switched(Box<LinesSwitched>),
}

/// Why a Koha order line the writer was given does not come (item 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LineMissing {
    /// Its basket did not come.
    Basket,
    /// Its record did not come.
    Record,
    /// Its fund did not come.
    Fund,
    /// Its currency did not come.
    Currency,
}

/// What writing Koha's order lines did (item 27).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinesSwitched {
    /// Lines added.
    pub lines: usize,
    /// Lines an earlier switch brought, left as they are.
    pub lines_again: usize,
    /// Lines left out, by Koha number, with why.
    pub left: Vec<(u64, LineMissing)>,
    /// Creators whose staff account is not here, left off.
    pub staff_missing: usize,
    /// Items linked to their lines.
    pub items: usize,
    /// Items named that did not come, or that another line already has.
    pub items_missing: usize,
    /// Lines linked to the subscription they pay for.
    pub subscriptions: usize,
    /// Subscriptions named that did not come, left off.
    pub subscriptions_missing: usize,
    /// Moves between baskets kept.
    pub transfers: usize,
    /// Moves whose first line did not come, left off.
    pub transfers_missing: usize,
    /// Ordered suggestions linked to the line of their record.
    pub suggestions: usize,
}

/// Why an order line write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LineChangeRefusal {
    /// The line breaks a rule of item 10.
    #[error(transparent)]
    Invalid(#[from] LineRefusal),
    /// No line has this number.
    #[error("there is no order line {}", .0.0)]
    Unknown(LineId),
    /// Someone changed the line since it was read.
    #[error("the order line changed since it was read")]
    Stale,
    /// No basket has this number.
    #[error("there is no basket {}", .0.0)]
    UnknownBasket(BasketId),
    /// The staff member may not manage the basket (item 4).
    #[error("the basket is managed by others")]
    NotYours,
    /// The basket is closed, so its lines are not changed (item 10).
    #[error("the basket is closed")]
    BasketClosed,
    /// The line has left the status new, so it is not changed or removed here.
    #[error("the order line is no longer new")]
    NotNew,
    /// No record has this number.
    #[error("there is no record {}", .0.0)]
    UnknownInstance(InstanceId),
    /// The line takes its fund past its limits, and staff have not confirmed (item 17).
    #[error("the line takes its fund past its limits")]
    FundWarned(FundWarned),
    /// The catalog refused the new record (item 12).
    #[error("the new record was refused")]
    RecordRefused,
    /// The author typed is no authority of the catalog, where the library has who catalogs
    /// choose one (docs/specs/catalog/quality-rules.md, item 37).
    #[error("the author is not an authority of the catalog")]
    AuthorNotInCatalog,
    /// The line's Items were refused (item 18).
    #[error("the line's Items were refused")]
    Items(ItemsRefusal),
    /// No suggestion has this number (item 14).
    #[error("there is no suggestion {}", .0.0)]
    UnknownSuggestion(SuggestionId),
    /// The suggestion is not accepted, so no line is ordered for it (item 14).
    #[error("the suggestion is not accepted")]
    SuggestionNotAccepted,
    /// No fund has this number.
    #[error("there is no fund {}", .0.0)]
    UnknownFund(FundId),
    /// The staff member may not order from the fund (item 11).
    #[error("the fund is not offered to this staff member")]
    FundNotYours,
    /// The fund's budget is not active or is locked (item 11).
    #[error("the fund's budget is closed to new orders")]
    FundClosed,
    /// No currency has this code, or it is archived and the line did not name it.
    #[error("the currency is not offered")]
    UnknownCurrency,
    /// A reason's name is empty, too long or has a control character (item 19).
    #[error("the reason's name does not fit")]
    BadCancelReasonName,
    /// Another reason has this name, compared without case (item 19).
    #[error("another reason has this name")]
    CancelReasonTaken,
    /// No reason of the list has this number (item 19).
    #[error("there is no such reason")]
    UnknownCancelReason,
    /// The column model was refused (order-sheets.md, items 7 and 8).
    #[error(transparent)]
    SheetModel(#[from] crate::order_sheets::SheetModelRefusal),
    /// The line is already cancelled. Koha: `error_order_already_cancelled`.
    #[error("the order line is already cancelled")]
    AlreadyCancelled,
    /// The copies of the line arrived, so its receipt is undone first (item 19). Koha:
    /// `basket.tt` offers no cancelling with `orderstatus` "complete".
    #[error("the order line was received")]
    CancelReceived,
    /// Part of the line was received while its basket was closed, so the rest is cancelled
    /// and the line is not removed (item 10).
    #[error("part of the order line was received")]
    RemovePartlyReceived,
    /// The form was already sent, and made this line (item 29).
    #[error("the form was already sent")]
    AlreadySent(LineId),
    /// A line with copies received stays where it is (item 20; Koha: `TransferOrder`
    /// returns for a received order).
    #[error("the order line has copies received")]
    Received,
    /// A line moves to another basket than its own.
    #[error("the order line is already in that basket")]
    SameBasket,
    /// No line was chosen to copy (item 21).
    #[error("no order line was chosen")]
    NoLinesChosen,
    /// More lines than [`crate::order_duplicates::MAX_DUPLICATED_LINES`] were chosen.
    #[error("too many order lines were chosen")]
    TooManyLines,
    /// The line's record was deleted, so it is not copied (item 21).
    #[error("the record of order line {} was deleted", .0.0)]
    RecordDeleted(LineId),
    /// No subscription has this number (item 25).
    #[error("there is no subscription {}", .0.0)]
    UnknownSubscription(SubscriptionId),
    /// The subscription is of another record than the line's (item 25).
    #[error("the subscription is of another record")]
    SubscriptionOtherRecord,
    /// The subscription already has a line not yet received (item 25; Koha:
    /// `subscriptionCurrentlyOnOrder`).
    #[error("the subscription is already on order")]
    SubscriptionOnOrder,
    /// The subscription is bought through another vendor than the basket's (item 25;
    /// Koha: `newordersubscription.tt`, "Cannot be ordered").
    #[error("the subscription is bought through another vendor")]
    SubscriptionOtherVendor,
}

impl LineChangeRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(refusal) => refusal.message_key(),
            Self::Unknown(_) => "order-line-error-unknown",
            Self::Stale => "order-line-error-stale",
            Self::UnknownBasket(_) => "order-line-error-unknown-basket",
            Self::NotYours => "order-line-error-not-yours",
            Self::BasketClosed => "order-line-error-basket-closed",
            Self::NotNew => "order-line-error-not-new",
            Self::UnknownInstance(_) => "order-line-error-unknown-record",
            Self::RecordRefused => "order-line-error-record-refused",
            Self::AuthorNotInCatalog => "order-line-error-author-not-in-catalog",
            Self::Items(refusal) => refusal.message_key(),
            Self::FundWarned(_) => "order-line-error-fund-warned",
            Self::UnknownSuggestion(_) => "order-line-error-unknown-suggestion",
            Self::SuggestionNotAccepted => "order-line-error-suggestion-not-accepted",
            Self::UnknownFund(_) => "order-line-error-unknown-fund",
            Self::FundNotYours => "order-line-error-fund-not-yours",
            Self::FundClosed => "order-line-error-fund-closed",
            Self::UnknownCurrency => "order-line-error-unknown-currency",
            Self::BadCancelReasonName => "cancel-reason-error-name",
            Self::CancelReasonTaken => "cancel-reason-error-taken",
            Self::UnknownCancelReason => "cancel-reason-error-unknown",
            Self::SheetModel(refusal) => refusal.message_key(),
            Self::AlreadyCancelled => "order-line-error-already-cancelled",
            Self::CancelReceived => "order-line-error-cancel-received",
            Self::RemovePartlyReceived => "order-line-error-remove-partly-received",
            Self::AlreadySent(_) => "form-already-sent",
            Self::Received => "order-line-error-received",
            Self::SameBasket => "order-line-error-same-basket",
            Self::NoLinesChosen => "order-line-error-no-lines",
            Self::TooManyLines => "order-line-error-too-many-lines",
            Self::RecordDeleted(_) => "order-line-error-record-deleted",
            Self::UnknownSubscription(_) => "order-line-error-unknown-subscription",
            Self::SubscriptionOtherRecord => "order-line-error-subscription-record",
            Self::SubscriptionOnOrder => "order-line-error-subscription-on-order",
            Self::SubscriptionOtherVendor => "order-line-error-subscription-vendor",
        }
    }
}

/// A storage failure, or a refusal, while reading or changing order lines.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinesError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] LineChangeRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("order lines unavailable: {0}")]
    Unavailable(String),
}

/// A line a search found, as the results list it (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLine {
    /// Which line.
    pub id: LineId,
    /// The title of the record it buys, or of the record deleted since.
    pub title: String,
    /// The basket.
    pub basket: BasketId,
    /// The basket's name.
    pub basket_name: String,
    /// The basket's vendor.
    pub vendor: crate::vendors::VendorId,
    /// The vendor's name.
    pub vendor_name: String,
    /// The fund's code.
    pub fund_code: String,
    /// Where it stands.
    pub status: LineStatus,
    /// How many copies.
    pub quantity: u16,
    /// How many copies came.
    pub received: u16,
    /// The day it was ordered: its basket's creation day.
    pub ordered_on: Date,
}

/// An order line as stored, with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLine {
    /// The line.
    pub id: LineId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Its basket.
    pub basket: BasketId,
    /// The record bought; `None` once the record was deleted (a cancelled line).
    pub instance: Option<InstanceId>,
    /// The record's title, or the deleted record's.
    pub title: String,
    /// The fund that pays.
    pub fund: FundId,
    /// The fund's code.
    pub fund_code: String,
    /// The currency of the list price; `None` in a library without currencies.
    pub currency: Option<CurrencyCode>,
    /// The currency's rate when the line was saved (edge case 4).
    pub rate: ExchangeRate,
    /// Whether the vendor's list prices included tax when it was saved.
    pub list_includes_tax: bool,
    /// The terms as typed.
    pub terms: LineTerms,
    /// The prices computed from them.
    pub prices: LinePrices,
    /// Where it stands.
    pub status: LineStatus,
    /// How many copies were received (task 11.5).
    pub received: u16,
    /// Who created it; `None` when the account is gone or the command line made it.
    pub creator: Option<StaffId>,
    /// The day it was created (Koha: `entrydate`).
    pub created_on: Date,
    /// How many Items it made on ordering (item 18).
    pub items: u16,
    /// The subscription it pays for, if any (item 25).
    pub subscription: Option<SubscriptionId>,
    /// How many of its copies still to come go to each branch (item 18a).
    pub branches: Vec<BranchCopies>,
}

/// A line that pays for a subscription, with its basket's name, as the subscription's
/// page lists it (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidLine {
    /// The line.
    pub line: StoredLine,
    /// Its basket's name.
    pub basket_name: String,
    /// The invoice it was received on, with its number; `None` before that, or for a
    /// line brought from Koha without one (receiving.md, item 21).
    pub invoice: Option<(crate::invoices::InvoiceId, String)>,
}

/// What a new line for a subscription starts from (item 25; Koha: `neworderempty.pl` with
/// `from_subscriptionid`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionOrder {
    /// The subscription's record, which the line buys.
    pub instance: InstanceId,
    /// Whether a line not cancelled and with no copy received already pays for it, so no
    /// second line is offered (Koha: `subscriptionCurrentlyOnOrder`).
    pub on_order: bool,
    /// The last line with copies received for it, whose fund, prices, discount, tax rate,
    /// quantity and notes the new line starts from.
    pub last_received: Option<StoredLine>,
}

/// An order line as its fund's totals read it (docs/specs/acquisitions/budgets.md,
/// items 14, 17 and 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundLineCost {
    /// The line.
    pub line: LineId,
    /// The record's title, or the deleted record's.
    pub title: String,
    /// What it costs its fund.
    pub cost: LineCost,
}

/// The order lines, read and changed.
pub trait OrderLines: Send + Sync {
    /// The lines of `basket`, in the order they were added.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn lines(&self, basket: BasketId) -> Result<Vec<StoredLine>, LinesError>;

    /// One line, or `None` when there is no such line.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn line(&self, id: LineId) -> Result<Option<StoredLine>, LinesError>;

    /// The lines `ids` that still exist, in the order given, as a search lists them
    /// (item 23).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn found_lines(&self, ids: &[LineId]) -> Result<Vec<FoundLine>, LinesError>;

    /// How many lines, cancelled ones too, buy each of `records`; a record no line buys is
    /// left out (item 24).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn record_line_counts(
        &self,
        records: &[InstanceId],
    ) -> Result<std::collections::BTreeMap<InstanceId, usize>, LinesError>;

    /// Every line that buys `record`, cancelled ones too, by vendor name and then oldest
    /// first (item 24).
    ///
    /// Koha: `catalogue/detail.pl`, the acquisition details, sorted by vendor.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn record_lines(&self, record: InstanceId) -> Result<Vec<FoundLine>, LinesError>;

    /// How many copies of each of `records` the OPAC says are on the way (orders.md, item
    /// 24a): none while the library does not show them, and only the records with some.
    ///
    /// # Errors
    ///
    /// [`LinesError::Unavailable`] when storage fails.
    fn shown_on_the_way(
        &self,
        records: &[InstanceId],
    ) -> Result<std::collections::BTreeMap<InstanceId, u64>, LinesError>;

    /// How many titles of the OPAC have copies on the way now, shown or not.
    ///
    /// # Errors
    ///
    /// [`LinesError::Unavailable`] when storage fails.
    fn titles_on_the_way(&self) -> Result<u64, LinesError>;

    /// What a new line for `subscription` starts from (item 25), or `None` when there is
    /// no such subscription.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn subscription_order(
        &self,
        subscription: SubscriptionId,
    ) -> Result<Option<SubscriptionOrder>, LinesError>;

    /// Every line that pays for `subscription`, cancelled ones too, newest first (item 25).
    ///
    /// Koha: `serials/subscription-detail.pl`, the acquisition details.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn subscription_lines(&self, subscription: SubscriptionId)
    -> Result<Vec<PaidLine>, LinesError>;

    /// What the line form offers `staff` (item 11): the funds they may order from in
    /// open budgets and the currencies not archived, each keeping what the line names.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn line_choices(
        &self,
        staff: StaffId,
        kept_fund: Option<FundId>,
        kept_currency: Option<CurrencyCode>,
    ) -> Result<CostChoices, LinesError>;

    /// The title of record `instance`, or `None` when there is no such record.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn record_title(&self, instance: InstanceId) -> Result<Option<String>, LinesError>;

    /// The records with the ISBN `key`, 13 digits, and their titles; at most two, which is
    /// enough to know that one alone has it (order-sheets.md, item 15).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn records_of_isbn(&self, key: &str) -> Result<Vec<(InstanceId, String)>, LinesError>;

    /// The lines charged to the funds of `budget`, in the order they were added.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn budget_lines(&self, budget: BudgetId) -> Result<Vec<FundLineCost>, LinesError>;

    /// The accepted suggestions not archived, newest first, at most `limit` (item 14).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn accepted_suggestions(&self, limit: usize) -> Result<Vec<SuggestionToOrder>, LinesError>;

    /// Suggestion `id` with its cost, whatever its status; `None` when there is none.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn suggestion_to_order(
        &self,
        id: SuggestionId,
    ) -> Result<Option<SuggestionToOrder>, LinesError>;

    /// The library's reasons for cancelling a line, by name (item 19).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn cancel_reasons(&self) -> Result<Vec<crate::order_cancellations::CancelReason>, LinesError>;

    /// The library's column models of the baskets' spreadsheets, by name (order-sheets.md,
    /// item 8).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn sheet_models(&self) -> Result<Vec<crate::order_sheets::StoredSheetModel>, LinesError>;

    /// The lines of `baskets` that are not cancelled, with what a spreadsheet says of them,
    /// in the order of the baskets given and of their lines (order-sheets.md, item 1).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn sheet_lines(
        &self,
        baskets: &[BasketId],
    ) -> Result<Vec<crate::order_sheets::SheetLine>, LinesError>;

    /// When and why line `id` was cancelled; `None` for a line never cancelled (item 19).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn cancellation(
        &self,
        id: LineId,
    ) -> Result<Option<crate::order_cancellations::LineCancelled>, LinesError>;

    /// What the vendor last said of each line of basket `id` by EDIFACT
    /// (docs/specs/acquisitions/edifact.md, item 53).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn vendor_said(
        &self,
        id: BasketId,
    ) -> Result<std::collections::BTreeMap<LineId, crate::edi::VendorSaid>, LinesError>;

    /// Where line `id` came from and went to by a move (item 20).
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn transfers(&self, id: LineId) -> Result<crate::order_transfers::LineTransfers, LinesError>;

    /// What line `id` is related to, with at most `shown` of its parts and of its Items
    /// (docs/specs/interface/relation-map.md, items 15 to 19); `None` when there is no
    /// such line.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn relations(
        &self,
        id: LineId,
        shown: u32,
    ) -> Result<Option<crate::order_relations::LineRelations>, LinesError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`LinesError`] when it is refused or storage fails.
    fn change_lines(&self, actor: StaffId, command: LineCommand) -> Result<LineOutput, LinesError>;
}
