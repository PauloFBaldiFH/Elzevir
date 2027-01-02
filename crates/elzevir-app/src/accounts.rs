// SPDX-License-Identifier: GPL-3.0-or-later
//! Paying and writing off what a patron owes (docs/specs/circulation/account.md).

use crate::cash::{CashRegisterId, NoCashSession};
use crate::interlibrary::requests::RequestId;
use crate::loans::{RenewRefusal, Renewed};
use crate::patron_payment_methods::PaymentMethodId;
use elzevir_domain::account::{
    CreditType, DebitType, ManualKind, PaymentKind, PaymentRefusal, Reduction,
};
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::Source;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// Most debits one payment may name.
pub const MAX_LINES_PER_PAYMENT: usize = 200;

/// One line of a patron's account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AccountLineId(pub i64);

/// The name of one sending of the account form: the page that offers the form makes it, and
/// the account keeps it with the credit, so that the same form sent again is recognized
/// (account.md, item 37).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SendId(String);

/// Length of a [`SendId`]: 256 random bits in hexadecimal.
const SEND_ID_LENGTH: usize = 64;

impl SendId {
    /// The name as the page wrote it; `None` when no page of the Elzevir writes it so.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        (text.len() == SEND_ID_LENGTH && text.bytes().all(hex)).then(|| Self(text.to_owned()))
    }

    /// The name of a payment a terminal sends, from the `parts` that tell it from any other,
    /// so that the same message sent again after a dropped connection is recognized
    /// (docs/specs/circulation/sip2.md, item 32).
    #[must_use]
    pub fn of_terminal(parts: &[&str]) -> Self {
        let mut hash = Sha256::new();
        for part in parts {
            // The length keeps `ab`, `c` apart from `a`, `bc`.
            hash.update(part.len().to_be_bytes());
            hash.update(part.as_bytes());
        }
        Self(format!("{:x}", hash.finalize()))
    }

    /// The name of one of the things this sending asks for, from the `parts` that tell it from
    /// the others. A page sent again with something else typed asks for something else.
    #[must_use]
    pub fn of_part(&self, parts: &[&str]) -> Self {
        Self::of_terminal(&[&[self.as_str()], parts].concat())
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SendId {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or("not the name of a sending")
    }
}

impl From<SendId> for String {
    fn from(send: SendId) -> Self {
        send.0
    }
}

/// A payment or a write-off asked for at the desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentRequest {
    /// Who pays, or whose debt is written off.
    pub patron: PatronId,
    /// A payment or a write-off.
    pub kind: PaymentKind,
    /// How much.
    pub amount: Money,
    /// The debits to pay first, in their order; none means every debit.
    pub lines: Vec<AccountLineId>,
    /// The branch of the desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The method the payment was received in, when the staff say (item 51); only a payment
    /// has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<PaymentMethodId>,
    /// The cash register the money enters, where the library keeps one
    /// (docs/specs/circulation/cash-register.md, item 14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<CashRegisterId>,
    /// The form this request came from; none when it came from no form, as in the replay
    /// of a day of Koha.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<SendId>,
    /// The self-check terminal the payment was made at; none at the desk (item 56).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<AtTerminal>,
}

/// What a payment made at a self-check terminal has of its own (account.md, item 56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtTerminal {
    /// How the patron paid, as the terminal tells it: `00` is cash.
    pub paid_by: String,
    /// Whether what is over after every charge stays as the patron's credit; otherwise a
    /// payment of more than the patron's balance is refused.
    pub keeps_excess: bool,
}

impl AtTerminal {
    /// The method of the payment, as Koha names it: `SIP00`.
    #[must_use]
    pub fn method(&self) -> String {
        format!("SIP{}", self.paid_by)
    }

    /// Whether it was paid in cash (docs/specs/circulation/cash-register.md, item 24).
    #[must_use]
    pub fn is_cash(&self) -> bool {
        self.paid_by == "00"
    }
}

/// A line already recorded from the same form (account.md, item 37).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlreadyRecorded {
    /// The line it made.
    pub line: AccountLineId,
    /// How much.
    pub amount: Money,
    /// When, as an RFC 9557 timestamp of the library's time zone.
    pub at: Zoned,
    /// Whether the form asked for the same thing again: the same patron, kind and amount.
    pub same: bool,
}

/// A payment or write-off that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paid {
    /// The credit it made.
    pub credit: AccountLineId,
    /// What the patron owes now.
    pub owed: Money,
    /// The Items whose loss this settled to the last cent (lost-items.md, item 21): each may
    /// have got another lost status, or had its loan ended.
    pub items: Vec<ItemId>,
    /// The loans whose fine it paid whole and tried to renew.
    pub renewals: Vec<PaidRenewal>,
}

/// A late loan that the library tried to renew because its fine was paid whole
/// (docs/specs/circulation/renewal.md, item 6d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidRenewal {
    /// The Item on loan.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: String,
    /// The title of its Instance.
    pub title: String,
    /// The renewal, or why the loan stayed as it was.
    pub outcome: Result<Renewed, RenewRefusal>,
}

/// Why a payment or a write-off did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PayRefusal {
    /// No patron has this id.
    #[error("no such patron")]
    UnknownPatron,
    /// A debit named is not the patron's, owes nothing, or the list is too long.
    #[error("no such debit to pay")]
    UnknownLine,
    /// More lines at once than [`MAX_LINES_PER_PAYMENT`].
    #[error("more than {MAX_LINES_PER_PAYMENT} lines at once")]
    TooManyLines,
    /// The method is not in the register: another account removed it meanwhile.
    #[error("no such payment method")]
    UnknownMethod,
    /// The library requires the method of a payment, from where that was decided (item 54).
    #[error("the payment does not state its method")]
    MethodRequired {
        /// Where the choice comes from.
        origin: Source,
        /// The register has no method to state.
        none_to_state: bool,
    },
    /// A write-off, a replacement or a compensation receives no money, so it has no method.
    #[error("only a payment has a payment method")]
    NothingReceived,
    /// The money has no session of a cash register to go into.
    #[error(transparent)]
    NoSession(#[from] NoCashSession),
    /// The amount does not fit what is owed.
    #[error(transparent)]
    Amount(#[from] PaymentRefusal),
    /// The form was sent before and its credit is on the account.
    #[error("this form was already recorded")]
    AlreadyRecorded(Box<AlreadyRecorded>),
}

impl PayRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::UnknownLine => "account-error-unknown-line",
            Self::TooManyLines => "account-error-too-many-lines",
            Self::UnknownMethod => "account-error-unknown-method",
            Self::MethodRequired {
                none_to_state: false,
                ..
            } => "account-error-method-required",
            Self::MethodRequired {
                none_to_state: true,
                ..
            } => "account-error-method-required-none",
            Self::NothingReceived => "account-error-nothing-received",
            Self::NoSession(refusal) => refusal.message_key(),
            Self::Amount(PaymentRefusal::NotPositive) => "account-error-not-positive",
            Self::Amount(PaymentRefusal::OverDue { .. }) => "account-error-over-due",
            Self::AlreadyRecorded(_) => "account-error-form-used",
        }
    }
}

/// Most characters of the note of a void (account.md, item 28).
pub const MAX_VOID_NOTE_CHARS: usize = 1_000;

/// A credit to void, asked for at the desk (account.md, items 28 to 33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoidRequest {
    /// Whose credit.
    pub patron: PatronId,
    /// The credit.
    pub line: AccountLineId,
    /// Why, when the staff say.
    pub note: Option<String>,
    /// The branch of the desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The cash register of the desk, for a payment whose session is over
    /// (docs/specs/circulation/cash-register.md, item 18).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<CashRegisterId>,
    /// The staff say that no money had left for this refund handed to the patron, so its payout
    /// is voided with it (item 48a). Not said, the patron has the money and owes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_money_left: bool,
}

/// A void that happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Voided {
    /// The `VOID` debit it made, or the payout voided with a refund no money left for.
    pub void: AccountLineId,
    /// The credit's amount, positive.
    pub amount: Money,
    /// What the patron owes now.
    pub owed: Money,
}

/// Why a credit was not voided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VoidRefusal {
    /// No patron has this id.
    #[error("no such patron")]
    UnknownPatron,
    /// The line is not one of the patron's.
    #[error("no such line")]
    UnknownLine,
    /// The line is a debit (Koha: `IsNotCredit`).
    #[error("only a credit is voided")]
    NotACredit,
    /// The credit is void already.
    #[error("the credit is void already")]
    AlreadyVoid,
    /// The note is longer than [`MAX_VOID_NOTE_CHARS`].
    #[error("the note is too long")]
    NoteTooLong,
    /// The staff say that no money left, of a credit that is no refund handed to the patron.
    #[error("the credit was not handed to the patron")]
    NotHanded,
    /// The payment was in a drawer, and no session is open to take it out of.
    #[error(transparent)]
    NoSession(#[from] NoCashSession),
}

impl VoidRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::UnknownLine | Self::NotACredit | Self::NotHanded => "account-error-not-voidable",
            Self::AlreadyVoid => "account-error-already-void",
            Self::NoteTooLong => "account-error-note-too-long",
            Self::NoSession(refusal) => refusal.message_key(),
        }
    }
}

/// Most characters of the reason of a manual entry (account.md, item 38).
pub const MAX_ENTRY_REASON_CHARS: usize = 500;

/// A charge or a credit put on an account by hand (account.md, items 38 to 42).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualEntry {
    /// Whose account.
    pub patron: PatronId,
    /// A charge or a credit.
    pub kind: ManualKind,
    /// How much, above zero.
    pub amount: Money,
    /// Why; the staff and the patron read it (item 39).
    pub reason: String,
    /// The Item it is about, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub barcode: Option<String>,
    /// The branch of the desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The form this entry came from.
    pub send: SendId,
}

/// A manual charge about a request of the patron to another library
/// (docs/specs/circulation/interlibrary-loan.md, items 81 to 83).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestCharge {
    /// The charge.
    pub entry: ManualEntry,
    /// Which request; `None` in a log that forgot who asked.
    pub request: Option<RequestId>,
}

impl ManualEntry {
    /// The entry as stored: the texts trimmed, an empty barcode as none.
    ///
    /// # Errors
    ///
    /// A [`ManualEntryRefusal`] for the amount or the reason.
    pub fn checked(&self) -> Result<Self, ManualEntryRefusal> {
        if self.amount.0 <= 0 {
            return Err(ManualEntryRefusal::NotPositive);
        }
        let barcode = self.barcode.as_deref().map(str::trim);
        Ok(Self {
            reason: checked_reason(&self.reason)?,
            barcode: barcode.filter(|text| !text.is_empty()).map(str::to_owned),
            ..self.clone()
        })
    }
}

/// The reason as stored, trimmed.
fn checked_reason(reason: &str) -> Result<String, BadReason> {
    let reason = reason.trim();
    if reason.is_empty() {
        Err(BadReason::Missing)
    } else if reason.chars().count() > MAX_ENTRY_REASON_CHARS {
        Err(BadReason::TooLong)
    } else {
        Ok(reason.to_owned())
    }
}

/// Why a reason is not taken (account.md, item 42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BadReason {
    /// It is missing.
    #[error("the entry needs a reason")]
    Missing,
    /// It is longer than [`MAX_ENTRY_REASON_CHARS`].
    #[error("the reason is too long")]
    TooLong,
}

impl BadReason {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Missing => "account-manual-error-reason",
            Self::TooLong => "account-manual-error-reason-long",
        }
    }
}

/// A manual entry that was posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManualPosted {
    /// The line it made.
    pub line: AccountLineId,
    /// What the patron owes now.
    pub owed: Money,
    /// The credits that paid debts right after, when the library uses them by itself
    /// (item 40).
    pub credits: Option<CreditsUsed>,
}

/// Why a manual entry was not posted (item 42).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManualEntryRefusal {
    /// No patron has this id.
    #[error("no such patron")]
    UnknownPatron,
    /// Nothing, or less than nothing.
    #[error("the amount must be more than zero")]
    NotPositive,
    /// The reason is missing or too long.
    #[error(transparent)]
    Reason(#[from] BadReason),
    /// No Item has the barcode.
    #[error("no such item")]
    UnknownItem,
    /// The request to another library is not of this patron, or is not there.
    #[error("the request is not of this patron")]
    NotTheirRequest,
    /// The form was sent before and its line is on the account.
    #[error("this form was already recorded")]
    AlreadyRecorded(Box<AlreadyRecorded>),
}

impl ManualEntryRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::NotPositive => "account-error-not-positive",
            Self::Reason(reason) => reason.message_key(),
            Self::UnknownItem => "account-manual-error-item",
            Self::NotTheirRequest => "account-manual-error-request",
            Self::AlreadyRecorded(_) => "account-error-form-used",
        }
    }
}

/// A discount on a charge, or a refund of what was paid of it (account.md, items 45 to 49).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReduceCharge {
    /// Whose account.
    pub patron: PatronId,
    /// The charge.
    pub line: AccountLineId,
    /// A discount or a refund.
    pub reduction: Reduction,
    /// How much, above zero.
    pub amount: Money,
    /// Why; the staff and the patron read it (item 39).
    pub reason: String,
    /// The branch of the desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The form this came from.
    pub send: SendId,
    /// The method the money of a refund was handed back in, when the staff say
    /// (docs/specs/circulation/cash-register.md, item 38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<PaymentMethodId>,
    /// The cash register it came out of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<CashRegisterId>,
}

impl ReduceCharge {
    /// The request as stored: the reason trimmed.
    ///
    /// # Errors
    ///
    /// A [`ReduceRefusal`] for the amount or the reason.
    pub fn checked(&self) -> Result<Self, ReduceRefusal> {
        if self.amount.0 <= 0 {
            return Err(ReduceRefusal::NotPositive);
        }
        Ok(Self {
            reason: checked_reason(&self.reason)?,
            ..self.clone()
        })
    }
}

/// A discount or a refund that was posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reduced {
    /// The credit it made.
    pub credit: AccountLineId,
    /// The `PAYOUT` debit, when the money was handed to the patron.
    pub payout: Option<AccountLineId>,
    /// What the patron owes now.
    pub owed: Money,
    /// The Items whose loss this settled to the last cent (lost-items.md, item 21): each may
    /// have got another lost status, or had its loan ended.
    pub items: Vec<ItemId>,
    /// The loan whose fine it paid whole and tried to renew.
    pub renewals: Vec<PaidRenewal>,
}

/// Why a charge was neither discounted nor refunded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReduceRefusal {
    /// No patron has this id.
    #[error("no such patron")]
    UnknownPatron,
    /// The line is not a charge of the patron, or is a payout or a void (item 48).
    #[error("no such charge")]
    UnknownCharge,
    /// Nothing, or less than nothing.
    #[error("the amount must be more than zero")]
    NotPositive,
    /// The reason is missing or too long.
    #[error(transparent)]
    Reason(#[from] BadReason),
    /// A discount of more than the charge owes.
    #[error("the charge owes only {most:?}")]
    MoreThanOwed {
        /// The most it may be.
        most: Money,
    },
    /// A refund of more than what may be given back.
    #[error("only {most:?} may be given back")]
    MoreThanGiven {
        /// The most it may be.
        most: Money,
    },
    /// The method is not in the list: another account removed it meanwhile.
    #[error("no such payment method")]
    UnknownMethod,
    /// The money has no session of a cash register to come out of.
    #[error(transparent)]
    NoSession(#[from] NoCashSession),
    /// The form was sent before and its credit is on the account.
    #[error("this form was already recorded")]
    AlreadyRecorded(Box<AlreadyRecorded>),
}

impl ReduceRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::UnknownCharge => "account-reduce-error-charge",
            Self::NotPositive => "account-error-not-positive",
            Self::Reason(reason) => reason.message_key(),
            Self::MoreThanOwed { .. } => "account-reduce-error-owed",
            Self::MoreThanGiven { .. } => "account-reduce-error-given",
            Self::UnknownMethod => "account-error-unknown-method",
            Self::NoSession(refusal) => refusal.message_key(),
            Self::AlreadyRecorded(_) => "account-error-form-used",
        }
    }
}

/// Pays the debts of an account with the credits waiting on it (account.md, item 40).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseCredits {
    /// Whose account.
    pub patron: PatronId,
    /// The branch of the desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// Credits that paid debts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditsUsed {
    /// How much of the debt they paid.
    pub used: Money,
    /// The credits that paid something and the debts they paid.
    pub lines: Vec<AccountLineId>,
    /// What the patron owes now.
    pub owed: Money,
    /// The Items whose loss this settled to the last cent (lost-items.md, item 21): each may
    /// have got another lost status, or had its loan ended.
    pub items: Vec<ItemId>,
    /// The loans whose fine they paid whole and tried to renew.
    pub renewals: Vec<PaidRenewal>,
}

/// Why no credit was used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UseCreditsRefusal {
    /// No patron has this id.
    #[error("no such patron")]
    UnknownPatron,
    /// No credit has anything left, or nothing is owed.
    #[error("no credit left, or no debt to pay with it")]
    NothingToUse,
}

impl UseCreditsRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::NothingToUse => "account-error-no-credit",
        }
    }
}

/// What a line of the account is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineKind {
    /// The patron owes.
    Debit(DebitType),
    /// The patron owes less.
    Credit(CreditType),
}

impl LineKind {
    /// Every kind, the debits first.
    pub fn all() -> impl Iterator<Item = Self> {
        let debits = DebitType::ALL.into_iter().map(Self::Debit);
        debits.chain(CreditType::ALL.into_iter().map(Self::Credit))
    }

    /// The number a report has for it: the debits from 1 and the credits from 101, each in
    /// the order of its list (docs/specs/operations/reports.md, "Accounts in a report").
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Debit(debit) => debit as u8 + 1,
            Self::Credit(credit) => credit as u8 + 101,
        }
    }

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::Debit(debit) => match debit {
                DebitType::Account => "enrolment",
                DebitType::AccountRenew => "enrolment-renewal",
                DebitType::ArticleRequest => "article-request",
                DebitType::Lost => "lost-item",
                DebitType::Manual => "manual-charge",
                DebitType::NewCard => "new-card",
                DebitType::Overdue => "overdue",
                DebitType::Payout => "payout",
                DebitType::Processing => "processing",
                DebitType::Rent => "rental",
                DebitType::RentDaily => "daily-rental",
                DebitType::RentDailyRenew => "daily-rental-renewal",
                DebitType::RentRenew => "rental-renewal",
                DebitType::Reserve => "hold",
                DebitType::ReserveExpired => "hold-expired",
                DebitType::Void => "void",
                DebitType::Sale => "sale",
            },
            Self::Credit(credit) => match credit {
                CreditType::Cancellation => "cancellation",
                CreditType::Compensation => "compensation",
                CreditType::Credit => "credit",
                CreditType::Discount => "discount",
                CreditType::Forgiven => "forgiven",
                CreditType::LostFound => "lost-item-found",
                CreditType::Overpayment => "overpayment",
                CreditType::Payment => "payment",
                CreditType::ProcessingFound => "processing-returned",
                CreditType::Purchase => "purchase",
                CreditType::Refund => "refund",
                CreditType::Replacement => "replacement",
                CreditType::Writeoff => "write-off",
            },
        }
    }
}

/// A line of a patron's account as the staff see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountLine {
    /// Which line.
    pub id: AccountLineId,
    /// Debit or credit, and why.
    pub kind: LineKind,
    /// The day it was made.
    pub day: Date,
    /// The amount: positive for a debit, negative for a credit.
    pub amount: Money,
    /// What is left of it: still owed for a debit, not yet used for a credit.
    pub outstanding: Money,
    /// The Item's barcode, when the line is about an Item.
    pub barcode: Option<String>,
    /// Why the staff posted a manual charge or credit, a discount or a refund (item 39);
    /// none on any other line.
    pub reason: Option<String>,
    /// The method a payment was received in, when it was said (item 51).
    pub method: Option<String>,
    /// The number its receipt was given (receipts.md, item 7); none when the library numbers
    /// no receipts of its type, and on every charge.
    pub receipt_number: Option<String>,
    /// How much of a charge may be given back (item 47); zero on any other line.
    pub refundable: Money,
    /// How much may be discounted of a charge (item 45); zero on any other line.
    pub discountable: Money,
    /// How much was given back already of the charges a credit paid, so that a void warns first
    /// (item 32a); zero on any other line.
    pub given_back: Money,
    /// Whether the line has the status `VOID`: a credit voided (item 32), or the payout voided
    /// with it (item 48a).
    pub void: bool,
    /// Whether it is a refund handed to the patron, so that a void asks whether the money had
    /// left (item 48a).
    pub handed: bool,
}

/// A debit a credit paid, as its receipt lists it (receipts.md, item 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidDebit {
    /// Why the patron owed it.
    pub kind: LineKind,
    /// The title of the Item's Instance, when the debit is about an Item.
    pub title: Option<String>,
    /// How much of it the credit paid, positive.
    pub amount: Money,
}

/// A credit with what its receipt prints (docs/specs/circulation/receipts.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditReceipt {
    /// The credit.
    pub credit: AccountLine,
    /// The name of the branch where it was made, when known.
    pub branch: Option<String>,
    /// The debits it paid, in the order it paid them.
    pub paid: Vec<PaidDebit>,
    /// What the patron owes now (item 8 of account.md).
    pub owed: Money,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_line_has_a_term_of_its_own() {
        let terms: std::collections::BTreeSet<_> = LineKind::all().map(LineKind::term).collect();
        assert_eq!(terms.len(), LineKind::all().count());
    }

    #[test]
    fn a_sending_is_named_as_the_page_writes_it() {
        let name = "0123456789abcdef".repeat(4);
        assert_eq!(SendId::parse(&name).unwrap().as_str(), name);
        for wrong in [
            "",
            "abc",
            &name.to_uppercase(),
            &format!("{name}0"),
            &name.replace('0', "g"),
        ] {
            assert_eq!(SendId::parse(wrong), None, "{wrong}");
        }
        assert!(serde_json::from_str::<SendId>("\"abc\"").is_err());
    }
}
