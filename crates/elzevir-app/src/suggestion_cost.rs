// SPDX-License-Identifier: GPL-3.0-or-later
//! The fund, price and currency staff give a purchase suggestion, and its total
//! (docs/specs/acquisitions/budgets.md, item 21).

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use serde::{Deserialize, Serialize};

/// A price and the currency it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionPrice {
    /// The price of one copy, zero or more.
    pub amount: Amount,
    /// Its currency; `None` saves it in the active currency, or with none in a library
    /// without currencies.
    pub currency: Option<CurrencyCode>,
}

/// What staff give a suggestion beside its fields: a fund and a price, each optional.
/// A currency without a price cannot be written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionCost {
    /// The fund to order from.
    pub fund: Option<FundId>,
    /// The price of one copy.
    pub price: Option<SuggestionPrice>,
}

/// A suggestion's cost as stored, with the total the writer computed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CostRead {
    /// The fund and price as saved; a price saved without a currency reads with the
    /// active currency the writer gave it.
    pub cost: SuggestionCost,
    /// The price times the copies times the rate when saved, in the library's currency;
    /// `None` without a price.
    pub total: Option<Amount>,
}
