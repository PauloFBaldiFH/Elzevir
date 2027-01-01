// SPDX-License-Identifier: GPL-3.0-or-later
//! Budgets and their funds, as commands and a read port
//! (docs/specs/acquisitions/budgets.md, items 8 to 15).
//!
//! The rules of one budget or fund, and of the fund tree, are pure, in
//! [`elzevir_domain::acquisitions`]; the writer reads the rows they need in the command's
//! transaction and applies them there.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::{Budget, BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::budget_copy::{CopyOptions, CopyRefusal};
use elzevir_domain::acquisitions::fund::{Fund, FundCode, FundId, FundRefusal};
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::catalog::BranchId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::accounts::SendId;
use crate::read_mark::ReadMark;
use crate::staff::StaffId;

/// A fund as staff fill it in: its fields, its owner and its users (item 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundDraft {
    /// Its fields; the parent, when given, is a fund of the same budget.
    pub fund: Fund,
    /// The staff account that owns it.
    pub owner: Option<StaffId>,
    /// The staff accounts named as its users.
    pub users: BTreeSet<StaffId>,
}

/// A budget copied to close the year (item 24): the copy's description and days, and
/// what else the copy does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetCopy {
    /// The budget copied.
    pub from: BudgetId,
    /// The copy's description.
    pub description: String,
    /// The copy's first day.
    pub first_day: Date,
    /// The copy's last day.
    pub last_day: Date,
    /// The amounts' change, zeroed funds, and the original made inactive.
    pub options: CopyOptions,
    /// The sending of the form, so that the same one sent twice makes one copy (item 29).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<SendId>,
}

/// The order lines of a budget that are still awaited, moved at the year close to the funds
/// with the same codes in another budget (item 25; orders.md, item 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineMove {
    /// The budget closed.
    pub from: BudgetId,
    /// The active budget that takes the lines.
    pub to: BudgetId,
    /// Whether each fund's unspent amount is added to its match. Koha:
    /// `move_remaining_unspent`.
    pub move_unspent: bool,
    /// Whether what was spent is summed with tax (item 19).
    pub include_tax: bool,
    /// How prices are rounded before they are summed (item 19).
    pub rounding: PriceRounding,
}

/// What the year close did with one fund of the budget closed (item 26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundMoved {
    /// The fund.
    pub fund: FundId,
    /// Its code.
    pub code: FundCode,
    /// The fund with the same code in the other budget; `None` when there is none, so its
    /// lines stayed.
    pub to: Option<FundId>,
    /// How many lines moved.
    pub lines: usize,
    /// What was added to the match's amount; nothing when not asked, nothing was left or an
    /// earlier close had already carried it.
    pub unspent_moved: Amount,
    /// The day an earlier close carried what this fund left unspent, when it was asked for
    /// again: money is carried once (budgets.md, item 25).
    pub carried_on: Option<Date>,
}

/// A change to the budgets or their funds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetCommand {
    /// Adds a budget.
    AddBudget(Budget),
    /// Saves a budget's description, days, total and flags. A total below what its top
    /// funds were given is refused (item 10).
    EditBudget {
        /// The budget.
        id: BudgetId,
        /// What it becomes.
        budget: Budget,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Deletes a budget without funds (item 13).
    DeleteBudget(BudgetId),
    /// Copies a budget with all its funds, their owners and users, in one write (items 24
    /// and 26).
    CopyBudget(BudgetCopy),
    /// Moves the lines still awaited to the funds with the same codes in another budget, in
    /// one write (items 25 and 26).
    MoveLines(LineMove),
    /// Adds a fund to an unlocked budget (items 9 to 12). `desk` is the branch the staff
    /// member works at, which a fund's rule may name.
    AddFund {
        /// The budget.
        budget: BudgetId,
        /// The fund.
        draft: FundDraft,
        /// The staff member's desk.
        desk: Option<BranchId>,
    },
    /// Saves a fund, moving it when its parent changes (items 9 to 12).
    EditFund {
        /// The fund.
        id: FundId,
        /// What it becomes.
        draft: FundDraft,
        /// The staff member's desk.
        desk: Option<BranchId>,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Deletes a fund without funds under it (item 13).
    DeleteFund {
        /// The fund.
        id: FundId,
        /// The staff member's desk.
        desk: Option<BranchId>,
    },
    /// Adds a Koha budget with its funds, parents first, as Koha had them: amounts given
    /// beyond the rule of item 10 come too (item 22). A budget an earlier switch brought,
    /// still there, is left as it is.
    MigrateKoha(Box<crate::koha_migration::KohaBudget>),
}

impl BudgetCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::AddBudget(_) => "acquisitions.add_budget",
            Self::EditBudget { .. } => "acquisitions.edit_budget",
            Self::DeleteBudget(_) => "acquisitions.delete_budget",
            Self::CopyBudget(_) => "acquisitions.copy_budget",
            Self::MoveLines(_) => "acquisitions.move_order_lines",
            Self::AddFund { .. } => "acquisitions.add_fund",
            Self::EditFund { .. } => "acquisitions.edit_fund",
            Self::DeleteFund { .. } => "acquisitions.delete_fund",
            Self::MigrateKoha(_) => "acquisitions.migrate_koha_budget",
        }
    }

    /// Whether this command changes a fund rather than a budget: fund commands need the
    /// permission `funds` or `all_funds` (item 15).
    #[must_use]
    pub const fn changes_a_fund(&self) -> bool {
        matches!(
            self,
            Self::AddFund { .. } | Self::EditFund { .. } | Self::DeleteFund { .. }
        )
    }

    /// The permission it needs (budgets.md, item 15).
    ///
    /// Koha: `acquisition.budget_manage` and `budget_manage_all` for a fund,
    /// `acquisition.period_manage` for the rest.
    #[must_use]
    pub const fn permission(&self) -> crate::staff::Permission {
        if self.changes_a_fund() {
            crate::staff::Permission::Funds
        } else {
            crate::staff::Permission::Budgets
        }
    }
}

/// What a budget write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetOutput {
    /// The budget is saved.
    BudgetSaved(BudgetId),
    /// The budget is gone.
    BudgetDeleted(BudgetId),
    /// The fund is saved.
    FundSaved(FundId),
    /// The fund is gone.
    FundDeleted(FundId),
    /// The budget was copied (item 24).
    Copied {
        /// The copy.
        id: BudgetId,
        /// Funds copied with it.
        funds: usize,
    },
    /// The lines still awaited moved (item 26): each fund of the budget closed, by code.
    LinesMoved(Vec<FundMoved>),
    /// A Koha budget came with its funds (item 22).
    Switched {
        /// The budget.
        id: BudgetId,
        /// Whether an earlier switch had brought it, so it was left as it is.
        again: bool,
        /// Funds added.
        funds: usize,
        /// Funds whose branch the switch did not bring, which came without one.
        branches_missing: usize,
        /// Owners and users whose staff account is not here, left off their fund.
        staff_missing: usize,
    },
}

/// Why a budget write was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BudgetChangeRefusal {
    /// The budget breaks one of its rules.
    #[error(transparent)]
    Budget(#[from] BudgetRefusal),
    /// A fund breaks one of its rules.
    #[error(transparent)]
    Fund(#[from] FundRefusal),
    /// The copy's percentage, step, description, days or amounts are refused (item 24).
    #[error(transparent)]
    Copy(#[from] CopyRefusal),
    /// The form was already sent, and this is the copy it made (item 29).
    #[error("the form was already sent")]
    AlreadySent(BudgetId),
    /// No budget has this id.
    #[error("there is no such budget")]
    UnknownBudget(BudgetId),
    /// No fund has this id.
    #[error("there is no such fund")]
    UnknownFund(FundId),
    /// Someone changed the budget or the fund since the form read it.
    #[error("it changed since it was read")]
    Stale,
    /// The budget is locked, so its funds stay as they are (item 8).
    #[error("the budget is locked")]
    Locked,
    /// Lines are moved to another budget, not to the one they are in (item 25). Koha:
    /// `MoveOrders` does nothing.
    #[error("the lines are already in this budget")]
    SameBudget,
    /// Lines are moved to an active budget only (item 25). Koha: `MoveOrders` does nothing.
    #[error("the budget is not active")]
    Inactive,
    /// Another fund of the budget has this code (item 9).
    #[error("the budget already has a fund {}", .0.as_str())]
    CodeTaken(FundCode),
    /// The staff member may not edit this fund, or the fund it would go under (item 12).
    #[error("this fund is not one you may edit")]
    NotYours,
    /// The branch named does not exist.
    #[error("there is no such branch")]
    UnknownBranch(BranchId),
    /// The owner or a user named is not a staff account.
    #[error("there is no such staff account")]
    UnknownStaff(StaffId),
    /// Order lines name the fund, so it is not deleted (orders.md, item 10; Koha deletes
    /// the lines with the fund).
    #[error("{lines} order lines name the fund")]
    FundHasLines {
        /// How many lines name it.
        lines: usize,
    },
    /// Invoices charge their shipping cost to the fund, so it is not deleted
    /// (receiving.md, item 5; Koha's foreign key sets the invoice's fund to NULL).
    #[error("{invoices} invoices name the fund")]
    FundHasInvoices {
        /// How many invoices name it.
        invoices: usize,
    },
}

/// A storage failure, or a refusal, while reading or changing budgets.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BudgetsError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] BudgetChangeRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("budgets unavailable: {0}")]
    Unavailable(String),
}

/// A budget as the list shows it (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetLine {
    /// The budget.
    pub id: BudgetId,
    /// Its fields.
    pub budget: Budget,
    /// How many funds it has.
    pub funds: usize,
}

/// A fund as its budget's page shows it (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundLine {
    /// The fund.
    pub id: FundId,
    /// Its fields, owner and users.
    pub draft: FundDraft,
}

/// The budgets, read and changed.
pub trait Budgets: Send + Sync {
    /// Every budget: active ones first, then the latest first day first.
    ///
    /// # Errors
    /// [`BudgetsError::Unavailable`] when storage fails.
    fn budgets(&self) -> Result<Vec<BudgetLine>, BudgetsError>;

    /// The funds of `budget`, by code without case; the page builds the tree from their
    /// parents.
    ///
    /// # Errors
    /// [`BudgetsError::Unavailable`] when storage fails.
    fn funds(&self, budget: BudgetId) -> Result<Vec<FundLine>, BudgetsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`BudgetsError`] when it is refused or storage fails.
    fn change_budgets(
        &self,
        actor: StaffId,
        command: BudgetCommand,
    ) -> Result<BudgetOutput, BudgetsError>;
}
