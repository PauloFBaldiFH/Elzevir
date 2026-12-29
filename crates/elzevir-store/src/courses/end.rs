// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of a period: the Items that go back to their shelf, and what the next period takes
//! along (docs/specs/circulation/course-reserves.md, items 26 to 26f).

use elzevir_app::courses::{
    BackPage, Copied, CourseOutput, CourseRefusal, CourseReturn, ITEMS_PAGE_SIZE, ItemToPutBack,
    OfferingDetails, Stand, WhichItem,
};
use elzevir_domain::catalog::{BranchId, CollectionId, ItemId, SublocationId};
use elzevir_domain::course_rule::{CourseChange, CourseDays, OfferingId, goes_back, place_on};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::aside::{fits, label, of_reach};
use super::{Failed, add_offering, named, offering, refused, storage};
use crate::cached::CachedStatements;
use crate::{CommandFailed, WriteTx, course_rules};

/// An Item an ended course left somewhere.
struct Left {
    item: ItemId,
    home: BranchId,
    own: Stand,
    change: CourseChange,
    offering: OfferingId,
    ended: Option<Date>,
    /// The names of where it stands, for the order of the list.
    place: (String, String, String, String),
}

/// The rules of courses that ended or were switched off after they began, whose Item was not
/// put back since: the latest of each Item. Lost and withdrawn Items are nowhere to be
/// carried from.
const LEFT: &str = "SELECT r.item_id, i.home_branch, i.sublocation_id, i.collection_id,
        r.sublocation_id, r.collection_id, r.offering_id, o.first_day, o.last_day,
        (SELECT name FROM branches WHERE id = i.home_branch),
        coalesce((SELECT name FROM sublocations
                  WHERE id = coalesce(r.sublocation_id, i.sublocation_id)), ''),
        coalesce((SELECT name FROM collections
                  WHERE id = coalesce(r.collection_id, i.collection_id)), ''),
        coalesce(i.call_number, '')
    FROM course_item_rules r JOIN course_offerings o ON o.id = r.offering_id
    JOIN items i ON i.id = r.item_id
    WHERE r.put_back_on IS NULL AND (r.sublocation_id IS NOT NULL OR r.collection_id IS NOT NULL)
      AND o.first_day <= ?1 AND (o.last_day < ?1 OR o.is_on = 0)
      AND i.lost = 0 AND i.withdrawn = 0";
const LATEST: &str = "ORDER BY r.item_id, o.last_day IS NULL DESC, o.last_day DESC, o.id DESC";

fn left_row(row: &rusqlite::Row<'_>, today: Date) -> rusqlite::Result<Left> {
    let location = |column| row.get::<_, Option<i64>>(column);
    let days: CourseDays = course_rules::days(row, 7)?;
    Ok(Left {
        item: ItemId(row.get(0)?),
        home: BranchId(row.get(1)?),
        own: (
            location(2)?.map(SublocationId),
            location(3)?.map(CollectionId),
        ),
        change: CourseChange {
            policy: None,
            location: location(4)?.map(SublocationId),
            collection: location(5)?.map(CollectionId),
        },
        offering: OfferingId(row.get(6)?),
        ended: days.last().filter(|last| *last < today),
        place: (row.get(9)?, row.get(10)?, row.get(11)?, row.get(12)?),
    })
}

/// Those that belong somewhere else on `today`, one line for each Item.
fn still_there(
    connection: &Connection,
    found: Vec<Left>,
    today: Date,
) -> rusqlite::Result<Vec<Left>> {
    let mut there: Vec<Left> = Vec::new();
    let mut last = None;
    for one in found {
        if last.replace(one.item) == Some(one.item) {
            continue;
        }
        let rules = course_rules::kept(connection, one.item)?;
        if goes_back(one.own, &one.change, &rules, today) {
            there.push(one);
        }
    }
    Ok(there)
}

/// The Items to put back, by where they stand (item 26b).
pub(super) fn to_put_back(
    connection: &Connection,
    today: Date,
    branch: Option<BranchId>,
    offset: usize,
) -> rusqlite::Result<BackPage> {
    let found = connection
        .prepare_cached(&format!(
            "{LEFT} AND (?2 IS NULL OR i.home_branch = ?2) {LATEST}"
        ))?
        .query_map(
            params![today.to_string(), branch.map(|branch| branch.0)],
            |row| left_row(row, today),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut there = still_there(connection, found, today)?;
    there.sort_by(|a, b| (&a.place, a.item).cmp(&(&b.place, b.item)));
    Ok(BackPage {
        total: there.len(),
        items: there
            .into_iter()
            .skip(offset)
            .take(ITEMS_PAGE_SIZE)
            .map(|one| shown(connection, &one, today))
            .collect::<rusqlite::Result<_>>()?,
    })
}

fn shown(connection: &Connection, one: &Left, today: Date) -> rusqlite::Result<ItemToPutBack> {
    let rules = course_rules::kept(connection, one.item)?;
    let next = rules
        .iter()
        .filter(|rule| rule.days.first() > today)
        .min_by_key(|rule| (rule.days.first(), rule.offering))
        .map(|rule| {
            Ok::<_, rusqlite::Error>((named(connection, rule.offering)?, rule.days.first()))
        })
        .transpose()?;
    let (barcode, title, call_number, on_loan) = connection
        .prepare_cached(
            "SELECT i.barcode, n.title, i.call_number,
                    EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
             FROM items i JOIN instances n ON n.id = i.instance_id WHERE i.id = ?1",
        )?
        .query_row([one.item.0], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
    Ok(ItemToPutBack {
        item: one.item,
        barcode,
        title,
        call_number,
        home: one.home,
        stands: (
            one.change.location.or(one.own.0),
            one.change.collection.or(one.own.1),
        ),
        goes: place_on(one.own, &rules, today),
        offering: one.offering,
        course: named(connection, one.offering)?,
        ended: one.ended,
        next,
        on_loan,
    })
}

/// The Item, when a course that ended left it where it does not belong on `today`.
fn left_at(connection: &Connection, item: ItemId, today: Date) -> rusqlite::Result<Option<Left>> {
    let found = connection
        .prepare_cached(&format!("{LEFT} AND r.item_id = ?2 {LATEST}"))?
        .query_map(params![today.to_string(), item.0], |row| {
            left_row(row, today)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(still_there(connection, found, today)?.pop())
}

/// Marks what every course that ended said about the Item: it is in the hands of who shelves
/// it.
fn mark(connection: &Connection, item: ItemId, today: Date) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "UPDATE course_item_rules SET put_back_on = ?2
         WHERE item_id = ?1 AND put_back_on IS NULL AND offering_id IN (
             SELECT id FROM course_offerings
             WHERE first_day <= ?2 AND (last_day < ?2 OR is_on = 0))",
        params![item.0, today.to_string()],
    )
}

pub(super) fn put_back(
    tx: &WriteTx<'_>,
    which: &WhichItem,
    today: Date,
) -> Result<CourseOutput, Failed> {
    let connection = tx.connection();
    let item = match which {
        WhichItem::Item(item) => Some(*item),
        WhichItem::Barcode(barcode) => connection
            .query_row_cached(
                "SELECT id FROM items WHERE barcode = ?1",
                [crate::policy::scanned_barcode(connection, barcode).map_err(storage)?],
                |row| row.get(0).map(ItemId),
            )
            .optional()
            .map_err(storage)?,
    };
    let Some(item) = item else {
        let barcode = match which {
            WhichItem::Barcode(barcode) => barcode.clone(),
            WhichItem::Item(item) => item.0.to_string(),
        };
        return Err(refused(CourseRefusal::UnknownBarcode(barcode)));
    };
    of_reach(tx, item)?;
    let Some(left) = left_at(connection, item, today).map_err(storage)? else {
        let item = label(connection, item).map_err(storage)?;
        return Err(refused(CourseRefusal::NowhereToGo(item)));
    };
    mark(connection, item, today).map_err(storage)?;
    let rules = course_rules::kept(connection, item).map_err(storage)?;
    Ok(CourseOutput::PutBack(
        item,
        place_on(left.own, &rules, today),
    ))
}

/// Makes the Items of an offering that holds again, or will, as if it had not ended (item
/// 26f).
pub(super) fn forget(connection: &Connection, offering: OfferingId) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "UPDATE course_item_rules SET put_back_on = NULL
         WHERE offering_id = ?1 AND put_back_on IS NOT NULL",
        [offering.0],
    )
}

/// What the courses say about where an Item read at the desk goes, which counts as put back
/// when its course ended (item 26d); `None` when no course moves it.
pub(crate) fn at_return(
    connection: &Connection,
    item: ItemId,
    today: Date,
) -> rusqlite::Result<Option<CourseReturn>> {
    let rules = course_rules::of_item(connection, item)?;
    let moves = |change: &CourseChange| change.location.is_some() || change.collection.is_some();
    let holding = rules
        .iter()
        .find(|rule| rule.days.hold_on(today) && moves(&rule.change));
    let (offering, last, went_back) = if let Some(rule) = holding {
        (rule.offering, rule.days.last(), false)
    } else {
        // A course switched off by hand is not among the rules above, so this is asked of
        // every Item some course has, and of no other.
        if !course_rules::moved_by_any(connection, item)? {
            return Ok(None);
        }
        let Some(left) = left_at(connection, item, today)? else {
            return Ok(None);
        };
        (left.offering, left.ended, true)
    };
    mark(connection, item, today)?;
    let own = connection.query_row_cached(
        "SELECT sublocation_id, collection_id FROM items WHERE id = ?1",
        [item.0],
        |row| {
            Ok((
                row.get::<_, Option<i64>>(0)?.map(SublocationId),
                row.get::<_, Option<i64>>(1)?.map(CollectionId),
            ))
        },
    )?;
    let (location, collection) = place_on(own, &rules, today);
    let name = |sql: &str, id: Option<i64>| {
        id.map(|id| connection.query_row_cached(sql, [id], |row| row.get(0)))
            .transpose()
    };
    Ok(Some(CourseReturn {
        course: named(connection, offering)?,
        last,
        location: name(
            "SELECT name FROM sublocations WHERE id = ?1",
            location.map(|location| location.0),
        )?,
        collection: name(
            "SELECT name FROM collections WHERE id = ?1",
            collection.map(|collection| collection.0),
        )?,
        went_back,
    }))
}

/// Writes a new offering of the same course with what `from` has (item 26e).
pub(super) fn copy(
    tx: &WriteTx<'_>,
    from: OfferingId,
    details: &OfferingDetails,
    (list, items): (bool, bool),
) -> Result<CourseOutput, Failed> {
    let connection = tx.connection();
    let old = offering(connection, from)?;
    let new = add_offering(connection, old.course, details)?;
    let mut copied = Copied::default();
    if list {
        let titles = connection
            .execute_cached(
                "INSERT INTO course_entries (offering_id, complementary, position, instance_id,
                                             work_id, title, had_record, staff_note, public_note)
                 SELECT ?2, complementary, position, instance_id, work_id, title, had_record,
                        staff_note, public_note
                 FROM course_entries WHERE offering_id = ?1 ORDER BY id",
                params![from.0, new.0],
            )
            .map_err(storage)?;
        copied.titles = u64::try_from(titles).unwrap_or(u64::MAX);
    }
    if items {
        take_items(tx, (from, new), &mut copied)?;
    }
    Ok(CourseOutput::Copied(old.course, new, copied))
}

fn take_items(
    tx: &WriteTx<'_>,
    (from, new): (OfferingId, OfferingId),
    copied: &mut Copied,
) -> Result<(), Failed> {
    let connection = tx.connection();
    let at = offering(connection, new)?;
    let aside = connection
        .prepare_cached(
            "SELECT r.item_id FROM course_item_rules r JOIN items i ON i.id = r.item_id
             WHERE r.offering_id = ?1 ORDER BY i.barcode, i.id",
        )
        .and_then(|mut query| {
            query
                .query_map([from.0], |row| row.get(0).map(ItemId))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(storage)?;
    for item in aside {
        let Some(change) = course_rules::change_of(connection, item, from).map_err(storage)? else {
            continue;
        };
        let rule = of_reach(tx, item).and_then(|()| fits(connection, &at, item, change));
        match rule {
            Ok(rule) => {
                course_rules::write(connection, item, &rule).map_err(storage)?;
                copied.items = copied.items.saturating_add(1);
            }
            // The rest of the period goes on without it, and the page names it.
            Err(CommandFailed::Rejected(_)) => {
                copied.left.push(label(connection, item).map_err(storage)?);
            }
            Err(failure) => return Err(failure),
        }
    }
    Ok(())
}
