// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's places on routing lists under the LGPD rules
//! (docs/specs/serials/routing-lists.md, item 19): anonymizing removes them, merging gives
//! them to the patron kept, and the export lists them.

use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::patron::PatronId;
use rusqlite::Connection;

use crate::routing_lists::{head, patrons, write};

/// The lists that name the patron, for their data export: title, branch and position.
pub(crate) const EXPORTED: &str =
    "SELECT n.title, b.name AS branch, p.position FROM routing_list_patrons p
     JOIN subscriptions s ON s.id = p.subscription_id
     JOIN instances n ON n.id = s.instance_id
     JOIN works w ON w.id = n.work_id
     JOIN branches b ON b.id = s.branch_id
     WHERE p.patron_id = ?1 ORDER BY w.sort_key, n.title COLLATE NAMES, p.subscription_id";

/// Anonymizing `patron` removes them from every list; each list is numbered again and
/// gets a new version, so a page read before refuses its change.
pub(crate) fn anonymize(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    rewrite(connection, patron, |list| {
        list.retain(|listed| *listed != patron);
    })
}

/// Merging gives `keeper` the places of `merged`; on a list naming both, the kept patron
/// keeps the better (lower) position of the two, and the list is numbered again.
pub(crate) fn merge(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> rusqlite::Result<()> {
    rewrite(connection, merged, |list| {
        let mut seen = false;
        list.retain_mut(|listed| {
            if *listed == merged {
                *listed = keeper;
            }
            if *listed != keeper {
                return true;
            }
            // The first place of the kept patron is the better one; a second one goes.
            !std::mem::replace(&mut seen, true)
        });
    })
}

/// Rewrites, with `change`, every list that names `patron`, with the same note and the
/// next version.
fn rewrite(
    connection: &Connection,
    patron: PatronId,
    change: impl Fn(&mut Vec<PatronId>),
) -> rusqlite::Result<()> {
    let subscriptions = connection
        .prepare_cached(
            "SELECT subscription_id FROM routing_list_patrons WHERE patron_id = ?1
             ORDER BY subscription_id",
        )?
        .query_map([patron.0], |row| Ok(SubscriptionId(row.get(0)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for subscription in subscriptions {
        // A place exists only on a list (foreign key), so the list has a head.
        let Some((note, version)) = head(connection, subscription)? else {
            continue;
        };
        let mut list = patrons(connection, subscription)?;
        change(&mut list);
        write(
            connection,
            subscription,
            &list,
            note.as_deref(),
            version + 1,
        )?;
    }
    Ok(())
}
