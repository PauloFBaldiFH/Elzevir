// SPDX-License-Identifier: GPL-3.0-or-later
//! Budgets and their funds, as commands and a read port
//! (docs/specs/acquisitions/budgets.md, items 8 to 15).
//!
//! The rules of one budget or fund, and of the fund tree, are pure, in
//! [`elzevir_domain::acquisitions`]; the writer reads the rows they need in the command's
//! transaction and applies them there.

use elzevir_domain::acquisitions::budget::{Budget, BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::fund::FundRefusal;
use serde::{Deserialize, Serialize};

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
    },
    /// Deletes a budget without funds (item 13).
    DeleteBudget(BudgetId),
}

impl BudgetCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::AddBudget(_) => "acquisitions.add_budget",
            Self::EditBudget { .. } => "acquisitions.edit_budget",
            Self::DeleteBudget(_) => "acquisitions.delete_budget",
        }
    }
}

/// What a budget write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetOutput {
    /// The budget is saved.
    BudgetSaved(BudgetId),
    /// The budget is gone.
    BudgetDeleted(BudgetId),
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
    /// No budget has this id.
    #[error("there is no such budget")]
    UnknownBudget(BudgetId),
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

/// The budgets, read and changed.
pub trait Budgets: Send + Sync {
    /// Every budget: active ones first, then the latest first day first.
    ///
    /// # Errors
    /// [`BudgetsError::Unavailable`] when storage fails.
    fn budgets(&self) -> Result<Vec<BudgetLine>, BudgetsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`BudgetsError`] when it is refused or storage fails.
    fn change_budgets(
        &self,
        actor: crate::staff::StaffId,
        command: BudgetCommand,
    ) -> Result<BudgetOutput, BudgetsError>;
}
