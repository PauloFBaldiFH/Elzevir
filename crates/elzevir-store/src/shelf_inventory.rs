// SPDX-License-Identifier: GPL-3.0-or-later
//! Live inventory at the shelf on SQLite (docs/specs/catalog/inventory.md, section 6).
//!
//! A reading is one command: it finds the Item, marks it as seen as the inventory by list
//! does ([`crate::inventory::seen`]) and keeps the answer with the session. Where a book
//! out of order belongs is read after the command, in the reading pool, so that looking at
//! a whole shelf never holds the writer.

use elzevir_app::call_number::Neighbors;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::inventory::{BranchSide, InventoryArea};
use elzevir_app::shelf_inventory::{
    ReadBefore, SHOWN, ShelfAttention, ShelfCounts, ShelfHome, ShelfInventories,
    ShelfInventoryCommand, ShelfInventoryError, ShelfInventoryOutput, ShelfInventoryRefusal,
    ShelfItemRead, ShelfList, ShelfMissing, ShelfNeighbor, ShelfNeighbors, ShelfPlan, ShelfReading,
    ShelfScan, ShelfSession, ShelfSessionId, ShelfSessionPage,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{CollectionId, InstanceId, ItemId, SublocationId};
use elzevir_domain::inventory::InventoryProblem;
use elzevir_domain::shelf_reading::out_of_order;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::course_rules::{current_place, own_place, places_today};
use crate::inventory::{Counted, ITEMS, Shelved, in_shelf_order};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

/// How many sessions that ended the list shows (item 14).
const ENDED: i64 = 20;

fn refused(refusal: ShelfInventoryRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::ShelfInventory(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// A stored JSON column, read back.
fn json<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    })
}

fn to_json<T: serde::Serialize>(value: &T) -> rusqlite::Result<String> {
    serde_json::to_string(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// Applies a command of a session.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &ShelfInventoryCommand) -> Checked<WriteOutput> {
    command.check().map_err(refused)?;
    let output = match command {
        ShelfInventoryCommand::Open(plan) => open(tx, plan)?,
        ShelfInventoryCommand::Read(scan) => read(tx, scan)?,
        ShelfInventoryCommand::Close(session) => close(tx, *session)?,
    };
    Ok(WriteOutput::ShelfInventory(output))
}

fn open(tx: &WriteTx<'_>, plan: &ShelfPlan) -> Checked<ShelfInventoryOutput> {
    let connection = tx.connection();
    connection
        .execute(
            "INSERT INTO inventory_sessions (plan, opened_at, opened_by)
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?2)",
            params![to_json(plan).map_err(storage)?, tx.actor()],
        )
        .map_err(storage)?;
    let id = ShelfSessionId(connection.last_insert_rowid());
    Ok(ShelfInventoryOutput::Opened(id))
}

/// What an open session counts; refuses an unknown one and one that ended.
fn plan_of(connection: &Connection, session: ShelfSessionId) -> Checked<ShelfPlan> {
    let found: Option<(ShelfPlan, Option<String>)> = connection
        .query_row(
            "SELECT plan, closed_at FROM inventory_sessions WHERE id = ?1",
            [session.0],
            |row| Ok((json(row, 0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    match found {
        None => Err(refused(ShelfInventoryRefusal::UnknownSession(session))),
        Some((_, Some(at))) => Err(refused(ShelfInventoryRefusal::Closed { at })),
        Some((plan, None)) => Ok(plan),
    }
}

fn close(tx: &WriteTx<'_>, session: ShelfSessionId) -> Checked<ShelfInventoryOutput> {
    plan_of(tx.connection(), session)?;
    tx.connection()
        .execute(
            "UPDATE inventory_sessions
             SET closed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), closed_by = ?2
             WHERE id = ?1",
            params![session.0, tx.actor()],
        )
        .map_err(storage)?;
    Ok(ShelfInventoryOutput::Closed(session))
}

/// The Item just read, with the facts the answer looks at.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about one Item, read from its columns"
)]
struct Found {
    read: ShelfItemRead,
    branch: i64,
    sublocation: Option<i64>,
    collection: Option<i64>,
    lost: bool,
    withdrawn: bool,
    on_loan: bool,
    waiting: bool,
}

/// An Item with its places by name; `?1` says whether the branch is the holding one.
const ITEM: &str = "SELECT i.id, i.instance_id, n.title, i.call_number,
        coalesce(b.name, ''), s.name, c.name,
        CASE WHEN ?1 THEN i.holding_branch ELSE i.home_branch END,
        i.sublocation_id, i.collection_id, i.lost <> 0, i.withdrawn <> 0,
        EXISTS (SELECT 1 FROM items_out WHERE item_id = i.id),
        EXISTS (SELECT 1 FROM holds WHERE item_id = i.id AND found = 'W')
    FROM items i
    JOIN instances n ON n.id = i.instance_id
    LEFT JOIN branches b ON b.id = CASE WHEN ?1 THEN i.holding_branch ELSE i.home_branch END
    LEFT JOIN sublocations s ON s.id = i.sublocation_id
    LEFT JOIN collections c ON c.id = i.collection_id";

fn item_read(row: &Row<'_>) -> rusqlite::Result<ShelfItemRead> {
    Ok(ShelfItemRead {
        item: ItemId(row.get(0)?),
        instance: InstanceId(row.get(1)?),
        title: row.get(2)?,
        call_number: row.get(3)?,
        home: ShelfHome {
            branch: row.get(4)?,
            sublocation: row.get(5)?,
            collection: row.get(6)?,
        },
    })
}

/// The Item with `barcode`: the very text first, by the index, then whatever its case, as
/// the inventory by list finds it.
fn find(
    connection: &Connection,
    barcode: &str,
    side: BranchSide,
) -> rusqlite::Result<Option<Found>> {
    let holding = side == BranchSide::Holding;
    let row = |row: &Row<'_>| {
        Ok(Found {
            read: item_read(row)?,
            branch: row.get(7)?,
            sublocation: row.get(8)?,
            collection: row.get(9)?,
            lost: row.get(10)?,
            withdrawn: row.get(11)?,
            on_loan: row.get(12)?,
            waiting: row.get(13)?,
        })
    };
    let exact = connection
        .prepare_cached(&format!("{ITEM} WHERE i.barcode = ?2"))?
        .query_row(params![holding, barcode], row)
        .optional()?;
    if exact.is_some() {
        return Ok(exact);
    }
    connection
        .prepare_cached(&format!(
            "{ITEM} WHERE i.barcode = ?2 COLLATE NOCASE ORDER BY i.id LIMIT 1"
        ))?
        .query_row(params![holding, barcode], row)
        .optional()
}

impl Found {
    fn in_area(&self, plan: &ShelfPlan) -> bool {
        let area = &plan.area;
        area.branch.is_none_or(|wanted| wanted.0 == self.branch)
            && area
                .sublocation
                .is_none_or(|wanted| Some(wanted.0) == self.sublocation)
            && area
                .collection
                .is_none_or(|wanted| Some(wanted.0) == self.collection)
            && plan.range().holds(self.read.call_number.as_deref())
    }

    /// Item 18: what is wrong with the book, except its order.
    fn problems(&self, in_place: bool) -> Vec<InventoryProblem> {
        if self.withdrawn {
            return vec![InventoryProblem::Withdrawn];
        }
        if self.on_loan {
            return vec![InventoryProblem::CheckedOut];
        }
        let mut problems = Vec::new();
        if self.waiting {
            problems.push(InventoryProblem::SetAside);
        } else if !in_place {
            problems.push(InventoryProblem::WrongPlace);
        }
        if self.lost {
            problems.push(InventoryProblem::WasLost);
        }
        problems
    }
}

/// The readings of a session with the Items they found; `?1` as in [`ITEM`].
const READINGS: &str = "SELECT i.id, i.instance_id, n.title, i.call_number,
        coalesce(b.name, ''), s.name, c.name,
        r.number, r.barcode, r.read_at, r.problems, r.key, a.login
    FROM inventory_readings r
    LEFT JOIN items i ON i.id = r.item_id
    LEFT JOIN instances n ON n.id = i.instance_id
    LEFT JOIN branches b ON b.id = CASE WHEN ?1 THEN i.holding_branch ELSE i.home_branch END
    LEFT JOIN sublocations s ON s.id = i.sublocation_id
    LEFT JOIN collections c ON c.id = i.collection_id
    LEFT JOIN staff_accounts a ON a.id = r.read_by
    WHERE r.session_id = ?2";

/// A stored reading, its key and who made it.
fn stored(row: &Row<'_>) -> rusqlite::Result<(ShelfReading, String, Option<String>)> {
    let item: Option<i64> = row.get(0)?;
    let reading = ShelfReading {
        number: row.get(7)?,
        barcode: row.get(8)?,
        at: row.get(9)?,
        found: item.map(|_| item_read(row)).transpose()?,
        problems: json(row, 10)?,
        neighbors: None,
        before: None,
    };
    Ok((reading, row.get(11)?, row.get(12)?))
}

fn read(tx: &WriteTx<'_>, scan: &ShelfScan) -> Checked<ShelfInventoryOutput> {
    let connection = tx.connection();
    let plan = plan_of(connection, scan.session)?;
    let holding = plan.area.side == BranchSide::Holding;
    let barcode = crate::policy::scanned_barcode(connection, scan.barcode.trim());
    let barcode = &*barcode.map_err(storage)?;
    let mut found = find(connection, barcode, plan.area.side).map_err(storage)?;
    if let Some(found) = &mut found {
        // Item 13 of temporary-places.md: where it stands today is its place.
        let own = (
            found.sublocation.map(SublocationId),
            found.collection.map(CollectionId),
        );
        let today = scan.at.date();
        let stand = current_place(connection, found.read.item, own, today).map_err(storage)?;
        found.sublocation = stand.0.map(|location| location.0);
        found.collection = stand.1.map(|collection| collection.0);
    }
    let item = found.as_ref().map(|found| found.read.item.0);
    let earlier = connection
        .prepare_cached(&format!(
            "{READINGS} AND (r.key = ?3 OR r.item_id = ?4 OR r.barcode = ?5 COLLATE NOCASE)
             ORDER BY r.key = ?3 DESC, r.number LIMIT 1"
        ))
        .and_then(|mut statement| {
            statement
                .query_row(
                    params![holding, scan.session.0, scan.key, item, barcode],
                    stored,
                )
                .optional()
        })
        .map_err(storage)?;
    if let Some((mut reading, key, by)) = earlier {
        // Item 19: the same reading sent again is answered as the first time; the same
        // book read again says when, and only the first reading counts.
        if key != scan.key {
            reading.before = Some(ReadBefore {
                at: reading.at.clone(),
                by,
            });
        }
        let reading = standing(connection, reading).map_err(storage)?;
        return answer(connection, scan.session, reading);
    }
    let in_place = found.as_ref().is_some_and(|found| found.in_area(&plan));
    let mut problems = found.as_ref().map_or_else(
        || vec![InventoryProblem::UnknownBarcode],
        |found| found.problems(in_place),
    );
    // A withdrawn book is no neighbour, as in Koha, nor is one from another shelf.
    let shelved = in_place && found.as_ref().is_some_and(|found| !found.withdrawn);
    if let (true, Some(found)) = (shelved, &found) {
        let before = previous(tx, scan.session).map_err(storage)?;
        let number = found.read.call_number.as_deref().unwrap_or_default();
        if before.is_some_and(|before| out_of_order(&before, number, plan.scheme)) {
            problems.push(InventoryProblem::OutOfOrder);
        }
    }
    if let Some(found) = found.as_ref().filter(|found| !found.withdrawn) {
        let item = (found.read.item, found.read.instance, found.lost);
        crate::inventory::seen(tx, item, (&scan.at, scan.desk))?;
    }
    connection
        .prepare_cached(
            "INSERT INTO inventory_readings
                 (session_id, number, key, barcode, item_id, read_by, read_at, in_place, problems)
             SELECT ?1, 1 + coalesce(max(number), 0), ?2, ?3, ?4, ?5,
                    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?6, ?7
             FROM inventory_readings WHERE session_id = ?1",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                scan.session.0,
                scan.key,
                barcode,
                item,
                tx.actor(),
                shelved,
                to_json(&problems)?
            ])
        })
        .map_err(storage)?;
    let (reading, _, _) = connection
        .prepare_cached(&format!("{READINGS} AND r.key = ?3"))
        .and_then(|mut statement| {
            statement.query_row(params![holding, scan.session.0, scan.key], stored)
        })
        .map_err(storage)?;
    answer(
        connection,
        scan.session,
        standing(connection, reading).map_err(storage)?,
    )
}

/// The reading with the place where the book stood that day, and not its own: what the
/// person at the shelf is told to do with it (docs/specs/catalog/temporary-places.md, item
/// 13).
fn standing(connection: &Connection, mut reading: ShelfReading) -> rusqlite::Result<ShelfReading> {
    let day = day_of(&reading);
    if let (Some(found), Some(day)) = (&mut reading.found, day) {
        let own = own_place(connection, found.item)?;
        let stand = current_place(connection, found.item, own, day)?;
        if stand != own {
            let name = |sql: &str, id: Option<i64>| {
                id.map(|id| {
                    connection
                        .prepare_cached(sql)?
                        .query_row([id], |row| row.get(0))
                })
                .transpose()
            };
            found.home.sublocation = name(
                "SELECT name FROM sublocations WHERE id = ?1",
                stand.0.map(|location| location.0),
            )?;
            found.home.collection = name(
                "SELECT name FROM collections WHERE id = ?1",
                stand.1.map(|collection| collection.0),
            )?;
        }
    }
    Ok(reading)
}

/// The day of a reading, which its moment begins with.
fn day_of(reading: &ShelfReading) -> Option<Date> {
    reading.at.get(..10)?.parse().ok()
}

/// The call number of the last book this person read in place in the session: two people
/// at two ends of a shelf do not put each other's books out of order (item 21).
fn previous(tx: &WriteTx<'_>, session: ShelfSessionId) -> rusqlite::Result<Option<String>> {
    tx.connection()
        .prepare_cached(
            "SELECT coalesce(i.call_number, '') FROM inventory_readings r
             JOIN items i ON i.id = r.item_id
             WHERE r.session_id = ?1 AND r.read_by IS ?2 AND r.in_place = 1
             ORDER BY r.number DESC LIMIT 1",
        )?
        .query_row(params![session.0, tx.actor()], |row| row.get(0))
        .optional()
}

fn answer(
    connection: &Connection,
    session: ShelfSessionId,
    reading: ShelfReading,
) -> Checked<ShelfInventoryOutput> {
    let counts = counts(connection, session).map_err(storage)?;
    Ok(ShelfInventoryOutput::Read(Box::new(reading), counts))
}

fn counts(connection: &Connection, session: ShelfSessionId) -> rusqlite::Result<ShelfCounts> {
    connection
        .prepare_cached(
            "SELECT count(*), count(*) FILTER (WHERE problems <> '[]')
             FROM inventory_readings WHERE session_id = ?1",
        )?
        .query_row([session.0], |row| {
            Ok(ShelfCounts {
                read: row.get(0)?,
                attention: row.get(1)?,
            })
        })
}

/// The books that should stand on the shelves of the area: not withdrawn, lost, on loan or
/// set aside.
///
/// One that stands for some days in another place comes too, and [`neighbors`] says whether it
/// is on this shelf (docs/specs/catalog/temporary-places.md, item 13).
const SHELF: &str = "SELECT i.id, i.call_number, i.sublocation_id, i.collection_id FROM items i
    WHERE i.withdrawn = 0 AND i.lost = 0 AND i.call_number IS NOT NULL AND i.id <> ?1
      AND (?3 IS NULL OR CASE WHEN ?2 THEN i.holding_branch ELSE i.home_branch END = ?3)
      AND ((?4 IS NULL OR i.sublocation_id = ?4) AND (?5 IS NULL OR i.collection_id = ?5)
           OR i.id IN (SELECT item_id FROM item_temporary_places)
           OR i.id IN (SELECT item_id FROM course_item_rules))
      AND NOT EXISTS (SELECT 1 FROM items_out WHERE item_id = i.id)
      AND NOT EXISTS (SELECT 1 FROM holds WHERE item_id = i.id AND found = 'W')";

fn neighbor(row: &Row<'_>) -> rusqlite::Result<ShelfNeighbor> {
    Ok(ShelfNeighbor {
        call_number: row.get(0)?,
        title: row.get(1)?,
    })
}

/// Item 18: the book read right before one out of order, and the two between which this one
/// belongs.
fn neighbors(
    connection: &Connection,
    session: ShelfSessionId,
    (number, found, day): (u32, &ShelfItemRead, Date),
) -> rusqlite::Result<Option<ShelfNeighbors>> {
    let last = connection
        .query_row(
            "SELECT coalesce(i.call_number, ''), n.title
             FROM inventory_readings r
             JOIN items i ON i.id = r.item_id
             JOIN instances n ON n.id = i.instance_id
             WHERE r.session_id = ?1 AND r.number < ?2 AND r.in_place = 1
               AND r.read_by IS (SELECT read_by FROM inventory_readings
                                 WHERE session_id = ?1 AND number = ?2)
             ORDER BY r.number DESC LIMIT 1",
            params![session.0, number],
            neighbor,
        )
        .optional()?;
    let plan: ShelfPlan = connection.query_row(
        "SELECT plan FROM inventory_sessions WHERE id = ?1",
        [session.0],
        |row| json(row, 0),
    )?;
    let number = found.call_number.as_deref().unwrap_or_default();
    let Some(mut places) = Neighbors::of(number, plan.scheme) else {
        return Ok(None);
    };
    let InventoryArea {
        branch,
        side,
        sublocation,
        collection,
        ..
    } = &plan.area;
    let away = places_today(connection, day)?;
    let mut statement = connection.prepare_cached(SHELF)?;
    let mut rows = statement.query(params![
        found.item.0,
        *side == BranchSide::Holding,
        branch.map(|id| id.0),
        sublocation.map(|id| id.0),
        collection.map(|id| id.0),
    ])?;
    while let Some(row) = rows.next()? {
        let item = ItemId(row.get(0)?);
        let own = (
            row.get::<_, Option<i64>>(2)?.map(SublocationId),
            row.get::<_, Option<i64>>(3)?.map(CollectionId),
        );
        let (location, collected) = away.get(&item).copied().unwrap_or(own);
        if sublocation.is_none_or(|wanted| Some(wanted) == location)
            && collection.is_none_or(|wanted| Some(wanted) == collected)
        {
            places.offer(item, row.get_ref(1)?.as_str()?);
        }
    }
    let (before, after, _) = places.found();
    let book = |item: Option<ItemId>| {
        item.map(|item| {
            connection.query_row(
                "SELECT coalesce(i.call_number, ''), n.title
                 FROM items i JOIN instances n ON n.id = i.instance_id WHERE i.id = ?1",
                [item.0],
                neighbor,
            )
        })
        .transpose()
    };
    Ok(Some(ShelfNeighbors {
        last,
        before: book(before)?,
        after: book(after)?,
    }))
}

const SESSIONS: &str = "SELECT s.id, s.plan, s.opened_at, opened.login, s.closed_at
    FROM inventory_sessions s LEFT JOIN staff_accounts opened ON opened.id = s.opened_by";

fn session(connection: &Connection, row: &Row<'_>) -> rusqlite::Result<ShelfSession> {
    let id = ShelfSessionId(row.get(0)?);
    let plan: ShelfPlan = json(row, 1)?;
    let area = &plan.area;
    let places = [
        ("branches", area.branch.map(|id| id.0)),
        ("sublocations", area.sublocation.map(|id| id.0)),
        ("collections", area.collection.map(|id| id.0)),
    ];
    let mut names = Vec::new();
    for (table, id) in places {
        if let Some(id) = id {
            // The table is one of the three above, never text from outside.
            let name: Option<String> = connection
                .prepare_cached(&format!("SELECT name FROM {table} WHERE id = ?1"))?
                .query_row([id], |row| row.get(0))
                .optional()?;
            names.extend(name);
        }
    }
    Ok(ShelfSession {
        id,
        places: names,
        opened_at: row.get(2)?,
        opened_by: row.get(3)?,
        closed_at: row.get(4)?,
        counts: counts(connection, id)?,
        plan,
    })
}

fn sessions(connection: &Connection) -> rusqlite::Result<Vec<ShelfSession>> {
    let mut found = Vec::new();
    // An open session is never left out of the list; `-1` is no limit.
    for (which, limit) in [
        ("WHERE s.closed_at IS NULL ORDER BY s.id DESC", -1),
        (
            "WHERE s.closed_at IS NOT NULL ORDER BY s.closed_at DESC, s.id DESC",
            ENDED,
        ),
    ] {
        let mut statement = connection.prepare_cached(&format!("{SESSIONS} {which} LIMIT ?1"))?;
        for row in statement.query_map([limit], |row| session(connection, row))? {
            found.push(row?);
        }
    }
    Ok(found)
}

fn one(connection: &Connection, id: ShelfSessionId) -> rusqlite::Result<Option<ShelfSession>> {
    connection
        .prepare_cached(&format!("{SESSIONS} WHERE s.id = ?1"))?
        .query_row([id.0], |row| session(connection, row))
        .optional()
}

fn page(connection: &Connection, id: ShelfSessionId) -> rusqlite::Result<Option<ShelfSessionPage>> {
    let Some(session) = one(connection, id)? else {
        return Ok(None);
    };
    let holding = session.plan.area.side == BranchSide::Holding;
    let shown = i64::try_from(SHOWN).unwrap_or(i64::MAX);
    let latest = connection
        .prepare_cached(&format!("{READINGS} ORDER BY r.number DESC LIMIT ?3"))?
        .query_map(params![holding, id.0, shown], |row| {
            standing(connection, stored(row)?.0)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(ShelfSessionPage { session, latest }))
}

/// Item 27: the Items the session expects and nobody read in it, in shelf order.
fn missing(
    connection: &Connection,
    (id, today): (ShelfSessionId, Date),
    (offset, limit): (usize, usize),
) -> rusqlite::Result<Option<ShelfList<ShelfMissing>>> {
    let Some(session) = one(connection, id)? else {
        return Ok(None);
    };
    let plan = &session.plan;
    let counted = Counted {
        area: &plan.area,
        filters: &plan.filters,
        range: plan.range(),
    };
    let away = places_today(connection, today)?;
    let mut items = Vec::new();
    // The branch is asked of the database, so that a large collection is not read whole.
    let mut statement = connection.prepare_cached(&format!(
        "{ITEMS} WHERE (?1 IS NULL OR CASE WHEN ?2 THEN i.holding_branch ELSE i.home_branch END = ?1)
           AND NOT EXISTS (SELECT 1 FROM inventory_readings
                           WHERE item_id = i.id AND session_id = ?3)"
    ))?;
    let mut rows = statement.query(params![
        plan.area.branch.map(|branch| branch.0),
        plan.area.side == BranchSide::Holding,
        id.0,
    ])?;
    while let Some(row) = rows.next()? {
        let mut item = Shelved::from_row(row)?;
        item.stand(&away);
        if item.expected(&counted) {
            items.push(item);
        }
    }
    in_shelf_order(&mut items, plan.scheme);
    Ok(Some(ShelfList {
        total: items.len(),
        lines: items
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|item| ShelfMissing {
                statuses: item
                    .statuses()
                    .into_iter()
                    .filter(|(_, number)| *number != 0)
                    .collect(),
                item: item.item,
                barcode: item.barcode,
                title: item.title,
                call_number: item.call_number,
                last_seen: item.last_seen,
                on_loan: item.on_loan,
                waiting: item.waiting,
            })
            .collect(),
        session,
    }))
}

/// Item 28: the readings with a problem.
fn attention(
    connection: &Connection,
    id: ShelfSessionId,
    (offset, limit): (usize, usize),
) -> rusqlite::Result<Option<ShelfList<ShelfAttention>>> {
    let Some(session) = one(connection, id)? else {
        return Ok(None);
    };
    let holding = session.plan.area.side == BranchSide::Holding;
    let whole = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
    let lines = connection
        .prepare_cached(&format!(
            "{READINGS} AND r.problems <> '[]' ORDER BY r.number LIMIT ?3 OFFSET ?4"
        ))?
        .query_map(params![holding, id.0, whole(limit), whole(offset)], |row| {
            let (reading, _, by) = stored(row)?;
            let reading = standing(connection, reading)?;
            Ok(ShelfAttention { reading, by })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(ShelfList {
        total: usize::try_from(session.counts.attention).unwrap_or(usize::MAX),
        lines,
        session,
    }))
}

fn unavailable(error: &dyn std::error::Error) -> ShelfInventoryError {
    ShelfInventoryError::Unavailable(error.to_string())
}

impl ShelfInventories for ElzevirStore {
    fn shelf_sessions(&self) -> Result<Vec<ShelfSession>, ShelfInventoryError> {
        self.readers()
            .read(sessions)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn shelf_session(
        &self,
        id: ShelfSessionId,
    ) -> Result<Option<ShelfSessionPage>, ShelfInventoryError> {
        self.readers()
            .read(|connection| page(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn shelf_missing(
        &self,
        (id, today): (ShelfSessionId, Date),
        offset: usize,
        limit: usize,
    ) -> Result<Option<ShelfList<ShelfMissing>>, ShelfInventoryError> {
        self.readers()
            .read(|connection| missing(connection, (id, today), (offset, limit)))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn shelf_attention(
        &self,
        id: ShelfSessionId,
        offset: usize,
        limit: usize,
    ) -> Result<Option<ShelfList<ShelfAttention>>, ShelfInventoryError> {
        self.readers()
            .read(|connection| attention(connection, id, (offset, limit)))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_shelf_inventory(
        &self,
        actor: StaffId,
        command: ShelfInventoryCommand,
    ) -> Result<ShelfInventoryOutput, ShelfInventoryError> {
        let read_in = match &command {
            ShelfInventoryCommand::Read(scan) => Some(scan.session),
            _ => None,
        };
        let pending = self
            .submit_as(actor.0, WriteCommand::ShelfInventory(command))
            .map_err(|error| match error {
                SubmitError::Busy => ShelfInventoryError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        let mut output = match pending.wait() {
            Ok(WriteOutput::ShelfInventory(output)) => output,
            Ok(_) => {
                return Err(ShelfInventoryError::Unavailable(
                    "the writer answered another command".to_owned(),
                ));
            }
            Err(CommandFailed::Rejected(WriteRefusal::ShelfInventory(refusal))) => {
                return Err(ShelfInventoryError::Refused(refusal));
            }
            Err(error) => return Err(unavailable(&error)),
        };
        if let (ShelfInventoryOutput::Read(reading, _), Some(session)) = (&mut output, read_in)
            && reading.problems.contains(&InventoryProblem::OutOfOrder)
            && reading.before.is_none()
            && let Some(found) = &reading.found
            && let Some(day) = day_of(reading)
        {
            reading.neighbors = self
                .readers()
                .read(|connection| neighbors(connection, session, (reading.number, found, day)))
                .map_err(|error: rusqlite::Error| unavailable(&error))?;
        }
        Ok(output)
    }
}
