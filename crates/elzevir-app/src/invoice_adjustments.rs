// SPDX-License-Identifier: GPL-3.0-or-later
//! Invoices' adjustments and the library's list of reasons for them, as changes of the
//! invoices' commands (docs/specs/acquisitions/receiving.md, items 6 and 7).
//!
//! The rules of one adjustment are pure, in
//! [`elzevir_domain::acquisitions::adjustment`]; the writer checks the invoice, the fund
//! and the version read in the command's transaction.

use elzevir_domain::acquisitions::adjustment::Adjustment;
use elzevir_domain::acquisitions::fund::FundId;
use serde::{Deserialize, Serialize};

use crate::accounts::SendId;
use crate::invoices::InvoiceId;

/// Internal identifier of an adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AdjustmentId(pub i64);

/// An adjustment as staff filled it in, with the fund it is charged to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceAdjustment {
    /// Its fields.
    pub adjustment: Adjustment,
    /// The fund it is charged to (Koha: `budget_id`); none counts nowhere (item 8).
    pub fund: Option<FundId>,
}

/// A change to an invoice's adjustments (item 6; Koha: `invoice.pl`, `cud-mod_adj` and
/// `cud-del_adj`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdjustmentChange {
    /// A new adjustment of an invoice, open or closed.
    Add {
        /// The invoice.
        invoice: InvoiceId,
        /// The adjustment.
        adjustment: InvoiceAdjustment,
        /// The sending of the form, so that the same one sent twice is done once
        /// (docs/specs/acquisitions/orders.md, item 29).
        #[serde(default)]
        send: Option<SendId>,
    },
    /// What an adjustment becomes.
    Edit {
        /// The adjustment.
        id: AdjustmentId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        adjustment: InvoiceAdjustment,
    },
    /// The adjustment is gone.
    Delete {
        /// The adjustment.
        id: AdjustmentId,
        /// The version the person read.
        row_version: i64,
    },
}

/// A reason of the library's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AdjustmentReasonId(pub i64);

/// A reason as the library named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdjustmentReason {
    /// Which reason.
    pub id: AdjustmentReasonId,
    /// Its name.
    pub name: String,
}

/// A change to the list of reasons (item 7). An adjustment keeps the name it was given,
/// so renaming or removing a reason changes no adjustment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdjustmentReasonChange {
    /// A new reason.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name for a reason.
    Rename {
        /// The reason.
        id: AdjustmentReasonId,
        /// Its new name.
        name: String,
    },
    /// The reason is no longer offered.
    Remove {
        /// The reason.
        id: AdjustmentReasonId,
    },
}

/// An adjustment as stored, with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAdjustment {
    /// The adjustment.
    pub id: AdjustmentId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Its invoice.
    pub invoice: InvoiceId,
    /// Its fields and fund.
    pub adjustment: InvoiceAdjustment,
}
