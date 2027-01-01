// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds that ask for one volume of a title (docs/specs/circulation/volume-holds.md).

use elzevir_domain::catalog::{InstanceId, ItemId, PolicyId};
use elzevir_domain::hold::{HoldId, HoldRequestFacts, ShelvedItem, hold_choices};
use elzevir_domain::hold_volume::{HoldVolume, volumes_of};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationPolicy, HoldPlacer};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

/// SQL that says whether the Item `i` is of what the hold `h` asks for, as far as volumes go:
/// the hold asks for none, or for that of the Item, or for one that no Item of the title has any
/// more (items 9 and 11).
///
/// Koha: `C4::Reserves::_Findgroupreserve` (`item_group_id`); a group deleted leaves a hold on
/// the title.
macro_rules! of_volume {
    () => {
        "(h.volume IS NULL
          OR EXISTS (SELECT 1 FROM item_volumes v
                     WHERE v.item_id = i.id AND v.key = lower(replace(h.volume, ' ', '')))
          OR NOT EXISTS (SELECT 1 FROM item_volumes v
                         WHERE v.instance_id = h.instance_id
                           AND v.key = lower(replace(h.volume, ' ', ''))))"
    };
}
pub(crate) use of_volume;

/// Adds the volume of a hold and of an ended one (migration 513), when not there yet.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    for table in ["holds", "ended_holds"] {
        let there = connection
            .prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name = 'volume'")?
            .exists([table])?;
        if !there {
            connection.execute_batch(match table {
                "holds" => "ALTER TABLE holds ADD COLUMN volume TEXT;",
                _ => "ALTER TABLE ended_holds ADD COLUMN volume TEXT;",
            })?;
        }
    }
    Ok(())
}

/// The volume the Item says it is.
pub(crate) fn of_item(connection: &Connection, item: ItemId) -> rusqlite::Result<Option<String>> {
    connection
        .prepare_cached("SELECT volume FROM item_volumes WHERE item_id = ?1")?
        .query_row([item.0], |row| row.get(0))
        .optional()
}

/// Leaves of `items`, which are of one title, those of the volume of `asked` when it says one.
pub(crate) fn only_of(
    connection: &Connection,
    items: &mut Vec<ShelvedItem>,
    volume: &str,
) -> rusqlite::Result<()> {
    let mut same = connection.prepare_cached(
        "SELECT 1 FROM item_volumes
         WHERE item_id = ?1 AND key = lower(replace(?2, ' ', ''))",
    )?;
    let mut kept = Vec::with_capacity(items.len());
    for shelved in items.drain(..) {
        if same.exists(params![shelved.item.id.0, volume])? {
            kept.push(shelved);
        }
    }
    *items = kept;
    Ok(())
}

/// Leaves of `items` those that are of what the hold asks for.
pub(crate) fn keep_answering(
    connection: &Connection,
    hold: HoldId,
    items: &mut Vec<ShelvedItem>,
) -> rusqlite::Result<()> {
    let mut kept = Vec::with_capacity(items.len());
    for shelved in items.drain(..) {
        if answers(connection, hold, shelved.item.id)? {
            kept.push(shelved);
        }
    }
    *items = kept;
    Ok(())
}

/// Whether some hold in a queue asks for a volume, so that most libraries read no more.
fn any(connection: &Connection) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM holds WHERE volume IS NOT NULL AND found IS NULL")?
        .exists([])
}

/// Whether anything keeps an Item from a hold besides the rules: see [`kept_from`].
pub(crate) fn may_keep(connection: &Connection) -> rusqlite::Result<bool> {
    Ok(any(connection)? || crate::bookings::any(connection)?)
}

/// Whether the Item is of what the hold asks for, as far as volumes go. A hold that is no more
/// asks for nothing.
pub(crate) fn answers(
    connection: &Connection,
    hold: HoldId,
    item: ItemId,
) -> rusqlite::Result<bool> {
    let answers: Option<bool> = connection
        .prepare_cached(concat!(
            "SELECT ",
            of_volume!(),
            " FROM holds h JOIN items i ON i.id = ?2 WHERE h.id = ?1"
        ))?
        .query_row(params![hold.0, item.0], |row| row.get(0))
        .optional()?;
    Ok(answers.unwrap_or(true))
}

/// Whether the Item answers the hold in no case, though it is of its title: it is of another
/// volume, or a booking keeps it (docs/specs/circulation/bookings.md, item 16).
pub(crate) fn kept_from(
    connection: &Connection,
    hold: HoldId,
    (item, policy): (ItemId, PolicyId),
    when: (Date, &CirculationPolicy),
) -> rusqlite::Result<bool> {
    if !answers(connection, hold, item)? {
        return Ok(true);
    }
    Ok(crate::bookings::any(connection)?
        && crate::holds::kept_for_booking(connection, hold, (item, policy), when)?)
}

/// The holds that asked for the volume `before`, which the Item had, follow its new name when
/// no other Item of the title has the old one (item 12).
///
/// Koha: `Koha::Biblio::ItemGroup::store`, whose holds point at the group and not at its name.
pub(crate) fn renamed(
    connection: &Connection,
    item: ItemId,
    before: Option<&str>,
) -> rusqlite::Result<()> {
    let (Some(before), Some(now)) = (before, of_item(connection, item)?) else {
        return Ok(());
    };
    connection
        .prepare_cached(
            "UPDATE holds SET volume = ?3
             WHERE instance_id = (SELECT instance_id FROM items WHERE id = ?1)
               AND lower(replace(volume, ' ', '')) = lower(replace(?2, ' ', ''))
               AND NOT EXISTS (SELECT 1 FROM item_volumes v
                               WHERE v.instance_id = holds.instance_id
                                 AND v.key = lower(replace(?2, ' ', '')))",
        )?
        .execute(params![item.0, before, now])
        .map(drop)
}

/// The volumes of the title a hold may ask for, those the patron may hold when one is given
/// (items 2, 4 and 5).
pub(crate) fn offered(
    connection: &Connection,
    instance: InstanceId,
    patron: Option<(PatronId, Date)>,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Vec<HoldVolume>> {
    if !policy.hold_by_volume().value {
        return Ok(Vec::new());
    }
    let items = connection
        .prepare_cached(
            "SELECT i.id, i.barcode, v.volume
             FROM items i LEFT JOIN item_volumes v ON v.item_id = i.id
             WHERE i.instance_id = ?1 ORDER BY i.id",
        )?
        .query_map([instance.0], |row| {
            Ok((ItemId(row.get(0)?), row.get(1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut volumes = volumes_of(&items);
    let Some((patron, today)) = patron else {
        return Ok(volumes);
    };
    if volumes.is_empty() {
        return Ok(volumes);
    }
    let holdable = |facts: &HoldRequestFacts<'_>, volume: &HoldVolume| {
        let of_volume: Vec<ShelvedItem> = facts
            .items
            .iter()
            .filter(|shelved| {
                items.iter().any(|(item, _, said)| {
                    *item == shelved.item.id
                        && said.as_deref().is_some_and(|said| {
                            elzevir_domain::hold_volume::same_volume(said, &volume.volume)
                        })
                })
            })
            .copied()
            .collect();
        let facts = HoldRequestFacts {
            items: &of_volume,
            ..*facts
        };
        hold_choices(&facts).any_item
    };
    let who = (patron, HoldPlacer::Patron);
    let kept = crate::holds::with_facts(connection, who, instance, (today, policy), |facts| {
        volumes.retain(|volume| holdable(facts, volume));
    })?;
    Ok(match kept {
        Some(()) => volumes,
        None => Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 12: the last Item with the old name takes the holds of the volume along.
    #[test]
    fn the_holds_follow_the_new_name_of_the_volume() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, instance_id);
             CREATE TABLE item_issues (item_id INTEGER PRIMARY KEY, enumeration, chronology,
                                       statement);
             CREATE TABLE holds (id INTEGER PRIMARY KEY, instance_id, volume);
             INSERT INTO items VALUES (1, 7), (2, 7), (3, 8);
             INSERT INTO item_issues (item_id, statement)
                 VALUES (1, 'v. 1'), (2, 'V.1'), (3, 'v. 1');
             INSERT INTO holds VALUES (1, 7, 'v. 1'), (2, 7, NULL), (3, 7, 'v. 2'), (4, 8, 'v. 1');",
        )
        .unwrap();
        c.execute_batch(include_str!("volume_holds.sql")).unwrap();
        let rename = |item: i64| {
            c.execute(
                "UPDATE item_issues SET statement = 'Tomo I' WHERE item_id = ?1",
                [item],
            )
            .unwrap();
            renamed(&c, ItemId(item), Some("v. 1")).unwrap();
            c.query_row(
                "SELECT group_concat(coalesce(volume, '-'), ', ' ORDER BY id) FROM holds",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap()
        };
        assert_eq!(rename(1), "v. 1, -, v. 2, v. 1");
        assert_eq!(rename(2), "Tomo I, -, v. 2, v. 1");
    }
}
