// SPDX-License-Identifier: GPL-3.0-or-later
//! Paying and writing off what a patron owes (docs/specs/circulation/account.md).

use elzevir_domain::account::{CreditType, DebitType, PaymentKind, PaymentRefusal};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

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
    /// The form this request came from; none when it came from no form, as in the replay
    /// of a day of Koha.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<SendId>,
}

/// A credit already recorded from the same form (account.md, item 37).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlreadyRecorded {
    /// The credit.
    pub credit: AccountLineId,
    /// How much.
    pub amount: Money,
    /// When, as an RFC 9557 timestamp of the library's time zone.
    pub at: Zoned,
    /// Whether the form asked for the same thing again: the same patron, kind and amount.
    pub same: bool,
}

/// A payment or write-off that happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paid {
    /// The credit it made.
    pub credit: AccountLineId,
    /// What the patron owes now.
    pub owed: Money,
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
}

/// A void that happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Voided {
    /// The `VOID` debit it made.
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
}

impl VoidRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::UnknownLine | Self::NotACredit => "account-error-not-voidable",
            Self::AlreadyVoid => "account-error-already-void",
            Self::NoteTooLong => "account-error-note-too-long",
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
    /// Whether the line has the status `VOID`: a credit voided (item 32).
    pub void: bool,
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
