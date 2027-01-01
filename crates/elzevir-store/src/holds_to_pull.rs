// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull read from SQLite (docs/specs/circulation/holds-to-pull.md).
//! It reads the holds and the Items; only an Item said not to be on the shelf writes.

use std::collections::HashMap;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds_to_pull::{
    NotOnShelf, NotOnShelfDone, NotOnShelfRefusal, OlderHolds, PullFilter, PullListHold,
    PullListItem, PullListRow, PullLoss, PullOrder, PullPage, PullPart, ROWS_PER_PAGE,
};
use elzevir_app::search::year_of;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::hold::{HoldId, QueueState, RequestId};
use elzevir_domain::holds_to_pull::{
    PullBy, PullEntry, PullHold, PullItem, PullRequest, Shelf, holds_to_pull, holds_to_pull_by_one,
};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::circulation_rules::read_rules;
use crate::course_rules::{current_policy, places_today};
use crate::hold_designations::{designated, pulled_by};
use crate::hold_requests::other_set_aside;
use crate::hold_volumes::of_volume;
use crate::holds::date;
use crate::{CommandFailed, StoreError};

/// The year in the date of an edition, as recorded.
fn edition_year(date: Option<&str>) -> Option<i16> {
    year_of(date?)?.parse().ok()
}

/// The holds not yet set aside; the set-aside ones neither count nor add patrons.
fn queued_holds(connection: &Connection) -> rusqlite::Result<Vec<PullHold>> {
    let mut statement = connection.prepare_cached(concat!(
        // A hold for a later day enters the list on that day, as Koha's `reservedate`.
        "SELECT h.id, h.instance_id, h.patron_id, h.item_id, coalesce(h.starts_on, h.placed_on),
                h.priority, h.suspended, ",
        other_set_aside!(),
        ", h.request_id,
                CASE WHEN h.request_id IS NOT NULL
                     THEN (SELECT n.date FROM instances n WHERE n.id = h.instance_id) END
         FROM holds h WHERE h.found IS NULL",
    ))?;
    statement
        .query_map([], |row| {
            let placed_on: String = row.get(4)?;
            let in_queue = if row.get(6)? {
                QueueState::Suspended
            } else {
                QueueState::Queued
            };
            let date_of_edition: Option<String> = row.get(9)?;
            Ok(PullHold {
                id: HoldId(row.get(0)?),
                instance: InstanceId(row.get(1)?),
                patron: PatronId(row.get(2)?),
                item: row.get::<_, Option<i64>>(3)?.map(ItemId),
                placed_on: date(&placed_on, 4)?,
                priority: row.get(5)?,
                state: QueueState::of(None, in_queue, row.get(7)?),
                request: row
                    .get::<_, Option<i64>>(8)?
                    .map(RequestId)
                    .map(|id| PullRequest {
                        id,
                        year: edition_year(date_of_edition.as_deref()),
                    }),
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
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<PullItem>> {
    let mut statement = connection.prepare_cached(
        "SELECT i.id, i.instance_id, i.holding_branch, i.policy_id,
                CASE
                    WHEN EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id) THEN 1
                    WHEN ?2 AND EXISTS (SELECT 1 FROM items_not_found m WHERE m.item_id = i.id)
                         THEN 2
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
        .query_map(
            params![
                policy.holds_on_damaged_items().value,
                policy.pull_by().value == PullBy::OneBranch
            ],
            |row| {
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
                    policy: current_policy(
                        connection,
                        ItemId(row.get(0)?),
                        PolicyId(row.get(3)?),
                        today,
                    )?,
                    shelf,
                })
            },
        )?
        .collect()
}

/// What the person at the shelf reads of each Item of the Instances with holds in the queue,
/// read at once: the order of the list needs the Items of every row.
fn shelf_items(
    connection: &Connection,
    today: Date,
) -> rusqlite::Result<HashMap<ItemId, PullListItem>> {
    let mut statement = connection.prepare_cached(
        "SELECT i.id, coalesce(i.barcode, ''), b.name, l.name, c.name, i.call_number,
                i.copy_number
         FROM items i
         JOIN branches b ON b.id = i.holding_branch
         LEFT JOIN sublocations l ON l.id = i.sublocation_id
         LEFT JOIN collections c ON c.id = i.collection_id
         WHERE i.instance_id IN (SELECT instance_id FROM holds WHERE found IS NULL)",
    )?;
    let mut items = statement
        .query_map([], |row| {
            let item = ItemId(row.get(0)?);
            Ok((
                item,
                PullListItem {
                    item,
                    barcode: row.get(1)?,
                    branch: row.get(2)?,
                    location: row.get(3)?,
                    collection: row.get(4)?,
                    call_number: row.get(5)?,
                    copy_number: row.get(6)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    // One aside for a course is where the course has it (course-reserves.md, item 23).
    for (item, (location, collection)) in places_today(connection, today)? {
        if let Some(listed) = items.get_mut(&item) {
            let name = |sql: &str, id: Option<i64>| {
                connection
                    .prepare_cached(sql)?
                    .query_row([id], |row| row.get(0))
                    .optional()
            };
            listed.location = name(
                "SELECT name FROM sublocations WHERE id = ?1",
                location.map(|location| location.0),
            )?;
            listed.collection = name(
                "SELECT name FROM collections WHERE id = ?1",
                collection.map(|collection| collection.0),
            )?;
        }
    }
    Ok(items)
}

/// The titles of the Instances with holds in the queue, in lower case, for the order.
fn sorting_titles(connection: &Connection) -> rusqlite::Result<HashMap<InstanceId, String>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, title FROM instances
         WHERE id IN (SELECT instance_id FROM holds WHERE found IS NULL)",
    )?;
    statement
        .query_map([], |row| {
            let title: String = row.get(1)?;
            Ok((InstanceId(row.get(0)?), title.to_lowercase()))
        })?
        .collect()
}

/// The first hold of a row, with its patron.
fn first_hold(connection: &Connection, hold: HoldId) -> rusqlite::Result<PullListHold> {
    let mut statement = connection.prepare_cached(
        "SELECT h.patron_id, p.surname, coalesce(p.preferred_name, p.first_name),
                coalesce(h.starts_on, h.placed_on), b.name, i.barcode, h.note, h.volume
         FROM holds h
         JOIN patrons p ON p.id = h.patron_id
         JOIN branches b ON b.id = h.pickup_id
         LEFT JOIN items i ON i.id = h.item_id
         WHERE h.id = ?1",
    )?;
    statement.query_row([hold.0], |row| {
        let placed_on: String = row.get(3)?;
        Ok(PullListHold {
            hold,
            patron: PatronId(row.get(0)?),
            surname: row.get(1)?,
            first_name: row.get(2)?,
            placed_on: date(&placed_on, 3)?,
            pickup: row.get(4)?,
            only_item: row.get(5)?,
            note: row.get(6)?,
            volume: row.get(7)?,
        })
    })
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
fn row(
    connection: &Connection,
    (entry, items): (PullEntry, Vec<PullListItem>),
    pulls: PullBy,
) -> rusqlite::Result<PullListRow> {
    let mut statement = connection.prepare_cached(
        "SELECT n.title,
                (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 WHERE c.work_id = n.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
                n.edition, n.date
         FROM instances n WHERE n.id = ?1",
    )?;
    let (title, author, edition, date) = statement.query_row([entry.instance.0], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    Ok(PullListRow {
        instance: entry.instance,
        title,
        author,
        edition,
        date,
        to_pull: entry.to_pull,
        patrons: entry.patrons,
        first_hold: first_hold(connection, entry.first_hold)?,
        pulled_by: match pulls {
            PullBy::EveryBranch => None,
            PullBy::OneBranch => pulled_by(connection, entry.first_hold)?,
        },
        items,
    })
}

/// Whether a booking or its volume keeps the Item from every hold it could answer
/// (docs/specs/circulation/bookings.md, item 16; volume-holds.md, item 10).
fn kept_from_all(
    connection: &Connection,
    holds: &[PullHold],
    item: &PullItem,
    when: (Date, &CirculationPolicy),
) -> rusqlite::Result<bool> {
    let mut kept = false;
    for hold in holds {
        if hold.instance != item.instance || hold.item.is_some_and(|asked| asked != item.id) {
            continue;
        }
        if !crate::hold_volumes::kept_from(connection, hold.id, (item.id, item.policy), when)? {
            return Ok(false);
        }
        kept = true;
    }
    Ok(kept)
}

/// The entries of the list, by whom the library has pull for a hold (item 16).
fn entries(
    connection: &Connection,
    filter: PullFilter,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<PullEntry>> {
    let rules = read_rules(connection)?;
    let holds = queued_holds(connection)?;
    let mut items = items_of_held_instances(connection, (today, policy))?;
    if crate::hold_volumes::may_keep(connection)? {
        for item in items.iter_mut().filter(|item| item.shelf == Shelf::OnShelf) {
            if kept_from_all(connection, &holds, item, (today, policy))? {
                item.shelf = Shelf::OutOfCirculation;
            }
        }
    }
    Ok(match policy.pull_by().value {
        PullBy::EveryBranch => holds_to_pull(&holds, &items, &rules, filter),
        PullBy::OneBranch => {
            holds_to_pull_by_one(&holds, &items, &rules, filter, &designated(connection)?)
        }
    })
}

/// The day of the oldest hold still in the queue: the first one it counts, for a hold for a
/// later day.
pub(crate) fn oldest_queued(connection: &Connection) -> rusqlite::Result<Option<Date>> {
    let day: Option<String> = connection.query_row(
        "SELECT min(coalesce(starts_on, placed_on)) FROM holds WHERE found IS NULL",
        [],
        |row| row.get(0),
    )?;
    Ok(day.and_then(|day| day.parse().ok()))
}

/// Since when the list of holds to pull opens: with the whole queue where one branch pulls for
/// each hold.
pub(crate) fn opens_since(
    connection: &Connection,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<Date>> {
    match policy.pull_by().value {
        PullBy::OneBranch => oldest_queued(connection),
        PullBy::EveryBranch => Ok(None),
    }
}

/// How many rows [`pull_list`] has for `filter`: the same entries, without reading what
/// each row shows.
pub(crate) fn pull_count(
    connection: &Connection,
    filter: PullFilter,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<usize> {
    Ok(entries(connection, filter, (today, policy))?.len())
}

/// The titles that `listed`, the list of `filter`, leaves out for its first day alone.
fn older(
    connection: &Connection,
    (filter, listed): (PullFilter, &[PullEntry]),
    today: (Date, &CirculationPolicy),
) -> rusqlite::Result<Option<OlderHolds>> {
    let Some(since) = oldest_queued(connection)?.filter(|since| *since < filter.first) else {
        return Ok(None);
    };
    let whole = PullFilter {
        first: since,
        ..filter
    };
    let titles = entries(connection, whole, today)?
        .iter()
        .filter(|entry| listed.iter().all(|one| one.instance != entry.instance))
        .count();
    Ok((titles > 0).then_some(OlderHolds { since, titles }))
}

/// `part` of the list of holds to pull, in `order`. Every row is ordered, and only those of
/// `part` are read in full.
pub(crate) fn pull_list(
    connection: &Connection,
    filter: PullFilter,
    (today, policy): (Date, &CirculationPolicy),
    order: PullOrder,
    part: PullPart,
) -> rusqlite::Result<PullPage> {
    let entries = entries(connection, filter, (today, policy))?;
    let not_listed = older(connection, (filter, &entries), (today, policy))?;
    let mut on_shelf = shelf_items(connection, today)?;
    let titles = sorting_titles(connection)?;
    let mut rows: Vec<(PullEntry, Vec<PullListItem>)> = entries
        .into_iter()
        .map(|entry| {
            let mut items: Vec<PullListItem> = entry
                .items
                .iter()
                .filter_map(|item| on_shelf.remove(item))
                .collect();
            items.sort_by_cached_key(shelf_key);
            (entry, items)
        })
        .collect();
    rows.sort_by_cached_key(|(entry, items)| {
        let title = titles.get(&entry.instance).cloned().unwrap_or_default();
        let (before, after) = match order {
            PullOrder::Shelf => (None, title),
            PullOrder::Title => (Some(title), String::new()),
        };
        (before, items.first().map(shelf_key), after, entry.instance)
    });
    let to_pull = rows.iter().map(|(entry, _)| u64::from(entry.to_pull)).sum();
    let titles = rows.len();
    let (page, skipped, taken) = match part {
        PullPart::Whole => (1, 0, titles),
        PullPart::Page(asked) => {
            let page = asked.clamp(1, titles.div_ceil(ROWS_PER_PAGE).max(1));
            (page, (page - 1) * ROWS_PER_PAGE, ROWS_PER_PAGE)
        }
    };
    let rows = rows
        .into_iter()
        .skip(skipped)
        .take(taken)
        .map(|listed| row(connection, listed, policy.pull_by().value))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(PullPage {
        titles,
        to_pull,
        page,
        rows,
        older: not_listed,
    })
}

/// Applies `circ.not_on_shelf`: the Item gets the lost status of the library's choice, and the
/// hold, when it asked for this Item alone, ends (item 10). One that takes any Item goes on
/// in the queue, for another. Where one branch pulls for each hold, the Item is only marked,
/// and its holds go on to another copy (item 24).
///
/// Koha: `circ/pendingreserves.pl`, `cud-mark_as_lost` and `cud-mark_as_lost_and_notify`.
pub(crate) fn not_on_shelf(
    connection: &Connection,
    (asked, actor): (&NotOnShelf, Option<i64>),
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    if policy.pull_by().value == PullBy::OneBranch {
        crate::items_not_found::mark(connection, asked, actor)?;
        return Ok(WriteOutput::Circulation(CirculationOutput::NotOnShelf(
            NotOnShelfDone {
                passed_on: true,
                ..NotOnShelfDone::default()
            },
        )));
    }
    let refused = |refusal: NotOnShelfRefusal| {
        CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::NotOnShelf(
            refusal,
        )))
    };
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let notifies = match policy.can_mark_holds_to_pull_as_lost().value {
        PullLoss::DoNotAllow => return Err(refused(NotOnShelfRefusal::NotAllowed)),
        PullLoss::Allow => false,
        PullLoss::AllowAndNotify => true,
    };
    // Still as the page showed it: the Item free, and the hold in the queue for it.
    let (patron, only) = connection
        .query_row(
            concat!(
                "SELECT h.patron_id, h.item_id IS NOT NULL
             FROM holds h JOIN items i ON i.instance_id = h.instance_id
             WHERE h.id = ?1 AND i.id = ?2 AND h.found IS NULL
               AND (h.item_id IS NULL OR h.item_id = i.id) AND ",
                of_volume!(),
                " AND i.lost = 0 AND i.withdrawn = 0
               AND NOT EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)"
            ),
            params![asked.hold.0, asked.item.0],
            |row| Ok((PatronId(row.get(0)?), row.get::<_, bool>(1)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(NotOnShelfRefusal::Stale))?;
    let status = i64::from(policy.update_item_when_lost_from_hold_list().value).max(1);
    let at = asked.at.to_string();
    let done = (|| {
        crate::return_claims::set_lost(connection, asked.item, status, &at)?;
        // An Item of this list is on no loan, so no branch has anything to charge.
        crate::item_status::declare_lost(connection, asked.item, None, (&asked.at, policy))?;
        let mut done = NotOnShelfDone::default();
        if only {
            let reason = notifies.then_some(asked.reason.as_str());
            done.told = crate::hold_cancellation_notice::cancel(
                connection,
                asked.hold.0,
                reason,
                &asked.at,
            )?;
            done.ended = Some((asked.hold, patron));
            let instance = connection.query_row(
                "SELECT instance_id FROM items WHERE id = ?1",
                [asked.item.0],
                |row| row.get(0),
            )?;
            crate::holds::fix_priority(connection, instance)?;
        }
        Ok(done)
    })()
    .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::NotOnShelf(
        done,
    )))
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
    ) -> Result<(Option<String>, Option<String>), StoreError> {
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
