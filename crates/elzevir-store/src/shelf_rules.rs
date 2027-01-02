// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item is kept once it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2b).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::desk_statuses::DeskMoment;
use elzevir_app::koha_migration::{KohaItemTaken, KohaPlaceGiven, KohaPlaceHad, KohaShelfRule};
use elzevir_app::shelf_rules::{
    PlaceGiven, PlaceHad, ShelfMove, ShelfRule, ShelfRuleChange, ShelfRuleRefusal, checked,
};
use elzevir_app::undo_checkout::Stood;
use elzevir_domain::catalog::{BranchId, ItemId, SublocationId};
use elzevir_domain::course_rule::CourseDays;
use elzevir_domain::shelf_rule::{Standing, after_the_desk};
use rusqlite::{Connection, OptionalExtension, params};

use crate::places::{Coded, SUBLOCATIONS, place};
use crate::{CommandFailed, StoreError};

/// The Items a rule is about, as stored: `reads` and `from_sublocation`.
const fn had(from: PlaceHad) -> (i64, Option<i64>) {
    match from {
        PlaceHad::Any => (0, None),
        PlaceHad::Nowhere => (1, None),
        PlaceHad::At(place) => (2, Some(place.0)),
    }
}

/// Where a rule sends them, as stored: `gives` and `to_sublocation`.
const fn given(to: PlaceGiven) -> (i64, Option<i64>) {
    match to {
        PlaceGiven::Nowhere => (0, None),
        PlaceGiven::Own => (1, None),
        PlaceGiven::At(place) => (2, Some(place.0)),
        PlaceGiven::Passing(place) => (3, Some(place.0)),
    }
}

/// Every rule, by branch name and moment, the check-in first; in each, the rule for every
/// Item, then the one for those without a location, then by location name.
pub(crate) fn read(connection: &Connection) -> rusqlite::Result<Vec<ShelfRule>> {
    connection
        .prepare_cached(
            "SELECT r.at_check_in, r.branch_id, r.reads, r.from_sublocation, r.gives,
                    r.to_sublocation
             FROM shelf_rules r
             JOIN branches b ON b.id = r.branch_id
             LEFT JOIN sublocations s ON s.id = r.from_sublocation
             ORDER BY b.name COLLATE NAMES, r.branch_id, r.at_check_in DESC, r.reads, s.name COLLATE NAMES",
        )?
        .query_map([], |row| {
            let from = row.get::<_, Option<i64>>(3)?.map(SublocationId);
            let to = row.get::<_, Option<i64>>(5)?.map(SublocationId);
            Ok(ShelfRule {
                moment: if row.get(0)? {
                    DeskMoment::CheckIn
                } else {
                    DeskMoment::CheckOut
                },
                branch: BranchId(row.get(1)?),
                from: match (row.get(2)?, from) {
                    (0, _) => PlaceHad::Any,
                    (_, Some(place)) => PlaceHad::At(place),
                    (_, None) => PlaceHad::Nowhere,
                },
                to: match (row.get(4)?, to) {
                    (3, Some(place)) => PlaceGiven::Passing(place),
                    (_, Some(place)) => PlaceGiven::At(place),
                    (1, None) => PlaceGiven::Own,
                    (_, None) => PlaceGiven::Nowhere,
                },
            })
        })?
        .collect()
}

/// Where the Item stands, with its home branch.
fn standing(connection: &Connection, item: i64) -> rusqlite::Result<(BranchId, Standing)> {
    connection
        .prepare_cached(
            "SELECT i.home_branch, i.sublocation_id, p.item_id IS NOT NULL, p.own_sublocation
             FROM items i
             LEFT JOIN items_in_passing p
                    ON p.item_id = i.id AND p.at_sublocation = i.sublocation_id
             WHERE i.id = ?1",
        )?
        .query_row([item], |row| {
            let at = row.get::<_, Option<i64>>(1)?.map(SublocationId);
            let own = row.get::<_, Option<i64>>(3)?.map(SublocationId);
            let standing = match at {
                Some(at) if row.get(2)? => Standing::Passing { at, own },
                _ => Standing::Own(at),
            };
            Ok((BranchId(row.get(0)?), standing))
        })
}

/// The status of the Item and where it stands, for a checkout to be undone
/// (docs/specs/circulation/checkout.md, item 40).
pub(crate) fn stood(connection: &Connection, item: i64) -> rusqlite::Result<Stood> {
    let not_for_loan = connection
        .prepare_cached("SELECT not_for_loan FROM items WHERE id = ?1")?
        .query_row([item], |row| row.get(0))?;
    let (at, passing, own) = match standing(connection, item)?.1 {
        Standing::Own(at) => (at, false, None),
        Standing::Passing { at, own } => (Some(at), true, own),
    };
    Ok(Stood {
        not_for_loan,
        at,
        passing,
        own,
    })
}

/// Gives the Item the status and the location it `stood` with before the checkout.
pub(crate) fn stand_again(
    connection: &Connection,
    item: i64,
    before: Stood,
) -> rusqlite::Result<()> {
    if stood(connection, item)? == before {
        return Ok(());
    }
    note_passing(
        connection,
        item,
        match before.at {
            Some(at) if before.passing => Standing::Passing {
                at,
                own: before.own,
            },
            at => Standing::Own(at),
        },
    )?;
    connection.execute(
        "UPDATE items SET not_for_loan = ?2, sublocation_id = ?3, row_version = row_version + 1
         WHERE id = ?1",
        params![item, before.not_for_loan, before.at.map(|place| place.0)],
    )?;
    index_again(connection, item)
}

/// The search filters by location: the record of the Item is indexed again.
fn index_again(connection: &Connection, item: i64) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "INSERT OR IGNORE INTO availability_changes (instance_id)
             SELECT instance_id FROM items WHERE id = ?1",
        )?
        .execute([item])?;
    Ok(())
}

/// Notes that the Item is only passing through `at`, or that it is not any more.
pub(crate) fn note_passing(
    connection: &Connection,
    item: i64,
    standing: Standing,
) -> rusqlite::Result<()> {
    if let Standing::Passing { at, own } = standing {
        connection
            .prepare_cached(
                "INSERT OR REPLACE INTO items_in_passing
                     (item_id, at_sublocation, own_sublocation)
                 VALUES (?1, ?2, ?3)",
            )?
            .execute(params![item, at.0, own.map(|own| own.0)])?;
    } else {
        connection
            .prepare_cached("DELETE FROM items_in_passing WHERE item_id = ?1")?
            .execute([item])?;
    }
    Ok(())
}

/// Moves `item` as the rules say for `moment`, and says from where to where.
pub(crate) fn pass(
    connection: &Connection,
    moment: DeskMoment,
    item: i64,
) -> rusqlite::Result<Option<ShelfMove>> {
    let (branch, before) = standing(connection, item)?;
    let rules = read(connection)?;
    let after = after_the_desk(&rules, moment, branch, before);
    if after == before {
        return Ok(None);
    }
    note_passing(connection, item, after)?;
    if after.at() == before.at() {
        return Ok(None);
    }
    connection
        .prepare_cached(
            "UPDATE items SET sublocation_id = ?2, row_version = row_version + 1 WHERE id = ?1",
        )?
        .execute(params![item, after.at().map(|place| place.0)])?;
    index_again(connection, item)?;
    Ok(Some(ShelfMove {
        from: before.at(),
        to: after.at(),
    }))
}

/// Takes the rule for these Items out.
fn remove(
    connection: &Connection,
    (moment, branch, from): (DeskMoment, BranchId, PlaceHad),
) -> rusqlite::Result<()> {
    let (reads, place) = had(from);
    connection.execute(
        "DELETE FROM shelf_rules
         WHERE at_check_in = ?1 AND branch_id = ?2 AND reads = ?3 AND from_sublocation IS ?4",
        params![moment == DeskMoment::CheckIn, branch.0, reads, place],
    )?;
    Ok(())
}

/// Writes `rule` in the place of the one for the same Items.
pub(crate) fn write(connection: &Connection, rule: &ShelfRule) -> rusqlite::Result<()> {
    remove(connection, (rule.moment, rule.branch, rule.from))?;
    let ((reads, from), (gives, to)) = (had(rule.from), given(rule.to));
    connection.execute(
        "INSERT INTO shelf_rules
             (at_check_in, branch_id, reads, from_sublocation, gives, to_sublocation)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            rule.moment == DeskMoment::CheckIn,
            rule.branch.0,
            reads,
            from,
            gives,
            to
        ],
    )?;
    Ok(())
}

/// Whether the branch exists and both locations of the rule are its own.
fn of_its_branch(connection: &Connection, rule: &ShelfRule) -> rusqlite::Result<bool> {
    let branch = connection
        .query_row(
            "SELECT 1 FROM branches WHERE id = ?1",
            [rule.branch.0],
            |_| Ok(()),
        )
        .optional()?;
    let places = [had(rule.from).1, given(rule.to).1];
    for place in places.into_iter().flatten() {
        let own: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM sublocations WHERE id = ?1 AND branch_id = ?2)",
            [place, rule.branch.0],
            |row| row.get(0),
        )?;
        if !own {
            return Ok(false);
        }
    }
    Ok(branch.is_some())
}

/// Applies `circ.change_shelf_rule`.
pub(crate) fn change(
    connection: &Connection,
    change: &ShelfRuleChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refused = |refusal: ShelfRuleRefusal| {
        CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::ShelfRule(
            refusal,
        )))
    };
    match change {
        ShelfRuleChange::Set(rule) => {
            checked(rule).map_err(refused)?;
            if !of_its_branch(connection, rule).map_err(StoreError::from)? {
                return Err(refused(ShelfRuleRefusal::OtherBranch));
            }
            write(connection, rule).map_err(StoreError::from)?;
        }
        ShelfRuleChange::Remove {
            moment,
            branch,
            from,
        } => remove(connection, (*moment, *branch, *from)).map_err(StoreError::from)?,
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::ShelfRuleChanged,
    ))
}

/// The location of `branch` that `code` stands for in Koha, made when the branch has none:
/// in Koha a location belongs to every branch.
fn coded(connection: &Connection, branch: i64, code: &str) -> Result<SublocationId, StoreError> {
    place(connection, &SUBLOCATIONS, branch, code, None).map(SublocationId)
}

/// Writes a rule of Koha in every branch of Koha, or in the ones that have the location it
/// reads, and says in how many.
pub(crate) fn write_koha(
    connection: &Connection,
    rule: &KohaShelfRule,
) -> Result<usize, StoreError> {
    let branches: Vec<i64> = match &rule.from {
        KohaPlaceHad::At(code) => connection
            .prepare(
                "SELECT DISTINCT p.branch_id FROM sublocations p
                 JOIN koha_codes k ON k.kind = ?1 AND k.local_id = p.id
                 WHERE k.code = ?2 ORDER BY p.branch_id",
            )?
            .query_map(params![Coded::Sublocation as i64, code], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?,
        KohaPlaceHad::Any | KohaPlaceHad::Nowhere => connection
            .prepare("SELECT local_id FROM koha_codes WHERE kind = ?1 ORDER BY local_id")?
            .query_map([Coded::Branch as i64], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?,
    };
    for branch in &branches {
        let from = match &rule.from {
            KohaPlaceHad::Any => PlaceHad::Any,
            KohaPlaceHad::Nowhere => PlaceHad::Nowhere,
            KohaPlaceHad::At(code) => PlaceHad::At(coded(connection, *branch, code)?),
        };
        let to = match &rule.to {
            KohaPlaceGiven::Nowhere => PlaceGiven::Nowhere,
            KohaPlaceGiven::Own => PlaceGiven::Own,
            KohaPlaceGiven::At(code) => PlaceGiven::At(coded(connection, *branch, code)?),
            KohaPlaceGiven::Passing(code) => PlaceGiven::Passing(coded(connection, *branch, code)?),
        };
        let rule = ShelfRule {
            moment: rule.moment,
            branch: BranchId(*branch),
            from,
            to,
        };
        write(connection, &rule)?;
    }
    Ok(branches.len())
}

/// Notes that the Item only passes through the location it is in, and which is its own in
/// Koha. Says whether it did: an Item that has no location any more passes through none.
pub(crate) fn pass_through(
    connection: &Connection,
    item: i64,
    own: Option<&str>,
) -> Result<usize, StoreError> {
    let (branch, now) = standing(connection, item)?;
    let Some(at) = now.at() else {
        return Ok(0);
    };
    let own = own
        .map(|code| coded(connection, branch.0, code))
        .transpose()?;
    note_passing(connection, item, Standing::Passing { at, own })?;
    Ok(1)
}

/// The reason of a temporary place that came from Koha, which keeps none.
const IN_KOHA: &str = "Koha";

/// Gives the Item its own location back, with the one it was in as a temporary place without
/// a last day, which the library then ends (docs/specs/catalog/temporary-places.md, section
/// 4). Run again, it changes nothing.
pub(crate) fn taken_in_koha(
    connection: &Connection,
    item: i64,
    taken: &KohaItemTaken,
) -> Result<usize, StoreError> {
    let id = ItemId(item);
    let days = CourseDays::new(taken.since, None);
    let (Some(days), true) = (
        days,
        crate::temporary_places::kept(connection, id)?.is_empty(),
    ) else {
        return Ok(0);
    };
    let (branch, now) = standing(connection, item)?;
    let Some(at) = now.at() else {
        return Ok(0);
    };
    let own = coded(connection, branch.0, &taken.own)?;
    if own == at {
        return Ok(0);
    }
    connection
        .prepare_cached("UPDATE items SET sublocation_id = ?2 WHERE id = ?1")?
        .execute(params![item, own.0])?;
    crate::temporary_places::write(connection, id, at, IN_KOHA, days)?;
    Ok(1)
}
