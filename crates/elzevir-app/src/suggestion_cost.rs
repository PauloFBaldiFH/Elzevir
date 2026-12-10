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

/// A fund staff may give a suggestion (budgets item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundChoice {
    /// The fund.
    pub id: FundId,
    /// Its code.
    pub code: String,
    /// Its name.
    pub name: String,
    /// The description of its budget, which groups the funds offered.
    pub budget: String,
    /// Whether its budget is active; only the suggestion's own fund is offered from an
    /// inactive one.
    pub active: bool,
}

/// A currency a price may be in (budgets item 21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrencyChoice {
    /// The currency.
    pub code: CurrencyCode,
    /// Whether it is the library's own, the one chosen by default.
    pub active: bool,
}

/// What the staff form offers for a suggestion's cost: the funds the staff member may use
/// in active budgets and the currencies not archived, each list keeping what the
/// suggestion already names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CostChoices {
    /// Funds, by budget (active ones first, then the latest), then by code.
    pub funds: Vec<FundChoice>,
    /// Currencies, the active one first, then by code; empty in a library without
    /// currencies.
    pub currencies: Vec<CurrencyChoice>,
}
