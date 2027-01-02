// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the staff took Items for some days, on `SQLite`
//! (docs/specs/catalog/temporary-places.md; ADR 0039). An Item's row keeps its own location;
//! `course_rules` asks here for the one of the day.

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::entity_image::TakenImage;
use elzevir_app::item_list::{ListRefusal, MAX_LIST};
use elzevir_app::temporary_places::{
    ListedPlace, PLACES_PAGE_SIZE, PlaceGroup, PlaceReturn, PlacesAsked, PlacesPage, PlacesWanted,
    TakenItems, TemporaryPlaceCommand, TemporaryPlaceOutcome, TemporaryPlaceRefusal,
    TemporaryPlaceResult,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, SublocationId};
use elzevir_domain::course_rule::CourseDays;
use elzevir_domain::temporary_place::{TemporaryPlace, TemporaryPlaceId, in_the_way, reason};
use jiff::ToSpan as _;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::cached::CachedStatements;
use crate::catalog::{record_changed, refused};
use crate::course_rules::{self, days};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refusal(why: TemporaryPlaceRefusal) -> Failed {
    refused(CatalogRefusal::TemporaryPlace(why))
}

/// A place from its columns: number, location, reason, first and last day, and whether the
/// search was told of it.
fn place_at(row: &Row<'_>, column: usize) -> rusqlite::Result<TemporaryPlace> {
    Ok(TemporaryPlace {
        id: TemporaryPlaceId(row.get(column)?),
        location: SublocationId(row.get(column + 1)?),
        reason: row.get(column + 2)?,
        days: days(row, column + 3)?,
        in_search: row.get(column + 5)?,
    })
}

/// The temporary places of the Item, of any day, the first to begin first.
pub(crate) fn kept(
    connection: &Connection,
    ItemId(item): ItemId,
) -> rusqlite::Result<Vec<TemporaryPlace>> {
    connection
        .prepare_cached(
            "SELECT id, sublocation_id, reason, first_day, last_day, in_search
             FROM item_temporary_places WHERE item_id = ?1 ORDER BY first_day, id",
        )?
        .query_map([item], |row| place_at(row, 0))?
        .collect()
}

/// The same, for who asks where the Item is: none while a rule of the desk has it in the
/// cart or the processing room, which come first (item 3).
pub(crate) fn of_item(
    connection: &Connection,
    item: ItemId,
) -> rusqlite::Result<Vec<TemporaryPlace>> {
    let places = kept(connection, item)?;
    if places.is_empty() || in_passing(connection, item)? {
        return Ok(Vec::new());
    }
    Ok(places)
}

fn in_passing(connection: &Connection, ItemId(item): ItemId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT 1 FROM items_in_passing p JOIN items i ON i.id = p.item_id
             WHERE p.item_id = ?1 AND p.at_sublocation = i.sublocation_id",
        )?
        .exists([item])
}

/// Whether some Item has a temporary place, of any day.
pub(crate) fn any(connection: &Connection) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM item_temporary_places)")?
        .query_row([], |row| row.get(0))
}

/// Whether the Item stays at its home branch and not at `home`: it is in a location of the
/// branch it would leave, will be, or was and nobody said it is back (item 6).
pub(crate) fn keep_home(
    connection: &Connection,
    ItemId(item): ItemId,
    BranchId(home): BranchId,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT 1 FROM item_temporary_places p JOIN items i ON i.id = p.item_id
             WHERE p.item_id = ?1 AND i.home_branch <> ?2 AND p.put_back_on IS NULL
               AND i.sublocation_id IS NOT p.sublocation_id",
        )?
        .exists([item, home])
}

/// `catalog.temporary_place`.
pub(crate) fn run(
    tx: &WriteTx<'_>,
    command: &TemporaryPlaceCommand,
) -> Result<CatalogOutput, Failed> {
    let today = tx.at()?.date();
    allowed(tx)?;
    let outcomes = match command {
        TemporaryPlaceCommand::Take(taken) => take(tx, taken, today)?,
        TemporaryPlaceCommand::SetLastDay { places, last } => {
            if last.is_some_and(|last| last < today) {
                return Err(refusal(TemporaryPlaceRefusal::Days));
            }
            each(tx, places, |place, item| {
                set_last_day(tx.connection(), place, item, (*last, today))
            })?
        }
        TemporaryPlaceCommand::End { places } => each(tx, places, |place, _| {
            end(tx.connection(), place, today)?;
            Ok(TemporaryPlaceResult::Ended)
        })?,
        TemporaryPlaceCommand::PutBack(item) => vec![put_back(tx, *item, today)?],
    };
    let mut changed: Vec<InstanceId> = Vec::new();
    for outcome in outcomes.iter().filter(|outcome| outcome.result.is_done()) {
        if let Some(instance) = outcome.instance
            && !changed.contains(&instance)
        {
            changed.push(instance);
        }
    }
    for instance in changed {
        record_changed(tx, instance)?;
    }
    send_to_search(tx, today)?;
    Ok(CatalogOutput::TemporaryPlaces(outcomes))
}

/// Refuses an account that changes only some fields of Items, when the location is not one
/// of them (item 7).
fn allowed(tx: &WriteTx<'_>) -> Result<(), Failed> {
    let limits = crate::item_list::limits_of(tx.connection(), tx.actor())?;
    if limits.is_some_and(|fields| !fields.allows("location")) {
        return Err(refusal(TemporaryPlaceRefusal::NotForAccount));
    }
    Ok(())
}

/// What is asked of an Item before anything else.
struct Seen {
    instance: InstanceId,
    label: String,
    home: BranchId,
    own: Option<SublocationId>,
    out_of_use: bool,
}

fn seen(connection: &Connection, item: ItemId) -> rusqlite::Result<Option<Seen>> {
    connection
        .prepare_cached(
            "SELECT i.instance_id, coalesce(i.barcode, CAST(i.id AS TEXT)), i.home_branch,
                    CASE WHEN p.item_id IS NULL THEN i.sublocation_id ELSE p.own_sublocation END,
                    i.lost <> 0 OR i.withdrawn <> 0
             FROM items i LEFT JOIN items_in_passing p
                  ON p.item_id = i.id AND p.at_sublocation = i.sublocation_id
             WHERE i.id = ?1",
        )?
        .query_row([item.0], |row| {
            Ok(Seen {
                instance: InstanceId(row.get(0)?),
                label: row.get(1)?,
                home: BranchId(row.get(2)?),
                own: row.get::<_, Option<i64>>(3)?.map(SublocationId),
                out_of_use: row.get(4)?,
            })
        })
        .optional()
}

/// The branch and the name of a location.
fn location(
    connection: &Connection,
    SublocationId(id): SublocationId,
) -> rusqlite::Result<Option<(BranchId, String)>> {
    connection
        .prepare_cached("SELECT branch_id, name FROM sublocations WHERE id = ?1")?
        .query_row([id], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))
        .optional()
}

fn take(
    tx: &WriteTx<'_>,
    taken: &TakenItems,
    today: Date,
) -> Result<Vec<TemporaryPlaceOutcome>, Failed> {
    let connection = tx.connection();
    let (items, days) = taken.checked(today).map_err(refusal)?;
    let why = reason(&taken.reason).unwrap_or_default();
    let Some((branch, _)) = location(connection, taken.location).map_err(StoreError::from)? else {
        return Err(refusal(TemporaryPlaceRefusal::UnknownLocation));
    };
    let reach = crate::items_apart::items_kept_to(tx)?;
    let mut outcomes = Vec::with_capacity(items.len());
    for item in items {
        let found = seen(connection, item).map_err(StoreError::from)?;
        let result = match &found {
            None => TemporaryPlaceResult::Gone,
            Some(found) if !reach.covers(found.home) => TemporaryPlaceResult::OutOfReach,
            Some(found) if found.home != branch => TemporaryPlaceResult::OfAnotherBranch,
            Some(found) if found.out_of_use => TemporaryPlaceResult::OutOfUse,
            Some(found) if found.own == Some(taken.location) => TemporaryPlaceResult::SamePlace,
            Some(_) => {
                if let Some(way) = met(connection, item, days).map_err(StoreError::from)? {
                    way
                } else {
                    write(connection, item, taken.location, why, days).map_err(StoreError::from)?;
                    TemporaryPlaceResult::Taken
                }
            }
        };
        outcomes.push(outcome(item, found, result));
    }
    Ok(outcomes)
}

fn outcome(
    item: ItemId,
    seen: Option<Seen>,
    result: TemporaryPlaceResult,
) -> TemporaryPlaceOutcome {
    let (instance, label) = seen.map_or_else(
        || (None, item.0.to_string()),
        |seen| (Some(seen.instance), seen.label),
    );
    TemporaryPlaceOutcome {
        item,
        instance,
        label,
        result,
    }
}

/// The place the Item has on some of `days` already (item 5).
fn met(
    connection: &Connection,
    item: ItemId,
    days: CourseDays,
) -> rusqlite::Result<Option<TemporaryPlaceResult>> {
    let places = kept(connection, item)?;
    in_the_way(&places, days)
        .map(|other| {
            Ok(TemporaryPlaceResult::InTheWay {
                location: location(connection, other.location)?
                    .map(|(_, name)| name)
                    .unwrap_or_default(),
                first: other.days.first(),
                last: other.days.last(),
            })
        })
        .transpose()
}

/// Writes a place the checks let in, and its number.
pub(crate) fn write(
    connection: &Connection,
    item: ItemId,
    location: SublocationId,
    reason: &str,
    days: CourseDays,
) -> rusqlite::Result<i64> {
    connection
        .prepare_cached(
            "INSERT INTO item_temporary_places
                 (item_id, sublocation_id, reason, first_day, last_day)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .insert(params![
            item.0,
            location.0,
            reason,
            days.first().to_string(),
            days.last().map(|last| last.to_string())
        ])
}

/// Brings back a place the Item had when it went to the bin; whether it still fits with the
/// others (item 18).
pub(crate) fn restore(
    connection: &Connection,
    item: ItemId,
    location: i64,
    image: &TakenImage,
) -> rusqlite::Result<bool> {
    let Some(days) = CourseDays::new(image.first, image.last) else {
        return Ok(false);
    };
    if in_the_way(&kept(connection, item)?, days).is_some() {
        return Ok(false);
    }
    let place = write(
        connection,
        item,
        SublocationId(location),
        &image.reason,
        days,
    )?;
    connection.execute_cached(
        "UPDATE item_temporary_places SET put_back_on = ?2 WHERE id = ?1",
        params![place, image.put_back.map(|day| day.to_string())],
    )?;
    Ok(true)
}

/// Does `act` on each of `places` whose Item the account may change; one that is not there
/// any more is passed over, for somebody ended it first.
fn each(
    tx: &WriteTx<'_>,
    places: &[i64],
    act: impl Fn(&TemporaryPlace, ItemId) -> rusqlite::Result<TemporaryPlaceResult>,
) -> Result<Vec<TemporaryPlaceOutcome>, Failed> {
    if places.len() > MAX_LIST {
        return Err(refusal(TemporaryPlaceRefusal::List(ListRefusal::TooMany {
            count: places.len(),
            max: MAX_LIST,
        })));
    }
    let connection = tx.connection();
    let reach = crate::items_apart::items_kept_to(tx)?;
    let mut outcomes = Vec::new();
    for id in places {
        let found = connection
            .prepare_cached(
                "SELECT id, sublocation_id, reason, first_day, last_day, in_search, item_id
                 FROM item_temporary_places WHERE id = ?1",
            )
            .and_then(|mut query| {
                query
                    .query_row([id], |row| Ok((place_at(row, 0)?, ItemId(row.get(6)?))))
                    .optional()
            })
            .map_err(StoreError::from)?;
        let Some((place, item)) = found else {
            continue;
        };
        let seen = seen(connection, item).map_err(StoreError::from)?;
        let result = if seen.as_ref().is_some_and(|seen| reach.covers(seen.home)) {
            act(&place, item).map_err(StoreError::from)?
        } else {
            TemporaryPlaceResult::OutOfReach
        };
        outcomes.push(outcome(item, seen, result));
    }
    Ok(outcomes)
}

fn set_last_day(
    connection: &Connection,
    place: &TemporaryPlace,
    item: ItemId,
    (last, today): (Option<Date>, Date),
) -> rusqlite::Result<TemporaryPlaceResult> {
    if place.days.last().is_some_and(|ended| ended < today) {
        // It ended, and the book may be back on its shelf: another place says it now.
        return Ok(TemporaryPlaceResult::Gone);
    }
    let Some(days) = CourseDays::new(place.days.first(), last) else {
        // It begins after the day asked: it would hold on no day.
        connection.execute_cached(
            "DELETE FROM item_temporary_places WHERE id = ?1",
            [place.id.0],
        )?;
        return Ok(TemporaryPlaceResult::Ended);
    };
    let mut others = kept(connection, item)?;
    others.retain(|other| other.id != place.id);
    if let Some(other) = in_the_way(&others, days) {
        return Ok(TemporaryPlaceResult::InTheWay {
            location: location(connection, other.location)?
                .map(|(_, name)| name)
                .unwrap_or_default(),
            first: other.days.first(),
            last: other.days.last(),
        });
    }
    connection.execute_cached(
        "UPDATE item_temporary_places SET last_day = ?2 WHERE id = ?1",
        params![place.id.0, last.map(|last| last.to_string())],
    )?;
    Ok(TemporaryPlaceResult::Changed)
}

/// Ends the place from `today` on; one that begins today or later leaves nothing behind but
/// its History (item 10).
fn end(connection: &Connection, place: &TemporaryPlace, today: Date) -> rusqlite::Result<()> {
    let yesterday = today.checked_sub(1.day()).unwrap_or(today);
    if place.days.first() > yesterday {
        connection.execute_cached(
            "DELETE FROM item_temporary_places WHERE id = ?1",
            [place.id.0],
        )?;
        return Ok(());
    }
    // One that ended before is as it was.
    connection.execute_cached(
        "UPDATE item_temporary_places SET last_day = ?2
         WHERE id = ?1 AND (last_day IS NULL OR last_day > ?2)",
        params![place.id.0, yesterday.to_string()],
    )?;
    Ok(())
}

/// The condition of a place that ended and whose Item nobody said is back (item 11).
const ENDED: &str = "p.last_day < ?1 AND p.put_back_on IS NULL
    AND i.lost = 0 AND i.withdrawn = 0 AND i.sublocation_id IS NOT p.sublocation_id
    AND NOT EXISTS (SELECT 1 FROM item_temporary_places q
                    WHERE q.item_id = p.item_id AND q.first_day <= ?1
                      AND (q.last_day IS NULL OR q.last_day >= ?1))";

fn put_back(tx: &WriteTx<'_>, item: ItemId, today: Date) -> Result<TemporaryPlaceOutcome, Failed> {
    let connection = tx.connection();
    let found = seen(connection, item).map_err(StoreError::from)?;
    let reach = crate::items_apart::items_kept_to(tx)?;
    let result = match &found {
        None => TemporaryPlaceResult::Gone,
        Some(found) if !reach.covers(found.home) => TemporaryPlaceResult::OutOfReach,
        Some(_) if mark(connection, item, today).map_err(StoreError::from)? == 0 => {
            TemporaryPlaceResult::SamePlace
        }
        Some(_) => TemporaryPlaceResult::PutBack,
    };
    Ok(outcome(item, found, result))
}

/// Marks the places of the Item that ended: it is in the hands of who shelves it.
fn mark(connection: &Connection, item: ItemId, today: Date) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "UPDATE item_temporary_places SET put_back_on = ?2
         WHERE item_id = ?1 AND put_back_on IS NULL AND last_day < ?2",
        params![item.0, today.to_string()],
    )
}

/// What a check-in at the staff's desk says of the Item (item 11); `None` when nobody took
/// it anywhere, or when it is back already.
pub(crate) fn at_return(
    connection: &Connection,
    item: ItemId,
    today: Date,
) -> rusqlite::Result<Option<PlaceReturn>> {
    let places = of_item(connection, item)?;
    let holding = places.iter().find(|place| place.days.hold_on(today));
    let (place, went_back) = if let Some(place) = holding {
        (place, false)
    } else {
        let left: Option<i64> = connection
            .prepare_cached(&format!(
                "SELECT p.id FROM item_temporary_places p JOIN items i ON i.id = p.item_id
                 WHERE p.item_id = ?2 AND {ENDED} ORDER BY p.last_day DESC, p.id DESC LIMIT 1"
            ))?
            .query_row(params![today.to_string(), item.0], |row| row.get(0))
            .optional()?;
        let Some(place) = places.iter().find(|place| Some(place.id.0) == left) else {
            return Ok(None);
        };
        (place, true)
    };
    mark(connection, item, today)?;
    let own = course_rules::own_place(connection, item)?;
    let goes = course_rules::current_place(connection, item, own, today)?;
    let name = |id: SublocationId| {
        location(connection, id).map(|found| found.map(|(_, name)| name).unwrap_or_default())
    };
    Ok(Some(PlaceReturn {
        at: name(place.location)?,
        reason: place.reason.clone(),
        last: place.days.last(),
        goes: goes.0.map(name).transpose()?,
        went_back,
    }))
}

/// What a list of places is read from, with the parameters of [`wanted`].
const LISTED: &str = "item_temporary_places p JOIN items i ON i.id = p.item_id
     JOIN sublocations s ON s.id = p.sublocation_id
     WHERE (?2 IS NULL OR i.home_branch = ?2)
       AND (?3 IS NULL OR (p.sublocation_id = ?3 AND p.reason = ?4))";

/// The condition of the list asked for.
const fn which(asked: PlacesAsked) -> &'static str {
    match asked {
        PlacesAsked::Away => "(p.last_day IS NULL OR p.last_day >= ?1)",
        PlacesAsked::ToPutBack => ENDED,
    }
}

type Wanted = (String, Option<i64>, Option<i64>, Option<String>);

/// The first four parameters of the lists.
fn wanted(asked: &PlacesWanted) -> Wanted {
    (
        asked.today.to_string(),
        asked.branch.map(|branch| branch.0),
        asked.of.as_ref().map(|(location, _)| location.0),
        asked.of.as_ref().map(|(_, reason)| reason.clone()),
    )
}

/// A page of the Items that are away, or to put back (items 9 and 11).
pub(crate) fn page(
    connection: &Connection,
    asked: &PlacesWanted,
    offset: usize,
) -> rusqlite::Result<PlacesPage> {
    let (day, branch, at, reason) = wanted(asked);
    let which = which(asked.asked);
    let order = match asked.asked {
        PlacesAsked::Away => {
            "p.last_day IS NULL, p.last_day, p.first_day, s.name COLLATE NAMES, i.call_number, p.id"
        }
        PlacesAsked::ToPutBack => "s.name COLLATE NAMES, i.call_number, p.id",
    };
    let total: i64 = connection
        .prepare_cached(&format!("SELECT count(*) FROM {LISTED} AND {which}"))?
        .query_row(params![day, branch, at, reason], |row| row.get(0))?;
    let (limit, skip) = (
        i64::try_from(PLACES_PAGE_SIZE).unwrap_or(i64::MAX),
        i64::try_from(offset).unwrap_or(i64::MAX),
    );
    let items = connection
        .prepare_cached(&format!(
            "SELECT p.id, p.sublocation_id, p.reason, p.first_day, p.last_day, p.in_search,
                    i.id, i.instance_id, i.barcode,
                    (SELECT title FROM instances WHERE id = i.instance_id), i.call_number,
                    (SELECT name FROM branches WHERE id = i.home_branch), s.name,
                    (SELECT o.name FROM sublocations o WHERE o.id = i.sublocation_id),
                    EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
             FROM {LISTED} AND {which} ORDER BY {order} LIMIT ?5 OFFSET ?6"
        ))?
        .query_map(params![day, branch, at, reason, limit, skip], |row| {
            Ok(ListedPlace {
                place: place_at(row, 0)?,
                item: ItemId(row.get(6)?),
                instance: InstanceId(row.get(7)?),
                barcode: row.get(8)?,
                title: row.get(9)?,
                call_number: row.get(10)?,
                branch: row.get(11)?,
                at: row.get(12)?,
                goes: row.get(13)?,
                on_loan: row.get(14)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let none: (Option<i64>, Option<String>) = (None, None);
    let groups = connection
        .prepare_cached(&format!(
            "SELECT p.sublocation_id, s.name, p.reason, count(*) FROM {LISTED} AND {which}
             GROUP BY p.sublocation_id, p.reason ORDER BY s.name COLLATE NAMES, p.reason"
        ))?
        .query_map(params![day, branch, none.0, none.1], |row| {
            Ok(PlaceGroup {
                location: SublocationId(row.get(0)?),
                at: row.get(1)?,
                reason: row.get(2)?,
                count: usize::try_from(row.get::<_, i64>(3)?).unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(PlacesPage {
        total: usize::try_from(total).unwrap_or_default(),
        items,
        groups,
    })
}

/// The numbers of the places of a list, one more than a command takes at most: the person
/// is told that there are too many.
pub(crate) fn numbers(connection: &Connection, asked: &PlacesWanted) -> rusqlite::Result<Vec<i64>> {
    let (day, branch, at, reason) = wanted(asked);
    let most = i64::try_from(MAX_LIST)
        .unwrap_or(i64::MAX)
        .saturating_add(1);
    connection
        .prepare_cached(&format!(
            "SELECT p.id FROM {LISTED} AND {} ORDER BY p.id LIMIT ?5",
            which(asked.asked)
        ))?
        .query_map(params![day, branch, at, reason, most], |row| row.get(0))?
        .collect()
}

/// The records whose search entry has another place than today's: a place of theirs began
/// or ended since it was written (item 14).
pub(crate) fn out_of_step(
    connection: &Connection,
    today: Date,
) -> rusqlite::Result<Vec<InstanceId>> {
    connection
        .prepare_cached(
            "SELECT DISTINCT i.instance_id FROM item_temporary_places p
             JOIN items i ON i.id = p.item_id
             WHERE p.in_search <> (p.first_day <= ?1 AND (p.last_day IS NULL OR p.last_day >= ?1))
             ORDER BY i.instance_id",
        )?
        .query_map([today.to_string()], |row| row.get(0).map(InstanceId))?
        .collect()
}

/// `catalog.temporary_places_in_search`: sends those records to the search index, and says
/// how many they were.
pub(crate) fn refresh_search(tx: &WriteTx<'_>) -> Result<CatalogOutput, Failed> {
    let today = tx.at()?.date();
    Ok(CatalogOutput::PlacesInSearch(send_to_search(tx, today)?))
}

fn send_to_search(tx: &WriteTx<'_>, today: Date) -> Result<usize, StoreError> {
    let records = out_of_step(tx.connection(), today)?;
    for instance in &records {
        crate::catalog::reindex(tx, *instance)?;
    }
    settle_search(tx.connection(), today)?;
    Ok(records.len())
}

/// Notes that the index was sent every place as it is on `today`.
fn settle_search(connection: &Connection, today: Date) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "UPDATE item_temporary_places
         SET in_search = (first_day <= ?1 AND (last_day IS NULL OR last_day >= ?1))
         WHERE in_search <> (first_day <= ?1 AND (last_day IS NULL OR last_day >= ?1))",
        [today.to_string()],
    )
}

impl ElzevirStore {
    /// Whether a temporary place began or ended since the search was last told (item 14).
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the database cannot be read.
    pub fn temporary_places_turned(&self, today: Date) -> Result<bool, StoreError> {
        self.readers()
            .read(|connection| out_of_step(connection, today).map(|records| !records.is_empty()))
            .map_err(StoreError::from)
    }
}
