// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_edi` and `koha.bring_edi_files`: the EDIFACT accounts of Koha and the messages it
//! received (docs/specs/acquisitions/edifact.md, items 100 to 107), the accounts of its MARC files of orders
//! (docs/specs/acquisitions/order-files.md, item 13), and the order lines that vendors know by
//! the number Koha gave them (item 105).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::edi::{
    Alone, ConnectionDetails, EdiConnectionId, EdiKind, EdiRefusal, GivenBy, MAX_DESCRIPTION,
    OrderRule, OrdersBy, OrdersGo,
};
use elzevir_app::koha_migration::{
    KohaEdiBatch, KohaEdiConnection, KohaEdiFile, KohaEdiFilesMigrated, KohaEdiMigrated,
    KohaMessageStands, KohaOrderRule, KohaOwnCode,
};
use elzevir_app::order_lines::LineId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{Failed, connect, read, refused, server, storage};
use crate::cached::CachedStatements;
use crate::koha_baskets::BASKET_KEY;
use crate::koha_budgets::FUND_KEY;
use crate::koha_circulation::branch;
use crate::koha_order_lines::LINE_KEY;
use crate::koha_vendors::VENDOR_KEY;
use crate::{CommandFailed, WriteTx};

/// Adds what is not here yet, so that a second run adds nothing.
pub(crate) fn apply(tx: &WriteTx<'_>, batch: &KohaEdiBatch) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let mut done = KohaEdiMigrated::default();
    for account in &batch.connections {
        add(db, account, &mut done)?;
    }
    for code in &batch.codes {
        add_code(db, code, &mut done)?;
    }
    for rule in &batch.rules {
        add_rule(db, rule, &mut done)?;
    }
    Ok(WriteOutput::KohaEdiBrought(done))
}

/// The vendor of a number of Koha, while it is still here.
const VENDOR: &str = "SELECT v.id FROM koha_keys k JOIN vendors v ON v.id = k.local_id
     WHERE k.kind = ?1 AND k.koha_key = ?2";
/// The fund, likewise.
const FUND: &str = "SELECT f.id FROM koha_keys k JOIN funds f ON f.id = k.local_id
     WHERE k.kind = ?1 AND k.koha_key = ?2";

/// What came of the row with the number `koha`, by [`VENDOR`] or [`FUND`].
fn brought(db: &Connection, sql: &str, kind: i64, koha: u64) -> Result<Option<i64>, Failed> {
    db.query_row_cached(sql, params![kind, koha.to_string()], |row| row.get(0))
        .optional()
        .map_err(storage)
}

/// An account, as the connection that somebody would have typed.
fn add(
    db: &Connection,
    koha: &KohaEdiConnection,
    done: &mut KohaEdiMigrated,
) -> Result<(), Failed> {
    let Some(vendor) = brought(db, VENDOR, VENDOR_KEY, koha.vendor)? else {
        done.without_vendor += 1;
        return Ok(());
    };
    let fund = match koha.delivery_fund {
        Some(fund) => brought(db, FUND, FUND_KEY, fund)?,
        None => None,
    };
    let description = if koha.description.is_empty() {
        let name: String = db
            .query_row_cached("SELECT name FROM vendors WHERE id = ?1", [vendor], |row| {
                row.get(0)
            })
            .map_err(storage)?;
        name.chars().take(MAX_DESCRIPTION).collect()
    } else {
        koha.description.clone()
    };
    let mut details = ConnectionDetails {
        description,
        vendor: VendorId(vendor),
        code: koha.code.clone(),
        given_by: koha.given_by,
        kinds: koha.kinds.clone(),
        on: true,
        orders: koha.orders,
        delivery_fund: fund.map(FundId),
        alone: Alone::default(),
    };
    let mut lost_orders = false;
    let connection = loop {
        let added = (details.checked().map_err(refused)).and_then(|details| connect(db, &details));
        match added {
            Ok(connection) => break connection,
            Err(CommandFailed::Rejected(WriteRefusal::Edi(why))) => match why {
                EdiRefusal::CodeTaken(_) => {
                    done.existing += 1;
                    return Ok(());
                }
                // One that the library made since then takes them.
                EdiRefusal::OrdersTaken(_) if !lost_orders => {
                    details.orders.go = OrdersGo::No;
                    lost_orders = true;
                }
                _ => {
                    done.left += 1;
                    return Ok(());
                }
            },
            Err(other) => return Err(other),
        }
    };
    done.connections += 1;
    done.without_orders += usize::from(lost_orders);
    done.without_fund += usize::from(koha.delivery_fund.is_some() && fund.is_none());
    if let Some(details) = &koha.server {
        // What was added now is as it starts.
        server::set(
            db,
            (connection, first_version(db, connection)?),
            details,
            None,
        )?;
        done.servers += 1;
    }
    Ok(())
}

/// An account of MARC files, as a rule of the connection of its vendor by which quotes come.
fn add_rule(
    db: &Connection,
    koha: &KohaOrderRule,
    done: &mut KohaEdiMigrated,
) -> Result<(), Failed> {
    let here = db
        .prepare_cached("SELECT 1 FROM edi_order_rules WHERE koha_account = ?1")
        .and_then(|mut query| query.exists([koha.account]))
        .map_err(storage)?;
    if here {
        done.rules_existing += 1;
        return Ok(());
    }
    let Some(vendor) = brought(db, VENDOR, VENDOR_KEY, koha.vendor)? else {
        done.rules_left += 1;
        return Ok(());
    };
    let fund = match koha.fund {
        Some(fund) => brought(db, FUND, FUND_KEY, fund)?,
        None => None,
    };
    let rule = OrderRule {
        fund: fund.map(FundId),
        ..koha.rule.clone()
    };
    let connection = match quoting(db, vendor).map_err(storage)? {
        Some(connection) => connection,
        None => match connect(db, &for_files(koha, vendor)) {
            Ok(connection) => {
                done.connections_for_files += 1;
                connection
            }
            Err(CommandFailed::Rejected(WriteRefusal::Edi(_))) => {
                done.rules_left += 1;
                return Ok(());
            }
            Err(other) => return Err(other),
        },
    };
    match super::rules::add(db, connection, &rule, Some(koha.account)) {
        Ok(()) => {
            done.rules += 1;
            done.rules_without_fund += usize::from(koha.fund.is_some() && fund.is_none());
            Ok(())
        }
        Err(CommandFailed::Rejected(WriteRefusal::Edi(_))) => {
            done.rules_left += 1;
            Ok(())
        }
        Err(other) => Err(other),
    }
}

/// The oldest connection of `vendor` that brings quotes.
fn quoting(db: &Connection, vendor: i64) -> rusqlite::Result<Option<EdiConnectionId>> {
    db.query_row_cached(
        "SELECT id FROM edi_connections WHERE vendor_id = ?1 AND quotes ORDER BY id LIMIT 1",
        [vendor],
        |row| row.get(0).map(EdiConnectionId),
    )
    .optional()
}

/// The connection of a vendor that sends files and has no code of the trade.
fn for_files(koha: &KohaOrderRule, vendor: i64) -> ConnectionDetails {
    ConnectionDetails {
        description: koha.rule.description.clone(),
        vendor: VendorId(vendor),
        code: koha.code(),
        given_by: GivenBy::Library,
        kinds: vec![EdiKind::Quote],
        on: true,
        orders: OrdersBy::default(),
        delivery_fund: None,
        alone: Alone::default(),
    }
}

fn first_version(db: &Connection, id: EdiConnectionId) -> Result<i64, Failed> {
    db.query_row_cached(
        "SELECT row_version FROM edi_connections WHERE id = ?1",
        [id.0],
        |row| row.get(0),
    )
    .map_err(storage)
}

fn add_code(db: &Connection, koha: &KohaOwnCode, done: &mut KohaEdiMigrated) -> Result<(), Failed> {
    let of = match &koha.branch {
        None => None,
        Some(code) => {
            let Ok(id) = branch(db, code)? else {
                done.codes_left += 1;
                return Ok(());
            };
            Some(id)
        }
    };
    let here: Option<Option<i64>> = db
        .query_row_cached(
            "SELECT branch_id FROM edi_own_codes WHERE code = ?1",
            [&koha.code],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if here == Some(of) {
        done.codes_existing += 1;
        return Ok(());
    }
    // A code is there once, and so is a branch: what the library said here stays.
    let added = db
        .execute_cached(
            "INSERT OR IGNORE INTO edi_own_codes (code, given_by, branch_id) VALUES (?1, ?2, ?3)",
            params![koha.code, koha.given_by.code(), of],
        )
        .map_err(storage)?;
    done.codes += added;
    done.codes_left += usize::from(added == 0);
    Ok(())
}

/// Keeps the messages Koha received, so that one that comes again is known (item 107).
pub(crate) fn add_files(tx: &WriteTx<'_>, files: &[KohaEdiFile]) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let now = tx.at()?;
    let mut done = KohaEdiFilesMigrated::default();
    for koha in files {
        // A day that the clock of the place skips is the day it is kept.
        let at = koha
            .day
            .and_then(|day| day.to_zoned(now.time_zone().clone()).ok())
            .unwrap_or_else(|| now.clone());
        let mut stored = None;
        for message in &koha.file.messages {
            let connection = connection_of(db, &message.sender, koha.account_code.as_deref())
                .map_err(storage)?;
            let (Some(connection), Ok(kind)) = (connection, &message.kind) else {
                done.left += 1;
                continue;
            };
            if super::came_before(db, message, *kind)
                .map_err(storage)?
                .is_some()
            {
                done.existing += 1;
                continue;
            }
            let file = match stored {
                Some(id) => id,
                None => *stored.insert(super::keep_file(db, &koha.file, &at).map_err(storage)?),
            };
            let id = super::keep(db, message, (connection, file, *kind)).map_err(storage)?;
            done.messages += 1;
            if koha.stands == KohaMessageStands::Waits {
                done.waiting += 1;
                continue;
            }
            db.execute_cached(
                "UPDATE edi_messages SET standing = 'done', applied = ?2 WHERE id = ?1",
                params![id.0, koha.stands == KohaMessageStands::Applied],
            )
            .map_err(storage)?;
            let first = message.interchange_at == 0 && message.message_at == 0;
            if let Some(basket) = koha.basket.filter(|_| first) {
                db.execute_cached(
                    "INSERT INTO edi_outcomes (message_id, basket_id)
                     SELECT ?1, b.id FROM koha_keys k JOIN baskets b ON b.id = k.local_id
                     WHERE k.kind = ?2 AND k.koha_key = ?3",
                    params![id.0, BASKET_KEY, basket.to_string()],
                )
                .map_err(storage)?;
            }
        }
    }
    Ok(WriteOutput::KohaEdiFilesBrought(done))
}

/// The connection of the code of a sender, or else of the account that Koha kept it under.
fn connection_of(
    db: &Connection,
    sender: &str,
    account: Option<&str>,
) -> rusqlite::Result<Option<i64>> {
    db.query_row_cached(
        "SELECT id FROM edi_connections WHERE code IN (?1, ?2) ORDER BY code <> ?1 LIMIT 1",
        params![sender, account],
        |row| row.get(0),
    )
    .optional()
}

/// The order line a message names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Numbered {
    /// None there is.
    Nowhere,
    /// This one.
    Line(LineId),
    /// One ordered here and one ordered from Koha, of the same vendor: which one, nobody can
    /// tell by the number.
    Two,
}

/// The order line that a message of `vendor` names by `number` (item 105): it is the number
/// that the order had, and the orders sent before the switch had the numbers of Koha.
pub(super) fn numbered(db: &Connection, number: LineId, vendor: i64) -> rusqlite::Result<Numbered> {
    let here = db
        .prepare_cached(
            "SELECT b.vendor_id,
                    EXISTS (SELECT 1 FROM edi_orders o WHERE o.basket_id = b.id AND NOT o.is_test)
             FROM order_lines l JOIN baskets b ON b.id = l.basket_id WHERE l.id = ?1",
        )?
        .query_row([number.0], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, bool>(1)?))
        })
        .optional()?;
    let of_koha = db
        .prepare_cached(
            "SELECT l.id, b.vendor_id, l.status
             FROM koha_keys k JOIN order_lines l ON l.id = k.local_id
                              JOIN baskets b ON b.id = l.basket_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
        )?
        .query_row(params![LINE_KEY, number.0.to_string()], |row| {
            let status: String = row.get(2)?;
            let status = LineStatus::from_name(&status).ok_or_else(|| read::unknown(2, &status))?;
            Ok((LineId(row.get(0)?), row.get::<_, i64>(1)?, status))
        })
        .optional()?;
    Ok(match (here, of_koha) {
        (None, None) => Numbered::Nowhere,
        (Some(_), None) => Numbered::Line(number),
        (None, Some((line, ..))) => Numbered::Line(line),
        (Some(_), Some((line, ..))) if line == number => Numbered::Line(number),
        (Some((of, ordered)), Some((line, koha_of, status))) => {
            // Without an order that went from here, the vendor does not know the number of here.
            let here = ordered && of == vendor;
            let waits = !matches!(status, LineStatus::Cancelled | LineStatus::Complete);
            match (here, koha_of == vendor && waits) {
                (true, true) => Numbered::Two,
                (true, false) => Numbered::Line(number),
                (false, _) => Numbered::Line(line),
            }
        }
    })
}
