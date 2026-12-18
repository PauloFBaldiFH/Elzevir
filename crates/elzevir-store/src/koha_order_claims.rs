// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's claims of order lines written by the switch
//! (docs/specs/acquisitions/late-orders.md, item 15).
//!
//! Each line is found through the lines' switch by Koha's `ordernumber` (`koha_keys`,
//! kind 28). A line that has no claim here gets all of Koha's, with their days; a line
//! that already has claims, from an earlier switch or claimed here since, gets none, so
//! running the switch again adds no claim twice.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::KohaOrderClaims;
use elzevir_app::late_orders::{ClaimsSwitched, LateOrderOutput};
use std::collections::BTreeMap;

use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::baskets::closed_day;
use crate::koha_order_lines::LINE_KEY;
use crate::{CommandFailed, StoreError};

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Writes Koha's claims of `lines`, in Koha's order (item 15).
pub(crate) fn migrate(
    connection: &Connection,
    lines: &[KohaOrderClaims],
) -> Written<LateOrderOutput> {
    let mut done = ClaimsSwitched::default();
    for line in lines {
        let Some(local) = local_line(connection, line.line)? else {
            done.missing.push(line.line);
            continue;
        };
        let claimed: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM order_line_claims WHERE line_id = ?1",
                [local],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if claimed > 0 {
            done.lines_again += 1;
            continue;
        }
        for day in &line.days {
            connection
                .execute(
                    "INSERT INTO order_line_claims (line_id, claimed_on) VALUES (?1, ?2)",
                    params![local, day.to_string()],
                )
                .map_err(storage)?;
        }
        done.lines += 1;
        done.claims += line.days.len();
    }
    Ok(LateOrderOutput::Switched(done))
}

/// The line the lines' switch brought for Koha's `ordernumber`, if it is still there.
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

/// The day of each claim of every line the switch brought, oldest first, by Koha's
/// `ordernumber`; a line without claims has none (item 15, for `verify-koha`).
pub(crate) fn koha_order_claims(
    connection: &Connection,
) -> Result<BTreeMap<String, Vec<Date>>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, c.claimed_on FROM koha_keys k
         JOIN order_lines l ON l.id = k.local_id
         LEFT JOIN order_line_claims c ON c.line_id = l.id
         WHERE k.kind = ?1 ORDER BY k.koha_key, c.claimed_on, c.id",
    )?;
    let mut rows = statement.query(params![LINE_KEY])?;
    let mut lines: BTreeMap<String, Vec<Date>> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let days = lines.entry(row.get(0)?).or_default();
        days.extend(closed_day(row, 1)?);
    }
    Ok(lines)
}
