// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's purchase suggestions and their reasons, written by the switch
//! (docs/specs/acquisitions/suggestions.md, item 29), with their fund, price and
//! currency (budgets.md, item 22). Koha's `suggestionid` stays in `koha_keys`, kind 11,
//! never in the rows.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{
    KohaMark, KohaSuggestion, KohaSuggestionsBatch, KohaSuggestionsMigrated,
};
use elzevir_app::koha_types::TypeTranslations;
use elzevir_app::material::material_of;
use elzevir_app::purchase_suggestions::{ReasonList, SuggestionId};
use elzevir_domain::acquisitions::currency::{CurrencyCode, ExchangeRate};
use elzevir_domain::acquisitions::fund::FundId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a suggestion.
const SUGGESTION_KEY: i64 = 11;
/// `koha_keys.kind` of a fund (budgets.md, item 22).
const FUND_KEY: i64 = 14;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// What the writer finds for Koha's numbers and codes, read once per batch.
struct Found {
    /// Staff accounts by login.
    staff: BTreeMap<String, i64>,
    /// The library's translation of Koha types, for the format.
    types: TypeTranslations,
    /// Suggestions an earlier switch brought that are still there, by Koha number.
    earlier: BTreeSet<String>,
}

impl Found {
    fn read(connection: &Connection) -> Written<Self> {
        let staff = connection
            .prepare("SELECT login, id FROM staff_accounts")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(storage)?;
        let types = crate::koha_types::read(connection)
            .map_err(|error| CommandFailed::from(StoreError::Sqlite(error.0)))?;
        let earlier = connection
            .prepare(
                "SELECT k.koha_key FROM koha_keys k JOIN suggestions s ON s.id = k.local_id
                 WHERE k.kind = ?1",
            )
            .and_then(|mut statement| {
                statement
                    .query_map([SUGGESTION_KEY], |row| row.get(0))?
                    .collect()
            })
            .map_err(storage)?;
        Ok(Self {
            staff,
            types,
            earlier,
        })
    }

    /// The account of a mark's login, if it is there.
    fn account(&self, mark: &KohaMark) -> Option<i64> {
        mark.by
            .as_ref()
            .and_then(|login| self.staff.get(login).copied())
    }

    /// The format a Koha type stands for in the library's translation.
    fn format(&self, item_type: &str) -> Option<&'static str> {
        let translation = self.types.0.get(item_type)?;
        material_of(&translation.work, &translation.instance)
            .content
            .map(elzevir_app::material::ContentKind::name)
    }
}

/// Adds the reasons a list does not have yet, ignoring case as the list does (item 13).
fn add_reasons(connection: &Connection, list: ReasonList, names: &[String]) -> Written<usize> {
    let mut insert = connection
        .prepare_cached("INSERT OR IGNORE INTO suggestion_reasons (list, name) VALUES (?1, ?2)")
        .map_err(storage)?;
    let mut added = 0;
    for name in names {
        added += insert
            .execute(params![list.as_str(), name])
            .map_err(storage)?;
    }
    Ok(added)
}

/// The local ids of the suggestion's patron, branch and Instance, each counted when
/// Koha had one the Elzevir does not.
fn links(
    connection: &Connection,
    suggestion: &KohaSuggestion,
    done: &mut KohaSuggestionsMigrated,
) -> Written<(Option<i64>, Option<i64>, Option<i64>)> {
    let patron = match suggestion.patron {
        Some(borrowernumber) => crate::koha_circulation::patron(connection, borrowernumber)?.ok(),
        None => None,
    };
    done.patron_missing += usize::from(suggestion.patron.is_some() && patron.is_none());
    let branch = match &suggestion.branch {
        Some(code) => by_code(connection, Coded::Branch, code)?,
        None => None,
    };
    done.branch_missing += usize::from(suggestion.branch.is_some() && branch.is_none());
    let instance = match suggestion.biblionumber {
        Some(number) => crate::koha_circulation::instance(connection, number)?.ok(),
        None => None,
    };
    done.record_missing += usize::from(suggestion.biblionumber.is_some() && instance.is_none());
    Ok((patron, branch, instance))
}

/// Writes one suggestion and returns its id.
fn insert(
    connection: &Connection,
    suggestion: &KohaSuggestion,
    found: &Found,
    done: &mut KohaSuggestionsMigrated,
) -> Written<i64> {
    let (patron, branch, instance) = links(connection, suggestion, done)?;
    let format = suggestion
        .item_type
        .as_deref()
        .and_then(|code| found.format(code));
    done.format_missing += usize::from(suggestion.item_type.is_some() && format.is_none());
    let day = |mark: &KohaMark| mark.on.map(|on| on.to_string());
    let s = suggestion;
    connection
        .execute(
            "INSERT INTO suggestions (patron_id, title, author, publisher, place, series, isbn,
                 year, quantity, format, reader_reason, note, branch_id, instance_id, status,
                 suggested_on, managed_on, managed_by, accepted_on, accepted_by, rejected_on,
                 rejected_by, changed_on, changed_by, manager_id, staff_reason, staff_note,
                 archived)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?18, ?25, ?26, ?27)",
            params![
                patron,
                s.title,
                s.author,
                s.publisher,
                s.place,
                s.series,
                s.isbn,
                s.year,
                s.quantity,
                format,
                s.reader_reason,
                s.note,
                branch,
                instance,
                s.status.as_str(),
                s.suggested_on.to_string(),
                day(&s.managed),
                found.account(&s.managed),
                day(&s.accepted),
                found.account(&s.accepted),
                day(&s.rejected),
                found.account(&s.rejected),
                day(&s.changed),
                found.account(&s.changed),
                s.staff_reason,
                s.staff_note,
                s.archived,
            ],
        )
        .map_err(storage)?;
    Ok(connection.last_insert_rowid())
}

/// Writes the batch in the one transaction of the command (item 29). A suggestion an
/// earlier switch brought, still there, is left as it is.
pub(crate) fn migrate(
    connection: &Connection,
    batch: &KohaSuggestionsBatch,
) -> Written<KohaSuggestionsMigrated> {
    let mut done = KohaSuggestionsMigrated {
        reasons: add_reasons(connection, ReasonList::Reader, &batch.reader_reasons)?
            + add_reasons(connection, ReasonList::Staff, &batch.staff_reasons)?,
        ..KohaSuggestionsMigrated::default()
    };
    let found = Found::read(connection)?;
    let mut keep = connection
        .prepare_cached(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
        )
        .map_err(storage)?;
    for suggestion in &batch.suggestions {
        let key = suggestion.koha_id.to_string();
        if found.earlier.contains(&key) {
            done.again += 1;
            continue;
        }
        let id = insert(connection, suggestion, &found, &mut done)?;
        write_cost(connection, SuggestionId(id), suggestion, &mut done)?;
        keep.execute(params![SUGGESTION_KEY, key, id])
            .map_err(storage)?;
        done.suggestions += 1;
    }
    Ok(done)
}

/// The fund the switch brought for Koha's `budget_id`, if it is still there.
fn fund_of(connection: &Connection, budget_id: u64) -> Written<Option<FundId>> {
    connection
        .query_row(
            "SELECT f.id FROM koha_keys k JOIN funds f ON f.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![FUND_KEY, budget_id.to_string()],
            |row| row.get(0).map(FundId),
        )
        .optional()
        .map_err(storage)
}

/// The currency of a price Koha wrote in the currency named `name`, and its rate: the
/// code the switch gave that name, kept even when archived since Koha named it, or else
/// the active currency, counted when Koha named one (budgets.md, item 22).
fn currency_named(
    connection: &Connection,
    name: Option<&str>,
    done: &mut KohaSuggestionsMigrated,
) -> Written<(Option<CurrencyCode>, ExchangeRate)> {
    let code: Option<String> = match name {
        Some(name) => connection
            .query_row(
                "SELECT code FROM koha_currencies WHERE koha_name = ?1",
                [name],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?,
        None => None,
    };
    let code = code.and_then(|code| CurrencyCode::parse(&code).ok());
    done.currency_missing += usize::from(name.is_some() && code.is_none());
    // Passing the code as the one the suggestion already names keeps an archived one.
    crate::suggestion_costs::currency_of(connection, code, code)
}

/// Writes the fund, price and currency Koha gave the suggestion, the total computed as a
/// save computes it; what cannot come is counted (budgets.md, item 22).
fn write_cost(
    connection: &Connection,
    id: SuggestionId,
    suggestion: &KohaSuggestion,
    done: &mut KohaSuggestionsMigrated,
) -> Written<()> {
    let cost = &suggestion.cost;
    let fund = match cost.fund {
        Some(budget_id) => fund_of(connection, budget_id)?,
        None => None,
    };
    done.fund_missing += usize::from(cost.fund.is_some() && fund.is_none());
    let priced = match cost.price {
        Some(price) => {
            let (currency, rate) = currency_named(connection, cost.currency.as_deref(), done)?;
            // A total too large to hold drops the price; the report counts it.
            if let Ok(total) = rate.total(price, suggestion.quantity.unwrap_or(1)) {
                Some((price, currency, total))
            } else {
                done.total_too_large += 1;
                None
            }
        }
        None => None,
    };
    if fund.is_none() && priced.is_none() {
        return Ok(());
    }
    crate::suggestion_costs::put(connection, id, fund, priced).map_err(storage)
}
