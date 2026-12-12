// SPDX-License-Identifier: GPL-3.0-or-later
//! The fund, price and currency of a purchase suggestion on the staff forms: what is
//! offered, what was typed and the total (docs/specs/acquisitions/budgets.md, item 21).

use elzevir_app::purchase_suggestions::SuggestionRefusal;
use elzevir_app::suggestion_cost::{
    CostChoices, CostRead, FundChoice, SuggestionCost, SuggestionPrice,
};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_web_templates::{FundGroup, I18n, SuggestionChoice, SuggestionCostFields};
use serde::Deserialize;

use crate::budgets::{amount_field, amount_text, decimal_mark};

/// The cost fields as a staff form sends them, or as stored.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct TypedCost {
    /// The fund's id, or empty for none.
    #[serde(default)]
    fundo: String,
    /// The price, with the reader's decimal mark, or empty for none.
    #[serde(default)]
    preco: String,
    /// The currency's code, or empty for the active one.
    #[serde(default)]
    moeda: String,
}

impl TypedCost {
    /// The fields of a stored cost, the price with every decimal place it holds so that
    /// saving it unchanged keeps it.
    pub(crate) fn stored(t: &I18n, cost: &SuggestionCost) -> Self {
        Self {
            fundo: cost.fund.map(|fund| fund.0.to_string()).unwrap_or_default(),
            preco: cost
                .price
                .map(|price| amount_field(t, price.amount))
                .unwrap_or_default(),
            moeda: cost
                .price
                .and_then(|price| price.currency)
                .map(|code| code.as_str().to_owned())
                .unwrap_or_default(),
        }
    }

    /// The cost typed: no price leaves the currency out, since a currency alone is not
    /// kept.
    ///
    /// # Errors
    /// [`SuggestionRefusal::UnknownFund`] for a fund that is no number,
    /// [`SuggestionRefusal::BadPrice`] for a price that is no amount and
    /// [`SuggestionRefusal::UnknownCurrency`] for a code outside ISO 4217.
    pub(crate) fn cost(&self, t: &I18n) -> Result<SuggestionCost, SuggestionRefusal> {
        let fund = match self.fundo.trim() {
            "" => None,
            id => Some(FundId(
                id.parse().map_err(|_| SuggestionRefusal::UnknownFund)?,
            )),
        };
        let price = match self.preco.trim() {
            "" => None,
            text => {
                let amount = Amount::parse(text, decimal_mark(t))
                    .map_err(|_| SuggestionRefusal::BadPrice)?;
                let currency = match self.moeda.trim() {
                    "" => None,
                    code => Some(
                        CurrencyCode::parse(code)
                            .map_err(|_| SuggestionRefusal::UnknownCurrency)?,
                    ),
                };
                Some(SuggestionPrice { amount, currency })
            }
        };
        Ok(SuggestionCost { fund, price })
    }
}

/// `funds` grouped by budget in the order given, the one whose id is `chosen` selected.
pub(crate) fn fund_groups(t: &I18n, funds: &[FundChoice], chosen: &str) -> Vec<FundGroup> {
    let mut groups: Vec<FundGroup> = Vec::new();
    for fund in funds {
        let budget = if fund.active {
            fund.budget.clone()
        } else {
            t.get_with("suggestion-cost-inactive", "budget", &fund.budget)
        };
        let choice = SuggestionChoice {
            value: fund.id.0.to_string(),
            label: format!("{} – {}", fund.code, fund.name),
            icon: None,
            selected: chosen.trim() == fund.id.0.to_string(),
        };
        match groups.last_mut() {
            Some(group) if group.budget == budget => group.choices.push(choice),
            _ => groups.push(FundGroup {
                budget,
                choices: vec![choice],
            }),
        }
    }
    groups
}

/// The cost fields of a staff form: `typed` shown over `choices`, with the stored total.
pub(crate) fn cost_fields(
    t: &I18n,
    choices: &CostChoices,
    typed: &TypedCost,
    stored: &CostRead,
) -> SuggestionCostFields {
    let chosen = typed.moeda.trim();
    let currencies = choices
        .currencies
        .iter()
        .map(|currency| SuggestionChoice {
            value: currency.code.as_str().to_owned(),
            label: format!("{} – {}", currency.code.as_str(), currency.code.name()),
            icon: None,
            selected: if chosen.is_empty() {
                currency.active
            } else {
                chosen == currency.code.as_str()
            },
        })
        .collect();
    let own = choices
        .currencies
        .iter()
        .find(|currency| currency.active)
        .map(|currency| currency.code.as_str());
    SuggestionCostFields {
        funds: fund_groups(t, &choices.funds, &typed.fundo),
        price: typed.preco.clone(),
        currencies,
        total: stored.total.map(|total| {
            let amount = amount_text(t, total);
            own.map_or_else(|| amount.clone(), |code| format!("{amount} {code}"))
        }),
    }
}
