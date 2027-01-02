// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's order lines written by the switch (docs/specs/acquisitions/orders.md, item 27).
//! Koha's `aqorders.ordernumber` stays in `koha_keys`, kind 28, never in the rows, so
//! the receipts' and claims' switches find the lines.
//!
//! The basket comes through the baskets' switch, the record through the catalog's, the
//! fund through the budgets', the currency through the currencies', the subscription
//! through the serials' and the Items through their Koha numbers. A line whose basket,
//! record, fund or currency did not come is left out and listed. Prices come as Koha
//! stored them; the rate is the currency's now, which Koha does not keep on the line.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::edi::VendorSaid;
use elzevir_app::koha_migration::KohaOrderLine;
use elzevir_app::koha_verify::FoundLine;
use elzevir_app::order_lines::{LineId, LineMissing, LineOutput, LinesSwitched};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::ExchangeRate;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::catalog::MatchRule;
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_baskets::BASKET_KEY;
use crate::next_id::next_id;
use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of an order line.
pub(crate) const LINE_KEY: i64 = 28;
/// `koha_keys.kind` of a fund (docs/specs/acquisitions/budgets.md, item 22).
const FUND_KEY: i64 = 14;
/// `koha_keys.kind` of a subscription (docs/specs/serials/subscriptions.md).
const SUBSCRIPTION_KEY: i64 = 12;
/// `koha_keys.kind` of a suggestion (docs/specs/acquisitions/suggestions.md).
const SUGGESTION_KEY: i64 = 11;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The basket a line goes to, as the line needs it.
struct Basket {
    id: i64,
    created_on: String,
    list_includes_tax: bool,
}

/// What a line names that came, found before it is written.
struct Found {
    basket: Basket,
    instance: i64,
    fund: i64,
    currency: Option<(String, i64)>,
}

/// Writes Koha's order lines, each once, in Koha's order (item 27).
pub(crate) fn migrate(connection: &Connection, lines: &[KohaOrderLine]) -> Written<LineOutput> {
    let mut done = LinesSwitched::default();
    for line in lines {
        if local_line(connection, line.koha_id)?.is_some() {
            done.lines_again += 1;
            continue;
        }
        match found(connection, line)? {
            Ok(found) => write(connection, line, &found, &mut done)?,
            Err(missing) => done.left.push((line.koha_id, missing)),
        }
    }
    Ok(LineOutput::Switched(Box::new(done)))
}

/// The line an earlier switch brought for Koha's `ordernumber`, if it is still there.
fn local_line(connection: &Connection, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT l.id FROM koha_keys k JOIN order_lines l ON l.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![LINE_KEY, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// The basket, record, fund and currency of `line`, or the first that did not come.
fn found(connection: &Connection, line: &KohaOrderLine) -> Written<Result<Found, LineMissing>> {
    let Some(basket) = basket(connection, line.basket)? else {
        return Ok(Err(LineMissing::Basket));
    };
    let Ok(instance) = crate::koha_circulation::instance(connection, line.biblionumber)? else {
        return Ok(Err(LineMissing::Record));
    };
    let fund: Option<i64> = connection
        .query_row(
            "SELECT f.id FROM koha_keys k JOIN funds f ON f.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![FUND_KEY, line.fund.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let Some(fund) = fund else {
        return Ok(Err(LineMissing::Fund));
    };
    let currency = match &line.currency {
        Some(name) => {
            let switched = connection
                .query_row(
                    "SELECT c.code, c.rate FROM koha_currencies k
                     JOIN currencies c ON c.code = k.code WHERE k.koha_name = ?1",
                    [name],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(storage)?;
            let Some(switched) = switched else {
                return Ok(Err(LineMissing::Currency));
            };
            Some(switched)
        }
        None => None,
    };
    Ok(Ok(Found {
        basket,
        instance,
        fund,
        currency,
    }))
}

/// The switched basket of Koha's `basketno`, with its vendor's tax setting.
fn basket(connection: &Connection, koha_id: u64) -> Written<Option<Basket>> {
    connection
        .query_row(
            "SELECT b.id, b.created_on, p.list_includes_tax FROM koha_keys k
             JOIN baskets b ON b.id = k.local_id
             LEFT JOIN vendor_purchasing p ON p.vendor_id = b.vendor_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![BASKET_KEY, koha_id.to_string()],
            |row| {
                Ok(Basket {
                    id: row.get(0)?,
                    created_on: row.get(1)?,
                    list_includes_tax: row
                        .get::<_, Option<bool>>(2)?
                        .unwrap_or(Purchasing::new_vendor().list_includes_tax),
                })
            },
        )
        .optional()
        .map_err(storage)
}

/// Writes one line with what hangs on it.
fn write(
    connection: &Connection,
    line: &KohaOrderLine,
    found: &Found,
    done: &mut LinesSwitched,
) -> Written<()> {
    let creator = match &line.creator {
        Some(login) => {
            let id = connection
                .query_row(
                    "SELECT id FROM staff_accounts WHERE login = ?1",
                    [login],
                    |row| row.get::<_, i64>(0),
                )
                .optional()
                .map_err(storage)?;
            done.staff_missing += usize::from(id.is_none());
            id
        }
        None => None,
    };
    let created_on = line
        .created_on
        .map_or_else(|| found.basket.created_on.clone(), |day| day.to_string());
    let id = insert(connection, line, found, creator, &created_on)?;
    connection
        .execute(
            "INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![LINE_KEY, line.koha_id.to_string(), id],
        )
        .map_err(storage)?;
    done.lines += 1;
    if let Some((day, reason)) = &line.cancelled {
        let day = day.map_or_else(|| created_on.clone(), |day| day.to_string());
        connection
            .execute(
                "INSERT INTO order_line_cancellations (line_id, cancelled_on, reason)
                 VALUES (?1, ?2, ?3)",
                params![id, day, reason],
            )
            .map_err(storage)?;
    }
    if !line.vendor_said.is_empty() {
        crate::edi::response::note(
            connection,
            LineId(id),
            &VendorSaid::from_words(&line.vendor_said),
            None,
        )
        .map_err(storage)?;
    }
    crate::edi::quotes::keep_ref(connection, LineId(id), &line.vendor_ref).map_err(storage)?;
    link_items(connection, id, &line.items, done)?;
    link_subscription(connection, id, line.subscription, done)?;
    link_transfer(connection, id, line.moved_from, done)?;
    if line.status != LineStatus::Cancelled {
        link_suggestion(connection, id, found.instance, done)?;
    }
    Ok(())
}

/// Adds the row of `line` and returns its id.
fn insert(
    connection: &Connection,
    line: &KohaOrderLine,
    found: &Found,
    creator: Option<i64>,
    created_on: &str,
) -> Written<i64> {
    let prices = &line.prices;
    let money = Amount::millionths;
    let (currency, rate) = found
        .currency
        .as_ref()
        .map_or((None, ExchangeRate::ONE.scaled()), |(code, rate)| {
            (Some(code.as_str()), *rate)
        });
    connection
        .query_row(
            concat!(
                "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received,
                 currency, rate, list_includes_tax, list_price, discount, tax_rate,
                 typed_replacement, typed_unit, retail, replacement, estimated, unit,
                 retail_tax_included, retail_tax_excluded, estimated_tax_included,
                 estimated_tax_excluded, unit_tax_included, unit_tax_excluded, tax_value,
                 uncertain, note, vendor_note, delivery_on, status, creator_id, created_on)
             VALUES (",
                next_id!(order_lines),
                ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                 ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31)
             RETURNING id"
            ),
            params![
                found.basket.id,
                found.instance,
                found.fund,
                line.quantity,
                line.received,
                currency,
                rate,
                found.basket.list_includes_tax,
                money(prices.list_price),
                i64::from(prices.discount),
                i64::from(prices.tax_rate),
                prices.typed_replacement.map(money),
                prices.typed_unit.map(money),
                money(prices.retail),
                money(prices.replacement),
                money(prices.estimated),
                money(prices.unit),
                money(prices.retail_tax_included),
                money(prices.retail_tax_excluded),
                money(prices.estimated_tax_included),
                money(prices.estimated_tax_excluded),
                money(prices.unit_tax_included),
                money(prices.unit_tax_excluded),
                money(prices.tax_value),
                line.uncertain,
                line.note,
                line.vendor_note,
                line.delivery_on.map(|day| day.to_string()),
                line.status.as_str(),
                creator,
                created_on,
            ],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// Links the switched Items of Koha's `itemnumber`s to line `id`, counting each that
/// did not come or that another line has.
fn link_items(
    connection: &Connection,
    id: i64,
    items: &[u64],
    done: &mut LinesSwitched,
) -> Written<()> {
    for item in items {
        let linked = connection
            .execute(
                "INSERT OR IGNORE INTO order_line_items (item_id, line_id)
                 SELECT DISTINCT item_id, ?2 FROM item_origins
                 WHERE system = 'koha.itemnumber' AND external_id = ?1",
                params![item.to_string(), id],
            )
            .map_err(storage)?;
        done.items += linked;
        done.items_missing += usize::from(linked == 0);
    }
    Ok(())
}

/// Links line `id` to the switched subscription of Koha's `subscriptionid`.
fn link_subscription(
    connection: &Connection,
    id: i64,
    subscription: Option<u64>,
    done: &mut LinesSwitched,
) -> Written<()> {
    let Some(subscription) = subscription else {
        return Ok(());
    };
    let linked = connection
        .execute(
            "INSERT INTO order_line_subscriptions (line_id, subscription_id)
             SELECT ?3, s.id FROM koha_keys k JOIN subscriptions s ON s.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![SUBSCRIPTION_KEY, subscription.to_string(), id],
        )
        .map_err(storage)?;
    done.subscriptions += linked;
    done.subscriptions_missing += usize::from(linked == 0);
    Ok(())
}

/// Keeps that line `id` replaced the switched line Koha moved it from.
fn link_transfer(
    connection: &Connection,
    id: i64,
    moved_from: Option<(u64, jiff::civil::Date)>,
    done: &mut LinesSwitched,
) -> Written<()> {
    let Some((from, day)) = moved_from else {
        return Ok(());
    };
    let linked = match local_line(connection, from)? {
        Some(from) => connection
            .execute(
                "INSERT OR IGNORE INTO order_line_transfers (from_line_id, to_line_id,
                     transferred_on) VALUES (?1, ?2, ?3)",
                params![from, id, day.to_string()],
            )
            .map_err(storage)?,
        None => 0,
    };
    done.transfers += linked;
    done.transfers_missing += usize::from(linked == 0);
    Ok(())
}

/// Links line `id` to the switched suggestion ordered for its record that no line has
/// yet, the oldest first. Koha keeps no link: it finds the record's ordered suggestion
/// (`Koha::Acquisition::Order::cancel`).
fn link_suggestion(
    connection: &Connection,
    id: i64,
    instance: i64,
    done: &mut LinesSwitched,
) -> Written<()> {
    let linked = connection
        .execute(
            "INSERT INTO order_line_suggestions (line_id, suggestion_id)
             SELECT ?1, s.id FROM koha_keys k JOIN suggestions s ON s.id = k.local_id
             WHERE k.kind = ?3 AND s.instance_id = ?2 AND s.status IN ('ordered', 'available')
               AND NOT EXISTS (SELECT 1 FROM order_line_suggestions o
                               WHERE o.suggestion_id = s.id)
             ORDER BY s.id LIMIT 1",
            params![id, instance, SUGGESTION_KEY],
        )
        .map_err(storage)?;
    done.suggestions += linked;
    Ok(())
}

/// The order lines the switch brought, by `ordernumber`, with the Koha numbers of their
/// basket, record, fund and Items, for `verify-koha` (item 27).
pub(crate) fn koha_order_lines(
    connection: &Connection,
) -> Result<BTreeMap<String, FoundLine>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, l.id, l.currency, l.status, l.quantity, l.received, l.list_price,
                l.retail, l.estimated, l.unit, l.tax_value,
                (SELECT b.koha_key FROM koha_keys b WHERE b.kind = ?2 AND b.local_id = l.basket_id),
                (SELECT f.koha_key FROM koha_keys f WHERE f.kind = ?3 AND f.local_id = l.fund_id),
                coalesce(
                    (SELECT min(i.external_id) FROM import_identities i
                     WHERE i.entity = 'instance' AND i.system = 'koha.biblionumber'
                       AND i.instance_id = l.instance_id),
                    (SELECT min(m.key) FROM match_keys m
                     WHERE m.rule = ?4 AND m.instance_id = l.instance_id))
         FROM koha_keys k JOIN order_lines l ON l.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let mut items = connection.prepare(
        "SELECT o.external_id FROM order_line_items i
         JOIN item_origins o ON o.item_id = i.item_id AND o.system = 'koha.itemnumber'
         WHERE i.line_id = ?1",
    )?;
    let mut lines = BTreeMap::new();
    let rows = statement
        .query_map(
            params![
                LINE_KEY,
                BASKET_KEY,
                FUND_KEY,
                MatchRule::KohaBiblionumber.code()
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    FoundLine {
                        currency: row.get(2)?,
                        status: row.get(3)?,
                        quantity: row.get(4)?,
                        received: row.get(5)?,
                        prices: [
                            row.get(6)?,
                            row.get(7)?,
                            row.get(8)?,
                            row.get(9)?,
                            row.get(10)?,
                        ],
                        basket: row.get(11)?,
                        fund: row.get(12)?,
                        biblionumber: row.get(13)?,
                        items: BTreeSet::new(),
                    },
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (number, id, mut line) in rows {
        line.items = items
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        lines.insert(number, line);
    }
    Ok(lines)
}
