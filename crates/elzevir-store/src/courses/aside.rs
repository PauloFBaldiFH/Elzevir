// SPDX-License-Identifier: GPL-3.0-or-later
//! Setting an Item aside for an offering, changing what the offering says about it, and
//! taking it out (docs/specs/circulation/course-reserves.md, items 15 to 17).

use elzevir_app::courses::{CourseConflict, CourseOutput, CourseRefusal, Offering};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::course_rule::{
    ChangedValue, CourseChange, CourseDays, CourseRule, CourseRuleRefusal, OfferingId, admit,
};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{Failed, days, named, offering, refused, storage};
use crate::cached::CachedStatements;
use crate::{WriteTx, course_rules, items_apart};

/// The Item as the refusals name it: by its barcode, or by its number.
pub(super) fn label(connection: &Connection, item: ItemId) -> rusqlite::Result<String> {
    connection
        .prepare_cached("SELECT coalesce(barcode, CAST(id AS TEXT)) FROM items WHERE id = ?1")?
        .query_row([item.0], |row| row.get(0))
        .optional()
        .map(Option::unwrap_or_default)
}

/// Refuses an Item of another branch, where the library keeps them apart.
pub(super) fn of_reach(tx: &WriteTx<'_>, item: ItemId) -> Result<(), Failed> {
    let reach = items_apart::kept_to(tx)?;
    if items_apart::outside(tx.connection(), &reach, item).map_err(storage)? {
        let item = label(tx.connection(), item).map_err(storage)?;
        return Err(refused(CourseRefusal::KeptApart(item)));
    }
    Ok(())
}

/// The name of what `change` says about `value`, and whether it is of the home branch of the
/// Item; `None` when it says nothing or names what is not there.
fn stated(
    connection: &Connection,
    item: ItemId,
    change: CourseChange,
    value: ChangedValue,
) -> rusqlite::Result<Option<(String, bool)>> {
    let (id, sql) = match value {
        ChangedValue::Policy => (
            change.policy.map(|policy| policy.0),
            "SELECT name, ?2 > 0 FROM circulation_policies WHERE id = ?1",
        ),
        ChangedValue::Location => (
            change.location.map(|location| location.0),
            "SELECT name, branch_id = (SELECT home_branch FROM items WHERE id = ?2)
             FROM sublocations WHERE id = ?1",
        ),
        ChangedValue::Collection => (
            change.collection.map(|collection| collection.0),
            "SELECT name, branch_id = (SELECT home_branch FROM items WHERE id = ?2)
             FROM collections WHERE id = ?1",
        ),
    };
    let Some(id) = id else {
        return Ok(None);
    };
    connection
        .prepare_cached(sql)?
        .query_row(params![id, item.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
}

/// Refuses a value that is not there, or a place that is not of the home branch.
fn exists(connection: &Connection, item: ItemId, change: CourseChange) -> Result<(), Failed> {
    for (value, says) in [
        (ChangedValue::Policy, change.policy.is_some()),
        (ChangedValue::Location, change.location.is_some()),
        (ChangedValue::Collection, change.collection.is_some()),
    ] {
        if !says {
            continue;
        }
        match stated(connection, item, change, value).map_err(storage)? {
            None => return Err(refused(CourseRefusal::UnknownValue(value))),
            Some((_, true)) => {}
            Some((_, false)) => {
                let home = connection
                    .prepare_cached(
                        "SELECT b.name FROM items i JOIN branches b ON b.id = i.home_branch
                         WHERE i.id = ?1",
                    )
                    .and_then(|mut query| query.query_row([item.0], |row| row.get(0)))
                    .map_err(storage)?;
                return Err(refused(CourseRefusal::OfAnotherBranch {
                    item: label(connection, item).map_err(storage)?,
                    value,
                    home,
                }));
            }
        }
    }
    Ok(())
}

/// Refuses `rule` beside the ones the Item has of other offerings that are switched on.
fn admitted(connection: &Connection, item: ItemId, rule: &CourseRule) -> Result<(), Failed> {
    let mut others = course_rules::kept(connection, item).map_err(storage)?;
    others.retain(|other| other.offering != rule.offering);
    match admit(rule, &others) {
        Ok(()) => Ok(()),
        Err(CourseRuleRefusal::ChangesNothing) => Err(refused(CourseRefusal::ChangesNothing)),
        Err(CourseRuleRefusal::AlreadyInOffering) => {
            let item = label(connection, item).map_err(storage)?;
            Err(refused(CourseRefusal::AlreadyAside(item)))
        }
        Err(CourseRuleRefusal::Disagrees { with, days, value }) => {
            let change = others
                .iter()
                .find(|other| other.offering == with)
                .map(|other| other.change)
                .unwrap_or_default();
            let conflict = || {
                Ok(CourseConflict {
                    item: label(connection, item)?,
                    with,
                    course: named(connection, with)?,
                    days,
                    value,
                    says: stated(connection, item, change, value)?
                        .map(|(name, _)| name)
                        .unwrap_or_default(),
                })
            };
            let conflict = conflict().map_err(storage)?;
            Err(refused(CourseRefusal::Disagrees(Box::new(conflict))))
        }
    }
}

/// Refuses the days `days` of an offering when one of its Items would then disagree with
/// another course (item 17).
pub(super) fn none_disagrees(
    connection: &Connection,
    offering: OfferingId,
    days: CourseDays,
) -> Result<(), Failed> {
    // Only an Item with rules of two offerings may disagree.
    let items = connection
        .prepare_cached(
            "SELECT r.item_id FROM course_item_rules r
             WHERE r.offering_id = ?1 AND EXISTS (
                 SELECT 1 FROM course_item_rules o
                 WHERE o.item_id = r.item_id AND o.offering_id <> ?1)
             ORDER BY r.item_id",
        )
        .and_then(|mut query| {
            query
                .query_map([offering.0], |row| row.get(0).map(ItemId))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(storage)?;
    for item in items {
        let Some(change) = course_rules::change_of(connection, item, offering).map_err(storage)?
        else {
            continue;
        };
        let rule = CourseRule {
            offering,
            days,
            change,
        };
        admitted(connection, item, &rule)?;
    }
    Ok(())
}

/// Whether what the offering says about the Item may be written.
pub(super) fn fits(
    connection: &Connection,
    at: &Offering,
    item: ItemId,
    change: CourseChange,
) -> Result<CourseRule, Failed> {
    exists(connection, item, change)?;
    let rule = CourseRule {
        offering: at.id,
        days: days(&at.details)?,
        change,
    };
    // Switched off by hand, it holds nothing until it is switched on, which asks again.
    if at.details.is_on {
        admitted(connection, item, &rule)?;
    }
    Ok(rule)
}

/// Koha: `C4::CourseReserves::ModCourseItem`, `ModCourseReserve`.
pub(super) fn set_aside(
    tx: &WriteTx<'_>,
    id: OfferingId,
    barcode: &str,
    change: CourseChange,
) -> Result<CourseOutput, Failed> {
    let connection = tx.connection();
    let at = offering(connection, id)?;
    let read = crate::policy::scanned_barcode(connection, barcode).map_err(storage)?;
    let found = connection
        .prepare_cached("SELECT id FROM items WHERE barcode = ?1")
        .and_then(|mut query| {
            query
                .query_row([read], |row| row.get(0).map(ItemId))
                .optional()
        })
        .map_err(storage)?;
    let Some(item) = found else {
        return Err(refused(CourseRefusal::UnknownBarcode(barcode.to_owned())));
    };
    of_reach(tx, item)?;
    if course_rules::change_of(connection, item, id)
        .map_err(storage)?
        .is_some()
    {
        return Err(refused(CourseRefusal::AlreadyAside(barcode.to_owned())));
    }
    let rule = fits(connection, &at, item, change)?;
    course_rules::write(connection, item, &rule).map_err(storage)?;
    Ok(CourseOutput::Item(at.course, id, item))
}

/// The Item, aside for the offering.
fn aside_at(tx: &WriteTx<'_>, (id, item): (OfferingId, ItemId)) -> Result<Offering, Failed> {
    let connection = tx.connection();
    let at = offering(connection, id)?;
    if course_rules::change_of(connection, item, id)
        .map_err(storage)?
        .is_none()
    {
        return Err(refused(CourseRefusal::NotAside));
    }
    of_reach(tx, item)?;
    Ok(at)
}

pub(super) fn change_rule(
    tx: &WriteTx<'_>,
    at: (OfferingId, ItemId),
    change: CourseChange,
) -> Result<CourseOutput, Failed> {
    let (offering, connection) = (aside_at(tx, at)?, tx.connection());
    let rule = fits(connection, &offering, at.1, change)?;
    remove(connection, at).map_err(storage)?;
    course_rules::write(connection, at.1, &rule).map_err(storage)?;
    Ok(CourseOutput::Item(offering.course, at.0, at.1))
}

/// Koha: `C4::CourseReserves::DelCourseReserve`, whose Item goes back to what it was.
pub(super) fn take_out(tx: &WriteTx<'_>, at: (OfferingId, ItemId)) -> Result<CourseOutput, Failed> {
    let offering = aside_at(tx, at)?;
    remove(tx.connection(), at).map_err(storage)?;
    Ok(CourseOutput::Item(offering.course, at.0, at.1))
}

fn remove(
    connection: &Connection,
    (offering, item): (OfferingId, ItemId),
) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "DELETE FROM course_item_rules WHERE item_id = ?1 AND offering_id = ?2",
        params![item.0, offering.0],
    )
}
