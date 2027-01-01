// SPDX-License-Identifier: GPL-3.0-or-later
//! Vendors' invoices, as commands and a read port (docs/specs/acquisitions/receiving.md,
//! items 1 to 5).
//!
//! The rules of one invoice are pure, in [`elzevir_domain::acquisitions::invoice`]; the
//! writer checks the vendor, the shipping fund and the version read in the command's
//! transaction.

use elzevir_domain::acquisitions::adjustment::AdjustmentRefusal;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::{
    Invoice, InvoiceDraft, InvoiceRefusal, InvoiceState, InvoiceStateRefusal,
};
use elzevir_domain::acquisitions::receipt::ReceiptRefusal;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::invoice_adjustments::{
    AdjustmentChange, AdjustmentId, AdjustmentReason, AdjustmentReasonChange, AdjustmentReasonId,
    StoredAdjustment,
};
use crate::order_lines::LineId;
use crate::vendors::VendorId;

/// Internal identifier of an invoice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InvoiceId(pub i64);

/// An invoice's header as staff filled it in: its fields and the fund its shipping cost
/// is charged to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceHeader {
    /// Its fields.
    pub invoice: InvoiceDraft,
    /// The fund the shipping cost is charged to (Koha: `shipmentcost_budgetid`).
    pub shipping_fund: Option<FundId>,
}

/// A change to the invoices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvoiceCommand {
    /// Creates an open invoice for a vendor (item 1; Koha: `AddInvoice`).
    Add {
        /// The vendor.
        vendor: VendorId,
        /// Its header.
        header: InvoiceHeader,
    },
    /// Saves an invoice's header (item 1; Koha: `ModInvoice`).
    Edit {
        /// The invoice.
        id: InvoiceId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        header: InvoiceHeader,
    },
    /// Closes an open invoice on `today` (item 4; Koha: `CloseInvoice`).
    Close {
        /// The invoice.
        id: InvoiceId,
        /// The version the person read.
        row_version: i64,
        /// The library's today, the closing day.
        today: Date,
    },
    /// Reopens a closed invoice (item 4; Koha: `ReopenInvoice`).
    Reopen {
        /// The invoice.
        id: InvoiceId,
        /// The version the person read.
        row_version: i64,
    },
    /// Merges invoices of one vendor, all open or all closed, into invoice `id`, whose
    /// header becomes `header`; the others' adjustments move to it and the others are
    /// deleted (item 5; Koha: `MergeInvoices`).
    Merge {
        /// The invoice that stays.
        id: InvoiceId,
        /// The version the person read.
        row_version: i64,
        /// What its header becomes.
        header: InvoiceHeader,
        /// The other invoices, each with the version the person read; at most
        /// [`MAX_MERGED`].
        others: Vec<(InvoiceId, i64)>,
    },
    /// Deletes an invoice with its adjustments (item 5; Koha: `DelInvoice`).
    Delete {
        /// The invoice.
        id: InvoiceId,
        /// The version the person read.
        row_version: i64,
    },
    /// Adds, changes or deletes an invoice's adjustment (item 6).
    Adjustment(AdjustmentChange),
    /// Changes the library's list of reasons for adjustments (item 7).
    AdjustmentReason(AdjustmentReasonChange),
    /// Receives copies of an order line into an open invoice (items 11 to 15; Koha:
    /// `ModReceiveOrder`, `finishreceive.pl`).
    Receive(Box<crate::order_receipts::LineReceipt>),
    /// Undoes the receipt of a received line (item 20; Koha: `CancelReceipt`).
    UndoReceipt(crate::order_receipts::ReceiptUndo),
    /// Brings a Koha invoice with its adjustments (item 21). An invoice an earlier switch
    /// brought stays as it is, and only its adjustments not brought yet are added.
    MigrateKoha(Box<crate::koha_migration::KohaInvoice>),
    /// Adds Koha's `ADJ_REASON` names to the list of reasons (items 7 and 21), each one
    /// not on it yet.
    MigrateKohaReasons(Vec<String>),
    /// Writes the receipts of lines the order lines switch brought (item 21): each line's
    /// parent, day, invoice, tax on receiving and invoice price, unless an earlier switch
    /// wrote them; at most [`crate::koha_migration::RECEIPTS_PER_COMMAND`].
    MigrateKohaReceipts(Vec<crate::koha_migration::KohaReceipt>),
}

impl InvoiceCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "acquisitions.add_invoice",
            Self::Edit { .. } => "acquisitions.edit_invoice",
            Self::Close { .. } => "acquisitions.close_invoice",
            Self::Reopen { .. } => "acquisitions.reopen_invoice",
            Self::Merge { .. } => "acquisitions.merge_invoices",
            Self::Delete { .. } => "acquisitions.delete_invoice",
            Self::Adjustment(_) => "acquisitions.change_invoice_adjustment",
            Self::AdjustmentReason(_) => "acquisitions.change_adjustment_reason",
            Self::Receive(_) => "acquisitions.receive_order_line",
            Self::UndoReceipt(_) => "acquisitions.undo_receipt",
            Self::MigrateKoha(_) => "acquisitions.migrate_koha_invoice",
            Self::MigrateKohaReasons(_) => "acquisitions.migrate_koha_adjustment_reasons",
            Self::MigrateKohaReceipts(_) => "acquisitions.migrate_koha_receipts",
        }
    }
}

/// What an invoice write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvoiceOutput {
    /// The invoice is saved, at this version.
    Saved {
        /// The invoice.
        id: InvoiceId,
        /// Its version now.
        row_version: i64,
    },
    /// The invoice is gone.
    Deleted(InvoiceId),
    /// The adjustment is saved, at this version.
    AdjustmentSaved {
        /// The adjustment.
        id: AdjustmentId,
        /// Its version now.
        row_version: i64,
    },
    /// The adjustment is gone.
    AdjustmentDeleted(AdjustmentId),
    /// The list of reasons changed.
    ReasonChanged,
    /// A line is received (item 12).
    Received(crate::order_receipts::Received),
    /// A receipt is undone (item 20).
    ReceiptUndone(crate::order_receipts::Undone),
    /// A Koha invoice was switched (item 21).
    Switched(InvoiceSwitched),
    /// Koha's reasons were switched: how many were added to the list.
    ReasonsSwitched(usize),
    /// Koha's receipts were switched (item 21).
    ReceiptsSwitched(ReceiptsSwitched),
}

/// What switching a run of Koha receipts did (item 21).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReceiptsSwitched {
    /// Receipts written.
    pub added: usize,
    /// Receipts an earlier switch wrote, left as they are.
    pub again: usize,
    /// Receipts whose line did not come, left out.
    pub line_missing: usize,
    /// Of those written, receipts whose invoice did not come, kept without day or invoice.
    pub invoice_missing: usize,
    /// Of those written, receipts whose parent line did not come, kept without a parent.
    pub parent_missing: usize,
    /// Of those written, invoice prices whose currency the currency switch did not keep,
    /// kept in no currency.
    pub currency_missing: usize,
}

/// What switching one Koha invoice did (item 21).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InvoiceSwitched {
    /// An earlier switch brought the invoice, which stays as it is.
    pub again: bool,
    /// Its vendor did not come, so neither did the invoice nor its adjustments.
    pub vendor_missing: bool,
    /// Its shipping cost's fund did not come, so the cost stays without a fund.
    pub shipping_fund_missing: bool,
    /// Adjustments added.
    pub adjustments_added: usize,
    /// Of those, adjustments whose fund did not come, kept without a fund.
    pub adjustment_funds_missing: usize,
}

/// Why an invoice write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvoiceChangeRefusal {
    /// The header breaks a rule of item 1.
    #[error(transparent)]
    Invalid(#[from] InvoiceRefusal),
    /// It is already in the state asked for (item 4).
    #[error(transparent)]
    State(#[from] InvoiceStateRefusal),
    /// No invoice has this number.
    #[error("there is no invoice {}", .0.0)]
    Unknown(InvoiceId),
    /// The form was already sent, and what it adds is there (orders.md, item 29).
    #[error("the form was already sent")]
    AlreadySent(InvoiceId),
    /// Someone changed the invoice since it was read.
    #[error("the invoice changed since it was read")]
    Stale,
    /// No vendor has this number.
    #[error("there is no vendor {}", .0.0)]
    UnknownVendor(VendorId),
    /// No fund has this number.
    #[error("there is no fund {}", .0.0)]
    UnknownFund(FundId),
    /// The fund's budget is inactive or locked, and the invoice did not already name it
    /// (item 1).
    #[error("the fund's budget is closed")]
    FundClosed,
    /// The staff member may not use the fund (item 1).
    #[error("the fund is not one you may use")]
    FundNotYours,
    /// The adjustment breaks a rule of item 6.
    #[error(transparent)]
    Adjustment(#[from] AdjustmentRefusal),
    /// A merge names no invoice besides the one that stays (item 5).
    #[error("merging needs another invoice")]
    MergeAlone,
    /// A merge names more than [`MAX_MERGED`] other invoices.
    #[error("a merge takes at most {MAX_MERGED} other invoices")]
    MergeTooMany,
    /// The invoices of a merge belong to different vendors (item 5).
    #[error("the invoices belong to different vendors")]
    MergeVendors,
    /// Some invoices of a merge are open and others closed (item 5).
    #[error("some invoices are open and others closed")]
    MergeStates,
    /// No adjustment has this number.
    #[error("there is no adjustment {}", .0.0)]
    UnknownAdjustment(AdjustmentId),
    /// A reason's name is empty, longer than 100 characters or holds a control character.
    #[error("a reason's name takes 1 to 100 characters")]
    BadReasonName,
    /// Another reason has this name, without regard to case (item 7).
    #[error("another reason has this name")]
    ReasonTaken,
    /// No reason has this number.
    #[error("there is no reason {}", .0.0)]
    UnknownReason(AdjustmentReasonId),
    /// The invoice has received lines, so it is not deleted (item 5); how many.
    #[error("the invoice has {0} received lines")]
    HasLines(u32),
    /// The invoice has documents, so it is not deleted (purchase-documents.md, item 7).
    #[error("the invoice has {0} documents")]
    HasDocuments(u32),
    /// The invoice pays for packages of the online collection, so it is not deleted
    /// (electronic-resources.md, item 59).
    #[error("the invoice pays for {0} packages")]
    PaysPackages(u32),
    /// A field of the library's takes one value and the invoices of a merge have different
    /// ones, or all of theirs pass what it takes (purchase-fields.md, item 11).
    #[error("the invoices have different values in a field that takes one")]
    FieldsDiffer,
    /// The line does not wait to be received, or the copies are out of range (items 11
    /// and 12).
    #[error(transparent)]
    Receipt(#[from] ReceiptRefusal),
    /// No order line has this number.
    #[error("there is no order line {}", .0.0)]
    UnknownLine(LineId),
    /// Someone changed the line since it was read.
    #[error("the order line changed since it was read")]
    LineStale,
    /// The same account already recorded this very receipt: the confirmation was sent
    /// twice (docs/specs/acquisitions/receiving.md, "A confirmation sent twice").
    #[error("this receipt was already recorded")]
    AlreadyReceived,
    /// The same account already undid this receipt: the undoing was sent twice.
    #[error("this receipt was already undone")]
    AlreadyUndone,
    /// The line's basket belongs to another vendor than the invoice (item 11).
    #[error("the line belongs to another vendor")]
    OtherVendor,
    /// The invoice is closed, so it receives no lines (item 4).
    #[error("the invoice is closed")]
    InvoiceClosed,
    /// The internal note is longer than 2,000 characters.
    #[error("the note takes at most 2,000 characters")]
    NoteTooLong,
    /// The invoice price's currency is unknown, archived, or worth 1 (item 13).
    #[error("the currency is not another currency of the registry")]
    NotForeign,
    /// The Items ticked are not as many as the copies received, or as the line's Items
    /// still on order when it has fewer (item 16).
    #[error("{ticked} Items ticked, {wanted} wanted")]
    ItemsTicked {
        /// The Items ticked.
        ticked: u32,
        /// The Items the receipt needs.
        wanted: u32,
    },
    /// An Item ticked is not one of the line's Items still on order (item 16).
    #[error("item {} is not on order on this line", .0.0)]
    ItemNotOnLine(elzevir_domain::catalog::ItemId),
    /// The reason given to the suggestion is longer than 100 characters (item 18).
    #[error("the suggestion's reason takes at most 100 characters")]
    SuggestionReasonTooLong,
    /// The Items made on receiving are refused (item 17).
    #[error("the Items made on receiving are refused: {0:?}")]
    Items(crate::order_line_items::ItemsRefusal),
    /// The line is not received, so there is no receipt to undo (item 20).
    #[error("the line is not received")]
    NotReceived,
    /// The line was split from another that was received in full since: that receipt is
    /// undone first (item 20).
    #[error("order line {} was received since; undo its receipt first", .0.0)]
    ParentReceived(LineId),
    /// The line was split from another that no longer exists (item 20).
    #[error("the line it was split from no longer exists")]
    ParentGone,
    /// The receipt is on a closed invoice, which is reopened first (item 20).
    #[error("the receipt is on a closed invoice")]
    UndoOnClosedInvoice,
    /// An Item made on receiving would not be deleted, so the receipt stays (item 20).
    #[error("item {} is kept: {}", .item.0, .reason.name())]
    ItemKept {
        /// The Item.
        item: elzevir_domain::catalog::ItemId,
        /// Why the catalog keeps it.
        reason: crate::item_deletion::DeleteRefusal,
    },
}

impl InvoiceChangeRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(refusal) => refusal.message_key(),
            Self::State(refusal) => refusal.message_key(),
            Self::Unknown(_) => "invoice-error-unknown",
            Self::AlreadySent(_) => "form-already-sent",
            Self::Stale => "invoice-error-stale",
            Self::UnknownVendor(_) => "invoice-error-unknown-vendor",
            Self::UnknownFund(_) => "invoice-error-unknown-fund",
            Self::FundClosed => "invoice-error-fund-closed",
            Self::FundNotYours => "invoice-error-fund-not-yours",
            Self::Adjustment(refusal) => refusal.message_key(),
            Self::MergeAlone => "invoice-error-merge-alone",
            Self::MergeTooMany => "invoice-error-merge-too-many",
            Self::MergeVendors => "invoice-error-merge-vendors",
            Self::MergeStates => "invoice-error-merge-states",
            Self::UnknownAdjustment(_) => "adjustment-error-unknown",
            Self::BadReasonName => "adjustment-reasons-error-name",
            Self::ReasonTaken => "adjustment-reasons-error-taken",
            Self::UnknownReason(_) => "adjustment-reasons-error-unknown",
            Self::HasLines(_) => "invoice-error-has-lines",
            Self::HasDocuments(_) => "invoice-error-has-documents",
            Self::PaysPackages(_) => "invoice-error-pays-packages",
            Self::FieldsDiffer => "invoice-error-fields-differ",
            Self::Receipt(refusal) => refusal.message_key(),
            Self::UnknownLine(_) => "receipt-error-unknown-line",
            Self::LineStale => "receipt-error-line-stale",
            Self::AlreadyReceived => "receipt-already-saved",
            Self::AlreadyUndone => "receipt-already-undone",
            Self::OtherVendor => "receipt-error-other-vendor",
            Self::InvoiceClosed => "receipt-error-invoice-closed",
            Self::NoteTooLong => "receipt-error-note-too-long",
            Self::NotForeign => "receipt-error-not-foreign",
            Self::ItemsTicked { .. } => "receipt-error-items-ticked",
            Self::ItemNotOnLine(_) => "receipt-error-item-not-on-line",
            Self::SuggestionReasonTooLong => "receipt-error-suggestion-reason",
            Self::Items(crate::order_line_items::ItemsRefusal::Missing) => "receipt-items-missing",
            Self::Items(crate::order_line_items::ItemsRefusal::NotNow) => "receipt-items-not-now",
            Self::Items(refusal) => refusal.message_key(),
            Self::NotReceived => "receipt-undo-error-not-received",
            Self::ParentReceived(_) => "receipt-undo-error-parent-received",
            Self::ParentGone => "receipt-undo-error-parent-gone",
            Self::UndoOnClosedInvoice => "receipt-undo-error-invoice-closed",
            Self::ItemKept { .. } => "receipt-undo-error-item-kept",
        }
    }
}

/// A storage failure, or a refusal, while reading or changing invoices.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvoicesError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] InvoiceChangeRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("invoices unavailable: {0}")]
    Unavailable(String),
}

/// An invoice as stored, with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredInvoice {
    /// The invoice.
    pub id: InvoiceId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Its vendor.
    pub vendor: VendorId,
    /// Its header.
    pub invoice: Invoice,
    /// The fund its shipping cost is charged to.
    pub shipping_fund: Option<FundId>,
    /// Whether it is open or closed.
    pub state: InvoiceState,
}

/// How many other invoices one merge takes (item 5).
pub const MAX_MERGED: usize = 100;

/// How many invoices one page of the list shows (item 9).
pub const INVOICES_PER_PAGE: usize = 20;

/// Days from one to another, both included; either end may be open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayRange {
    /// The first day, or none.
    pub from: Option<Date>,
    /// The last day, or none.
    pub to: Option<Date>,
}

/// Which invoices the list shows (item 9; Koha: `invoices.pl`, `GetInvoices`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvoiceFilter {
    /// Only this vendor's invoices.
    pub vendor: Option<VendorId>,
    /// Only invoices whose number contains this text, without regard to case and
    /// surrounding spaces (Koha: `invoicenumber LIKE '%...%'`); empty for any.
    pub number: String,
    /// Only invoices shipped within these days; an invoice without a shipment day is left
    /// out when either end is given.
    pub shipped: DayRange,
    /// Only invoices billed within these days, as `shipped` is read.
    pub billed: DayRange,
    /// Only open invoices (`Some(true)`) or only closed ones (`Some(false)`).
    pub open: Option<bool>,
    /// Only these invoices: those the acquisitions index found for the words typed
    /// (receiving item 10); `None` when no words were typed.
    pub found: Option<Vec<InvoiceId>>,
}

/// One page of the invoice list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvoicePage {
    /// The invoices of the page, open ones first, newest shipment first, then by number.
    pub invoices: Vec<StoredInvoice>,
    /// How many invoices the filter finds on every page.
    pub total: usize,
}

/// What one invoice charges the funds besides its lines, for the fund totals (item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundInvoiceCost {
    /// The invoice.
    pub invoice: InvoiceId,
    /// Its number, to name it beside the totals.
    pub number: String,
    /// Its shipping cost and adjustments.
    pub cost: elzevir_domain::acquisitions::totals::InvoiceCost,
}

/// The invoices, read and changed.
pub trait Invoices: Send + Sync {
    /// One invoice, or `None` when there is no such invoice.
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn invoice(&self, id: InvoiceId) -> Result<Option<StoredInvoice>, InvoicesError>;

    /// The invoices of vendor `vendor`, open ones first, newest shipment first, then by
    /// number.
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn vendor_invoices(&self, vendor: VendorId) -> Result<Vec<StoredInvoice>, InvoicesError>;

    /// The invoices of `vendor` whose number is `number` without regard to case and
    /// surrounding spaces, but `except`, for the warning of a repeated number (item 3).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn same_number(
        &self,
        vendor: VendorId,
        number: &str,
        except: Option<InvoiceId>,
    ) -> Result<Vec<StoredInvoice>, InvoicesError>;

    /// Page `page` (from 0) of the invoices `filter` finds, [`INVOICES_PER_PAGE`] to a
    /// page (item 9).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn find_invoices(
        &self,
        filter: &InvoiceFilter,
        page: usize,
    ) -> Result<InvoicePage, InvoicesError>;

    /// How many invoices each vendor has, for vendors with any (item 9).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn invoice_counts(&self) -> Result<std::collections::BTreeMap<VendorId, usize>, InvoicesError>;

    /// The funds `staff` may charge an invoice's shipping cost to, in active budgets that
    /// are not locked, keeping `kept`, which the invoice already names (item 1), grouped
    /// by budget.
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn fund_choices(
        &self,
        staff: crate::staff::StaffId,
        kept: Option<FundId>,
    ) -> Result<Vec<crate::suggestion_cost::FundChoice>, InvoicesError>;

    /// The invoices whose shipping cost or adjustments are charged to a fund of budget
    /// `budget`, in the order they were added (item 8).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn budget_invoices(
        &self,
        budget: elzevir_domain::acquisitions::budget::BudgetId,
    ) -> Result<Vec<FundInvoiceCost>, InvoicesError>;

    /// The adjustments of invoice `invoice`, in the order they were added (item 6).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn adjustments(&self, invoice: InvoiceId) -> Result<Vec<StoredAdjustment>, InvoicesError>;

    /// The library's reasons for adjustments, by name (item 7).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn adjustment_reasons(&self) -> Result<Vec<AdjustmentReason>, InvoicesError>;

    /// The lines received on invoice `invoice`, by basket, then title, then line
    /// (item 9).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn invoice_lines(
        &self,
        invoice: InvoiceId,
    ) -> Result<Vec<crate::order_receipts::InvoiceLine>, InvoicesError>;

    /// The lines of vendor `vendor` that wait to be received, by basket, then title,
    /// then line (receiving items 11 and 19).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn awaiting_lines(
        &self,
        vendor: VendorId,
    ) -> Result<Vec<crate::order_receipts::AwaitingLine>, InvoicesError>;

    /// The Items of line `line` still on order, which a receipt moves (receiving item
    /// 16), by Item.
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn items_on_order(
        &self,
        line: LineId,
    ) -> Result<Vec<crate::order_receipts::OrderedItem>, InvoicesError>;

    /// The Items of the lines received on `invoice`, by Item (receiving items 25 and 26).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn received_items(
        &self,
        invoice: InvoiceId,
    ) -> Result<Vec<crate::order_receipts::ReceivedItem>, InvoicesError>;

    /// The suggestion line `line` was ordered for, or the line it was split from, if any
    /// (receiving item 18).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn line_suggestion(
        &self,
        line: LineId,
    ) -> Result<Option<crate::order_receipts::LineSuggestion>, InvoicesError>;

    /// What each of `invoices` received, for those with any receipt (item 9, receiving
    /// item 19).
    ///
    /// # Errors
    /// [`InvoicesError::Unavailable`] when storage fails.
    fn receipt_counts(
        &self,
        invoices: &[InvoiceId],
    ) -> Result<
        std::collections::BTreeMap<InvoiceId, crate::order_receipts::ReceiptCount>,
        InvoicesError,
    >;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`InvoicesError`] when it is refused or storage fails.
    fn change_invoices(
        &self,
        actor: crate::staff::StaffId,
        command: InvoiceCommand,
    ) -> Result<InvoiceOutput, InvoicesError>;
}
