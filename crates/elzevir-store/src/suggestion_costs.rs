// SPDX-License-Identifier: GPL-3.0-or-later
//! The fund, price and currency of a purchase suggestion and its total, on SQLite
//! (docs/specs/acquisitions/budgets.md, item 21).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::purchase_suggestions::{SuggestionId, SuggestionRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::suggestion_cost::{
    CostChoices, CostRead, CurrencyChoice, FundChoice, SuggestionCost, SuggestionPrice,
};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::{CurrencyCode, CurrencyState, ExchangeRate};
use elzevir_domain::acquisitions::fund::FundId;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::CommandFailed;
use crate::purchase_suggestions::{refused, storage};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn conversion(
    column: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
}

/// The cost of `suggestion` as stored; empty when it has none.
pub(crate) fn read(
    connection: &Connection,
    suggestion: SuggestionId,
) -> rusqlite::Result<CostRead> {
    let found = connection
        .query_row(
            "SELECT fund_id, price, currency, total FROM suggestion_costs WHERE suggestion_id = ?1",
            [suggestion.0],
            |row| {
                let currency = match row.get::<_, Option<String>>(2)? {
                    Some(code) => Some(CurrencyCode::parse(&code).map_err(|e| conversion(2, e))?),
                    None => None,
                };
                let amount = |column: usize| -> rusqlite::Result<Option<Amount>> {
                    row.get::<_, Option<i64>>(column)?
                        .map(|millionths| {
                            Amount::from_millionths(millionths).map_err(|e| conversion(column, e))
                        })
                        .transpose()
                };
                Ok(CostRead {
                    cost: SuggestionCost {
                        fund: row.get::<_, Option<i64>>(0)?.map(FundId),
                        price: amount(1)?.map(|amount| SuggestionPrice { amount, currency }),
                    },
                    total: amount(3)?,
                })
            },
        )
        .optional()?;
    Ok(found.unwrap_or_default())
}

/// Refuses a fund that does not exist, and a new one the staff member may not use; a
/// fund the suggestion already names stays. The switch, without an actor, checks only
/// that the fund exists.
fn check_fund(
    connection: &Connection,
    actor: Option<i64>,
    fund: FundId,
    before: Option<FundId>,
) -> Checked<()> {
    if before == Some(fund) {
        return Ok(());
    }
    let usable = match actor {
        Some(actor) => crate::funds::may_name(connection, fund, StaffId(actor)),
        None => connection
            .query_row("SELECT 1 FROM funds WHERE id = ?1", [fund.0], |_| Ok(true))
            .optional(),
    }
    .map_err(storage)?;
    match usable {
        None => Err(refused(SuggestionRefusal::UnknownFund)),
        Some(false) => Err(refused(SuggestionRefusal::FundNotYours)),
        Some(true) => Ok(()),
    }
}

/// The currency a price is saved in and its rate: the one given, when the library offers
/// it or the suggestion already names it, or else the active one; none, at rate 1, in a
/// library without currencies.
pub(crate) fn currency_of(
    connection: &Connection,
    given: Option<CurrencyCode>,
    before: Option<CurrencyCode>,
) -> Checked<(Option<CurrencyCode>, ExchangeRate)> {
    let row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<(String, String, i64)> {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    };
    let found = match given {
        Some(code) => connection.query_row(
            "SELECT code, state, rate FROM currencies WHERE code = ?1",
            [code.as_str()],
            row,
        ),
        None => connection.query_row(
            "SELECT code, state, rate FROM currencies WHERE state = 'active'",
            [],
            row,
        ),
    }
    .optional()
    .map_err(storage)?;
    let Some((code, state, rate)) = found else {
        return match given {
            Some(_) => Err(refused(SuggestionRefusal::UnknownCurrency)),
            None => Ok((None, ExchangeRate::ONE)),
        };
    };
    let code = CurrencyCode::parse(&code).map_err(|e| storage(conversion(0, e)))?;
    let rate = ExchangeRate::from_scaled(rate).map_err(|e| storage(conversion(2, e)))?;
    if CurrencyState::from_name(&state) == Some(CurrencyState::Archived) && before != Some(code) {
        return Err(refused(SuggestionRefusal::UnknownCurrency));
    }
    Ok((Some(code), rate))
}

/// Saves the cost of `suggestion`, computing its total from `copies` (one when the
/// suggestion has no quantity) and the currency's rate now (item 21).
///
/// Koha: `suggestion/suggestion.pl` stores `budgetid`, `price`, `currency` and the `total`
/// that `acq.js` (`calcNewsuggTotal`) computed in the form.
pub(crate) fn write(
    connection: &Connection,
    actor: Option<i64>,
    suggestion: SuggestionId,
    cost: &SuggestionCost,
    copies: Option<u16>,
) -> Checked<()> {
    let before = read(connection, suggestion).map_err(storage)?.cost;
    if let Some(fund) = cost.fund {
        check_fund(connection, actor, fund, before.fund)?;
    }
    let priced = match cost.price {
        Some(price) => {
            let before = before.price.and_then(|price| price.currency);
            let (currency, rate) = currency_of(connection, price.currency, before)?;
            let total = rate
                .total(price.amount, copies.unwrap_or(1))
                .map_err(|_| refused(SuggestionRefusal::TotalTooLarge))?;
            Some((price.amount, currency, total))
        }
        None => None,
    };
    put(connection, suggestion, cost.fund, priced).map_err(storage)
}

/// A price, its currency and the total it makes, as stored.
pub(crate) type Priced = (Amount, Option<CurrencyCode>, Amount);

/// Stores `fund` and `priced` as the cost of `suggestion`, or takes its cost away when
/// both are none, since a row holds a fund or a price.
pub(crate) fn put(
    connection: &Connection,
    suggestion: SuggestionId,
    fund: Option<FundId>,
    priced: Option<Priced>,
) -> rusqlite::Result<()> {
    if fund.is_none() && priced.is_none() {
        connection.execute(
            "DELETE FROM suggestion_costs WHERE suggestion_id = ?1",
            [suggestion.0],
        )?;
        return Ok(());
    }
    connection.execute(
        "INSERT INTO suggestion_costs (suggestion_id, fund_id, price, currency, total)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (suggestion_id) DO UPDATE SET fund_id = excluded.fund_id,
             price = excluded.price, currency = excluded.currency, total = excluded.total",
        params![
            suggestion.0,
            fund.map(|fund| fund.0),
            priced.map(|(price, ..)| price.millionths()),
            priced
                .and_then(|(_, currency, _)| currency)
                .map(CurrencyCode::as_str),
            priced.map(|(.., total)| total.millionths()),
        ],
    )?;
    Ok(())
}

/// The funds `staff` may give a suggestion in active budgets and the currencies not
/// archived, each keeping what `kept` names (item 21).
///
/// Koha: `suggestion/suggestion.pl` (`sugg_budgets` through `CanUserUseBudget`, and the
/// currency select, which keeps the stored currency).
pub(crate) fn choices(
    connection: &Connection,
    staff: StaffId,
    kept: &SuggestionCost,
) -> rusqlite::Result<CostChoices> {
    let mut statement = connection.prepare(
        "SELECT f.id, f.code, f.name, b.description, b.active
         FROM funds f JOIN budgets b ON b.id = f.budget_id
         ORDER BY b.active DESC, b.first_day DESC, b.id, f.code_key",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok(FundChoice {
                id: FundId(row.get(0)?),
                code: row.get(1)?,
                name: row.get(2)?,
                budget: row.get(3)?,
                active: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut funds = Vec::new();
    for fund in rows {
        let offered = kept.fund == Some(fund.id)
            || (fund.active && crate::funds::may_name(connection, fund.id, staff)? == Some(true));
        if offered {
            funds.push(fund);
        }
    }
    let currencies = currency_choices(connection, kept.price.and_then(|price| price.currency))?;
    Ok(CostChoices { funds, currencies })
}

/// The currencies not archived, the active one first, and an archived one only when
/// `kept` names it (budgets.md, item 21; orders.md, item 10).
pub(crate) fn currency_choices(
    connection: &Connection,
    kept_currency: Option<CurrencyCode>,
) -> rusqlite::Result<Vec<CurrencyChoice>> {
    let mut statement = connection
        .prepare("SELECT code, state FROM currencies ORDER BY state = 'active' DESC, code")?;
    let currencies: Vec<CurrencyChoice> = statement
        .query_map([], |row| {
            let code: String = row.get(0)?;
            let state: String = row.get(1)?;
            Ok((code, state))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(code, state)| {
            let code = CurrencyCode::parse(&code).map_err(|e| conversion(0, e))?;
            Ok((code, CurrencyState::from_name(&state)))
        })
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(code, state)| {
            *state != Some(CurrencyState::Archived) || kept_currency == Some(*code)
        })
        .map(|(code, state)| CurrencyChoice {
            code,
            active: state == Some(CurrencyState::Active),
        })
        .collect();
    Ok(currencies)
}
