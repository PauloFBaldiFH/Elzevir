// SPDX-License-Identifier: GPL-3.0-or-later
//! Who returned each Item last, kept apart from the reading history for damage noticed after
//! the return (docs/specs/circulation/lgpd.md, items 56 to 60).

use elzevir_app::circulation_settings::Impact;
use elzevir_app::item_status::LastBorrower;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, params};

/// The names past the number an Item keeps, the oldest returns first to go.
const EXCESS: &str = "SELECT id FROM (
    SELECT id, row_number() OVER (PARTITION BY item_id ORDER BY returned_at DESC, id DESC) AS place
    FROM item_last_borrowers) WHERE place > ?1";

/// The names whose period is over: the return is before the day given, and the Item is
/// neither damaged, lost nor withdrawn, which is what the name is kept for.
///
/// Koha: `Koha::Patrons::anonymize_last_borrowers`.
const OVER: &str = "SELECT b.id FROM item_last_borrowers b JOIN items i ON i.id = b.item_id
    WHERE substr(b.returned_at, 1, 10) < ?1
      AND i.lost = 0 AND i.damaged = 0 AND i.withdrawn = 0";

/// Notes that `patron` returned `item`, and lets go of the names past the number the library
/// keeps; with none kept, notes nothing and lets go of all the Item had (item 56).
///
/// Koha: `Koha::Item::last_returned_by`.
pub(crate) fn note(
    connection: &Connection,
    (item, patron): (i64, i64),
    returned: &Zoned,
    policy: &CirculationPolicy,
) -> rusqlite::Result<()> {
    let kept = policy.last_borrowers().value;
    if kept > 0 {
        connection.execute(
            "INSERT INTO item_last_borrowers (item_id, patron_id, returned_at) VALUES (?1, ?2, ?3)",
            params![item, patron, returned.to_string()],
        )?;
    }
    connection.execute(
        "DELETE FROM item_last_borrowers WHERE item_id = ?1 AND id NOT IN (
             SELECT id FROM item_last_borrowers WHERE item_id = ?1
             ORDER BY returned_at DESC, id DESC LIMIT ?2)",
        params![item, kept],
    )?;
    Ok(())
}

/// The last borrowers of `item` the library keeps, the latest return first (item 57).
pub(crate) fn of_item(
    connection: &Connection,
    item: ItemId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Vec<LastBorrower>> {
    let mut statement = connection.prepare_cached(
        "SELECT patron_id, substr(returned_at, 1, 10) FROM item_last_borrowers
         WHERE item_id = ?1 ORDER BY returned_at DESC, id DESC LIMIT ?2",
    )?;
    let rows = statement.query_map(params![item.0, policy.last_borrowers().value], |row| {
        let day: String = row.get(1)?;
        Ok(LastBorrower {
            patron: PatronId(row.get(0)?),
            returned: day.parse().map_err(|error: jiff::Error| {
                rusqlite::Error::FromSqlConversionFailure(1, Type::Text, Box::new(error))
            })?,
        })
    })?;
    rows.collect()
}

/// The daily run: the names past the number kept, those whose period is over, and those the
/// period of the reading history takes, `history_from` (item 58). How many went.
pub(crate) fn retain(
    connection: &Connection,
    policy: &CirculationPolicy,
    (today, history_from): (Date, Option<&str>),
) -> rusqlite::Result<usize> {
    let mut gone = connection.execute(
        &format!("DELETE FROM item_last_borrowers WHERE id IN ({EXCESS})"),
        [policy.last_borrowers().value],
    )?;
    let days = policy.last_borrowers_days().value;
    let own = (days > 0)
        .then(|| crate::patron_retention::before(today, days))
        .flatten();
    for from in [own.as_deref(), history_from].into_iter().flatten() {
        gone += connection.execute(
            &format!("DELETE FROM item_last_borrowers WHERE id IN ({OVER})"),
            [from],
        )?;
    }
    Ok(gone)
}

/// The preview of keeping `kept` names for each Item: how many the next daily run lets go of.
pub(crate) fn number_impact(connection: &Connection, kept: u32) -> rusqlite::Result<Impact> {
    counted(
        connection,
        &format!("SELECT count(*) FROM ({EXCESS})"),
        kept,
    )
}

/// The preview of a period of `days`: how many names the next daily run lets go of.
pub(crate) fn period_impact(
    connection: &Connection,
    today: Date,
    days: u32,
) -> rusqlite::Result<Impact> {
    match (days > 0)
        .then(|| crate::patron_retention::before(today, days))
        .flatten()
    {
        Some(from) => counted(connection, &format!("SELECT count(*) FROM ({OVER})"), from),
        None => Ok(Impact::LastBorrowersToForget { names: 0 }),
    }
}

fn counted(
    connection: &Connection,
    sql: &str,
    value: impl rusqlite::ToSql,
) -> rusqlite::Result<Impact> {
    let names: i64 = connection.query_row(sql, [value], |row| row.get(0))?;
    Ok(Impact::LastBorrowersToForget {
        names: u64::try_from(names).unwrap_or(0),
    })
}
