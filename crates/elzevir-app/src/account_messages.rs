// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about a patron's account: welcome, password change and payment receipt
//! (docs/specs/circulation/account-messages.md).

use elzevir_domain::account::{DebitType, PaymentKind};
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

use crate::notices::NoticeQueueError;

/// Something that happened to a patron's account and that the library may tell by e-mail
/// (items 3 and 4). The receipt of a payment is queued with the payment itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountMessage {
    /// The patron was added, at the desk or by registering.
    Welcome,
    /// The password was set by the staff, by the patron or through password recovery.
    PasswordChange,
}

/// The payment a receipt is about, as it was when recorded (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentAbout {
    /// A payment or a write-off.
    pub kind: PaymentKind,
    /// How much, positive.
    pub amount: Money,
    /// The debits it went to, in the order it paid them.
    pub lines: Vec<PaymentLine>,
}

/// A debit of a receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentLine {
    /// Why the patron owed it.
    pub debit: DebitType,
    /// The title of the Item's Instance, when the debit is about an Item.
    pub title: Option<String>,
    /// How much of it the payment covered, positive.
    pub paid: Money,
    /// What was left of it right after the payment.
    pub remaining: Money,
}

/// Queues the messages about an account.
pub trait AccountMessages: Send + Sync {
    /// Queues `message` for `patron` when the library sends it and the patron has an e-mail
    /// address; whether it did (items 1 and 2).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn queue(
        &self,
        patron: PatronId,
        message: AccountMessage,
        at: &Zoned,
    ) -> Result<bool, NoticeQueueError>;
}
