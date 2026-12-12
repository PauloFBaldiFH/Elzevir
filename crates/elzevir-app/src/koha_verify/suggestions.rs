// SPDX-License-Identifier: GPL-3.0-or-later
//! The purchase suggestions, by `suggestionid`
//! (docs/specs/acquisitions/suggestions.md, item 29).

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::{CurrencyCode, CurrencyState};
use elzevir_domain::suggestion::SuggestionStatus;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};
use crate::koha_migration::{KohaPlan, KohaSuggestionCost};

/// A suggestion as the Elzevir holds it, with its patron as Koha's number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSuggestion {
    /// The status.
    pub status: SuggestionStatus,
    /// The title.
    pub title: String,
    /// The `borrowernumber` of its patron, when it has one that came from Koha.
    pub patron: Option<String>,
    /// The Koha number of its fund, when it has one that came from Koha (budgets.md,
    /// item 22).
    pub fund: Option<String>,
    /// Its price.
    pub price: Option<Amount>,
    /// The currency of its price.
    pub currency: Option<CurrencyCode>,
}

/// Compares each suggestion the dump brings with the one the switch wrote: status, title,
/// patron, fund, price and currency. A patron that did not come, or was anonymized since,
/// is expected to be gone from the suggestion; so is a fund that did not come, and a
/// currency name without a code is expected as the active currency (budgets.md, item 22).
pub(super) fn suggestions(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Suggestions);
    let mut seen = BTreeSet::new();
    for row in &plan.suggestions {
        let number = row.id.to_string();
        check.in_dump += 1;
        seen.insert(number.clone());
        let expected = match row.suggestion() {
            Ok(expected) => expected,
            Err(why) => {
                check.explain(Cause::Suggestion(why), &number);
                continue;
            }
        };
        let Some(stored) = found.suggestions.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        let patron = expected
            .patron
            .map(|patron| patron.to_string())
            .filter(|patron| {
                found
                    .patrons
                    .get(patron)
                    .is_some_and(|stored| !stored.anonymized)
            });
        let cost = &expected.cost;
        let fund_number = cost
            .fund
            .map(|number| number.to_string())
            .filter(|number| found.funds.contains_key(number));
        let columns = [
            ("STATUS", stored.status == expected.status),
            ("title", stored.title == expected.title),
            ("suggestedby", stored.patron == patron),
            ("budgetid", stored.fund == fund_number),
            ("price", stored.price == cost.price),
            ("currency", stored.currency == currency_of(cost, found)),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    for number in found.suggestions.keys() {
        if !seen.contains(number) {
            check.differ(number, Unexplained::Extra);
        }
    }
    sorted(check)
}

/// The currency a price comes in: the code the switch gave Koha's name, or else the
/// active currency; none without a price.
fn currency_of(cost: &KohaSuggestionCost, found: &Footprint) -> Option<CurrencyCode> {
    cost.price?;
    cost.currency
        .as_ref()
        .and_then(|name| found.currencies.get(name))
        .or_else(|| {
            found
                .currencies
                .values()
                .find(|currency| currency.state == CurrencyState::Active)
        })
        .map(|currency| currency.code)
}
