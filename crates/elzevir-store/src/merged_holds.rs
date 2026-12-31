// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds of two patron records merged into one, when both asked for the same thing
//! (docs/specs/circulation/patrons.md, item 33b).

use std::collections::{BTreeMap, HashSet};

use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::hold::holds_on_one_title;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::HoldPlacer;
use rusqlite::Connection;

use crate::{CommandFailed, StoreError, WriteTx};

/// What a hold asks for. A hold on the title and one on an Item of it are two different
/// requests.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Asked {
    /// Any copy of the title.
    Title(i64),
    /// This Item.
    Item(i64),
    /// Any edition of the Work.
    Work(i64),
}

/// A hold, or the request for any edition whose holds stand for each other.
struct Held {
    hold: i64,
    instance: i64,
    title: String,
    /// It came from the record that goes.
    moved: bool,
    /// Set aside or in transit, or another hold of its request is.
    aside: bool,
    suspended: bool,
    priority: i64,
}

/// The holds of `patron`, to know them again after they move.
pub(crate) fn of(connection: &Connection, patron: PatronId) -> rusqlite::Result<HashSet<i64>> {
    connection
        .prepare_cached("SELECT id FROM holds WHERE patron_id = ?1")?
        .query_map([patron.0], |row| row.get(0))?
        .collect()
}

/// Ends the holds that repeat another one of `keeper` after those in `moved` came in, one for
/// each pair, while the patron has more than the library lets one patron have of the title;
/// the titles, in order. The hold set aside or with the better place stays, and two set aside
/// both stay.
///
/// Koha keeps both: `Koha::Patron::merge_with` only changes their patron.
pub(crate) fn end_repeated(
    tx: &WriteTx<'_>,
    keeper: PatronId,
    moved: &HashSet<i64>,
) -> Result<Vec<String>, CommandFailed<WriteRefusal>> {
    let mut titles = Vec::new();
    if moved.is_empty() {
        return Ok(titles);
    }
    let connection = tx.connection();
    let at = tx.at()?;
    let policy = tx.circulation_policy()?;
    for (asked, mut same) in read(connection, keeper, moved).map_err(StoreError::from)? {
        let came = same.iter().filter(|held| held.moved).count();
        let pairs = came.min(same.len() - came);
        let Some(first) = same.first().filter(|_| pairs > 0) else {
            continue;
        };
        let most = if matches!(asked, Asked::Item(_)) {
            Some(1)
        } else {
            crate::holds::with_facts(
                connection,
                (keeper, HoldPlacer::Staff),
                InstanceId(first.instance),
                (at.date(), &policy),
                holds_on_one_title,
            )
            .map_err(StoreError::from)?
            // A title without Items has no rule to read.
            .unwrap_or(Some(1))
        };
        let Some(most) = most else {
            continue;
        };
        let over = same
            .len()
            .saturating_sub(usize::try_from(most).unwrap_or(usize::MAX));
        same.sort_by_key(|held| (!held.aside, held.suspended, held.priority, held.hold));
        for held in same
            .iter()
            .rev()
            .filter(|held| !held.aside)
            .take(pairs.min(over))
        {
            crate::hold_cancellation_notice::cancel(connection, held.hold, None, &at)
                .and_then(|_| crate::holds::fix_priority(connection, held.instance))
                .map_err(StoreError::from)?;
            titles.push(held.title.clone());
        }
    }
    titles.sort();
    Ok(titles)
}

/// The holds of `patron` by what they ask for; a request for any edition counts once, by its
/// hold with the best place.
fn read(
    connection: &Connection,
    patron: PatronId,
    moved: &HashSet<i64>,
) -> rusqlite::Result<BTreeMap<Asked, Vec<Held>>> {
    let mut statement = connection.prepare_cached(
        "SELECT h.id, h.instance_id, n.title, h.priority, h.suspended, h.found IS NOT NULL,
                CASE WHEN h.item_level = 1 THEN h.item_id END, h.request_id,
                CASE WHEN h.request_id IS NOT NULL THEN n.work_id END
         FROM holds h JOIN instances n ON n.id = h.instance_id
         WHERE h.patron_id = ?1 ORDER BY h.found IS NULL, h.priority, h.id",
    )?;
    let mut rows = statement.query([patron.0])?;
    let mut requests = HashSet::new();
    let mut found: BTreeMap<Asked, Vec<Held>> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let (hold, instance): (i64, i64) = (row.get(0)?, row.get(1)?);
        let (item, request, work): (Option<i64>, Option<i64>, Option<i64>) =
            (row.get(6)?, row.get(7)?, row.get(8)?);
        // The first hold of a request read is the one set aside or with the best place.
        if request.is_some_and(|request| !requests.insert(request)) {
            continue;
        }
        let asked = match (work, item) {
            (Some(work), _) => Asked::Work(work),
            (None, Some(item)) => Asked::Item(item),
            (None, None) => Asked::Title(instance),
        };
        found.entry(asked).or_default().push(Held {
            hold,
            instance,
            title: row.get(2)?,
            moved: moved.contains(&hold),
            aside: row.get(5)?,
            suspended: row.get(4)?,
            priority: row.get(3)?,
        });
    }
    Ok(found)
}
