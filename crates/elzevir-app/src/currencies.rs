// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's currencies, as commands and a read port
//! (docs/specs/acquisitions/budgets.md, items 1 to 6).
//!
//! The rules of one currency are pure, in [`elzevir_domain::acquisitions::currency`]; the
//! rules between currencies (one code once, exactly one active) are checked by the writer
//! in the command's transaction.

use elzevir_domain::acquisitions::currency::{Currency, CurrencyCode};
use serde::{Deserialize, Serialize};

/// A change to the currencies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurrencyCommand {
    /// Adds a currency whose code is not in use. The first one must be active.
    Add(Currency),
    /// Saves a currency's symbol, rate and state; the code names it and does not change.
    Edit(Currency),
    /// Deletes a currency that is not active.
    Delete(CurrencyCode),
    /// Brings Koha's currencies with the switch (item 7).
    MigrateKoha(Box<crate::koha_migration::KohaCurrenciesBatch>),
}

impl CurrencyCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "acquisitions.add_currency",
            Self::Edit(_) => "acquisitions.edit_currency",
            Self::Delete(_) => "acquisitions.delete_currency",
            Self::MigrateKoha(_) => "acquisitions.migrate_koha_currencies",
        }
    }
}

/// What a currency write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrencyOutput {
    /// The currency is saved. When it became active, the one that was active before, now
    /// offered (item 3; Koha: `Koha::Acquisition::Currency::store`).
    Saved {
        /// The currency saved.
        code: CurrencyCode,
        /// The former active currency, if this one took its place.
        former_active: Option<CurrencyCode>,
    },
    /// The currency is gone.
    Deleted(CurrencyCode),
    /// The switch brought Koha's currencies (item 7).
    KohaMigrated(crate::koha_migration::KohaCurrenciesMigrated),
}

/// Why a currency write was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CurrencyChangeRefusal {
    /// The symbol or another field breaks its rule.
    #[error(transparent)]
    Invalid(#[from] elzevir_domain::acquisitions::currency::CurrencyRefusal),
    /// Another currency already has this code.
    #[error("the currency {0} already exists")]
    Taken(CurrencyCode),
    /// No currency has this code.
    #[error("there is no currency {0}")]
    Unknown(CurrencyCode),
    /// The change would leave the library without an active currency: the first one must
    /// be active, and the active one stays so until another takes its place (item 3).
    #[error("the library needs exactly one active currency")]
    NoActive,
    /// The active currency cannot be deleted (item 3).
    #[error("the active currency cannot be deleted")]
    ActiveDeleted,
    /// A purchase suggestion prices something in this currency, or a vendor names it; it
    /// can be archived (items 5 and 21; vendors.md, item 15).
    #[error("the currency {0} is in use")]
    InUse(CurrencyCode),
}

/// A storage failure, or a refusal, while reading or changing currencies.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CurrenciesError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] CurrencyChangeRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("currencies unavailable: {0}")]
    Unavailable(String),
}

/// The currencies, read and changed.
pub trait Currencies: Send + Sync {
    /// Every currency: the active one first, then the others by code.
    ///
    /// # Errors
    /// [`CurrenciesError::Unavailable`] when storage fails.
    fn currencies(&self) -> Result<Vec<Currency>, CurrenciesError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`CurrenciesError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: CurrencyCommand,
    ) -> Result<CurrencyOutput, CurrenciesError>;
}
