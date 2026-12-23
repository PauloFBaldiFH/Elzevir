// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull read from SQLite (docs/specs/circulation/holds-to-pull.md).
//! It reads the holds and the Items and writes nothing.

use elzevir_app::holds_to_pull::{PullFilter, PullListHold, PullListItem, PullListRow};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::hold::{HoldId, QueueState};
use elzevir_domain::holds_to_pull::{PullEntry, PullHold, PullItem, Shelf, holds_to_pull};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use rusqlite::Connection;

use crate::circulation_rules::read_rules;
use crate::holds::date;

/// The holds not yet set aside; the set-aside ones neither count nor add patrons.
fn queued_holds(connection: &Connection) -> rusqlite::Result<Vec<PullHold>> {
    let mut statement = connection.prepare_cached(
        // A hold for a later day enters the list on that day, as Koha's `reservedate`.
        "SELECT id, instance_id, patron_id, item_id, coalesce(starts_on, placed_on), priority,
                suspended
         FROM holds WHERE found IS NULL",
    )?;
    statement
        .query_map([], |row| {
            let placed_on: String = row.get(4)?;
            Ok(PullHold {
                id: HoldId(row.get(0)?),
                instance: InstanceId(row.get(1)?),
                patron: PatronId(row.get(2)?),
                item: row.get::<_, Option<i64>>(3)?.map(ItemId),
                placed_on: date(&placed_on, 4)?,
                priority: row.get(5)?,
                state: if row.get(6)? {
                    QueueState::Suspended
                } else {
                    QueueState::Queued
                },
            })
        })?
        .collect()
}

/// The Items of the Instances with holds in the queue, with where each stands.
///
/// Koha: `get_items_that_can_fill` (`onloan`, `itemlost`, `withdrawn`, `notforloan`,
/// `damaged` with `AllowHoldsOnDamagedItems` off,
/// current transfers, waiting holds).
fn items_of_held_instances(
    connection: &Connection,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Vec<PullItem>> {
    let mut statement = connection.prepare_cached(
        "SELECT i.id, i.instance_id, i.holding_branch, i.policy_id,
                CASE
                    WHEN EXISTS (SELECT 1 FROM loans l WHERE l.item_id = i.id) THEN 1
                    WHEN i.lost <> 0 OR i.withdrawn <> 0 OR i.not_for_loan <> 0
                         OR (i.damaged <> 0 AND NOT ?1) THEN 2
                    WHEN EXISTS (SELECT 1 FROM transfers t
                                 WHERE t.item_id = i.id AND t.arrived_at IS NULL) THEN 3
                    WHEN EXISTS (SELECT 1 FROM holds w
                                 WHERE w.item_id = i.id AND w.found = 'W') THEN 4
                    ELSE 0
                END
         FROM items i
         WHERE i.instance_id IN (SELECT instance_id FROM holds WHERE found IS NULL)",
    )?;
    statement
        .query_map([policy.holds_on_damaged_items().value], |row| {
            let shelf = match row.get::<_, i64>(4)? {
                0 => Shelf::OnShelf,
                1 => Shelf::OnLoan,
                2 => Shelf::OutOfCirculation,
                3 => Shelf::InTransfer,
                _ => Shelf::WaitingForHold,
            };
            Ok(PullItem {
                id: ItemId(row.get(0)?),
                instance: InstanceId(row.get(1)?),
                branch: BranchId(row.get(2)?),
                policy: PolicyId(row.get(3)?),
                shelf,
            })
        })?
        .collect()
}

/// What the person at the shelf reads of an Item.
fn shelf_item(connection: &Connection, item: ItemId) -> rusqlite::Result<PullListItem> {
    connection.query_row(
        "SELECT coalesce(i.barcode, ''), b.name, l.name, c.name, i.call_number, i.copy_number
         FROM items i
         JOIN branches b ON b.id = i.holding_branch
         LEFT JOIN sublocations l ON l.id = i.sublocation_id
         LEFT JOIN collections c ON c.id = i.collection_id
         WHERE i.id = ?1",
        [item.0],
        |row| {
            Ok(PullListItem {
                barcode: row.get(0)?,
                branch: row.get(1)?,
                location: row.get(2)?,
                collection: row.get(3)?,
                call_number: row.get(4)?,
                copy_number: row.get(5)?,
            })
        },
    )
}

/// The first hold of a row, with its patron.
fn first_hold(connection: &Connection, hold: HoldId) -> rusqlite::Result<PullListHold> {
    connection.query_row(
        "SELECT h.patron_id, p.surname, coalesce(p.preferred_name, p.first_name), coalesce(h.starts_on, h.placed_on),
                b.name, i.barcode, h.note
         FROM holds h
         JOIN patrons p ON p.id = h.patron_id
         JOIN branches b ON b.id = h.pickup_id
         LEFT JOIN items i ON i.id = h.item_id
         WHERE h.id = ?1",
        [hold.0],
        |row| {
            let placed_on: String = row.get(3)?;
            Ok(PullListHold {
                patron: PatronId(row.get(0)?),
                surname: row.get(1)?,
                first_name: row.get(2)?,
                placed_on: date(&placed_on, 3)?,
                pickup: row.get(4)?,
                only_item: row.get(5)?,
                note: row.get(6)?,
            })
        },
    )
}

/// The order of the shelves: branch, location, call number, then barcode.
fn shelf_key(item: &PullListItem) -> (String, String, String, String) {
    let lower = |text: Option<&String>| text.map(|text| text.to_lowercase()).unwrap_or_default();
    (
        item.branch.to_lowercase(),
        lower(item.location.as_ref()),
        lower(item.call_number.as_ref()),
        item.barcode.clone(),
    )
}

/// A row of the list with what the page shows.
fn row(connection: &Connection, entry: &PullEntry) -> rusqlite::Result<PullListRow> {
    let (title, author, edition, date) = connection.query_row(
        "SELECT n.title,
                (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 WHERE c.work_id = n.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
                n.edition, n.date
         FROM instances n WHERE n.id = ?1",
        [entry.instance.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let mut items = entry
        .items
        .iter()
        .map(|item| shelf_item(connection, *item))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    items.sort_by_key(shelf_key);
    Ok(PullListRow {
        instance: entry.instance,
        title,
        author,
        edition,
        date,
        to_pull: entry.to_pull,
        patrons: entry.patrons,
        first_hold: first_hold(connection, entry.first_hold)?,
        items,
    })
}

/// How many rows [`pull_list`] has for `filter`: the same entries, without reading what
/// each row shows.
pub(crate) fn pull_count(
    connection: &Connection,
    filter: PullFilter,
    policy: &CirculationPolicy,
) -> rusqlite::Result<usize> {
    let rules = read_rules(connection)?;
    let holds = queued_holds(connection)?;
    let items = items_of_held_instances(connection, policy)?;
    Ok(holds_to_pull(&holds, &items, &rules, filter).len())
}

/// The list of holds to pull, in shelf order of each row's first Item, then by title.
pub(crate) fn pull_list(
    connection: &Connection,
    filter: PullFilter,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Vec<PullListRow>> {
    let rules = read_rules(connection)?;
    let holds = queued_holds(connection)?;
    let items = items_of_held_instances(connection, policy)?;
    let mut rows = holds_to_pull(&holds, &items, &rules, filter)
        .into_iter()
        .map(|entry| row(connection, &entry))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.sort_by_cached_key(|row| {
        (
            row.items.first().map(shelf_key),
            row.title.to_lowercase(),
            row.instance,
        )
    });
    Ok(rows)
}

impl crate::ElzevirStore {
    /// Koha's `biblionumber` of an Instance and `borrowernumber` of a patron, as the switch
    /// kept them; none when they did not come from Koha
    /// (docs/specs/circulation/holds-to-pull.md, section 4).
    ///
    /// # Errors
    /// The database could not be read.
    pub fn koha_pull_keys(
        &self,
        instance: InstanceId,
        patron: PatronId,
    ) -> Result<(Option<String>, Option<String>), crate::StoreError> {
        use rusqlite::OptionalExtension;
        self.readers().read(|connection| {
            let biblionumber = connection
                .query_row(
                    "SELECT external_id FROM import_identities
                     WHERE instance_id = ?1 AND system = 'koha.biblionumber'
                     ORDER BY external_id LIMIT 1",
                    [instance.0],
                    |row| row.get(0),
                )
                .optional()?;
            let borrowernumber = connection
                .query_row(
                    "SELECT koha_key FROM koha_keys WHERE kind = ?1 AND local_id = ?2",
                    rusqlite::params![crate::koha_migration::Keyed::Patron as i64, patron.0],
                    |row| row.get(0),
                )
                .optional()?;
            Ok((biblionumber, borrowernumber))
        })
    }
}
