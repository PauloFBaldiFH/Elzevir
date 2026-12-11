// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's lists written by the switch (docs/specs/opac/lists.md, items 30 to 35). Koha's
//! `virtualshelves.shelfnumber` stays in `koha_keys`, kind 20, never in the rows.
//!
//! The plan already fitted each list; here its owner, records and sharees are found
//! among what the switch brought, and its name is told apart within its account.

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaList, KohaListBrought, KohaListOwner, KohaListWritten};
use elzevir_domain::record_list::{MAX_ENTRIES, MAX_PATRON_LISTS};
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_circulation::{instance, patron};
use crate::patron_list_privacy::free_name;
use crate::{CommandFailed, StoreError, WriteTx};

/// `koha_keys.kind` of a list.
pub(crate) const LIST_KEY: i64 = 20;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Writes one Koha list, unless an earlier switch brought it or its owner is not here.
pub(crate) fn apply(tx: &WriteTx<'_>, list: &KohaList) -> Written<WriteOutput> {
    let connection = tx.connection();
    Ok(WriteOutput::KohaListMigrated(written(connection, list)?))
}

fn written(connection: &Connection, list: &KohaList) -> Written<KohaListWritten> {
    let earlier = connection
        .query_row(
            "SELECT 1 FROM koha_keys k JOIN record_lists l ON l.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![LIST_KEY, list.koha_id.to_string()],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    if earlier.is_some() {
        return Ok(KohaListWritten::Again);
    }
    let owner = match list.owner {
        KohaListOwner::Library => None,
        KohaListOwner::Patron(borrowernumber) => match patron(connection, borrowernumber)? {
            Ok(owner) => Some(owner),
            Err(_) => return Ok(KohaListWritten::OwnerMissing),
        },
    };
    let mut brought = KohaListBrought::default();
    let taken = names(connection, owner).map_err(storage)?;
    let name = free_name(list.name.as_str(), &taken);
    brought.renamed = name != list.name.as_str();
    // Koha's `created_on` and `lastmodified` are never empty; a dump that lost them takes
    // the other one, else the moment of the first title.
    let first_added = list.entries.iter().find_map(|entry| entry.added_at);
    let created_at = list
        .created_at
        .or(list.changed_at)
        .or(first_added)
        .unwrap_or_default();
    connection
        .execute(
            "INSERT INTO record_lists
                 (patron_id, name, sort, published, sharees_change, created_at, changed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                owner,
                name,
                list.sort.code(),
                owner.is_none(),
                owner.is_some() && list.sharees_change,
                created_at,
                list.changed_at.unwrap_or(created_at),
            ],
        )
        .map_err(storage)?;
    let id = connection.last_insert_rowid();
    entries(connection, id, list, created_at, &mut brought)?;
    if let Some(owner) = owner {
        shares(connection, (id, owner), list, created_at, &mut brought)?;
        let kept: i64 = connection
            .query_row(
                "SELECT count(*) FROM record_lists WHERE patron_id = ?1",
                [owner],
                |row| row.get(0),
            )
            .map_err(storage)?;
        brought.over_lists = usize::try_from(kept).unwrap_or(usize::MAX) > MAX_PATRON_LISTS;
    }
    brought.over_entries = brought.entries > MAX_ENTRIES;
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![LIST_KEY, list.koha_id.to_string(), id],
        )
        .map_err(storage)?;
    Ok(KohaListWritten::Brought(brought))
}

/// The names a new list may not take: the library's lists for a library list, the lists
/// the patron owns or shares for theirs (item 2).
fn names(connection: &Connection, owner: Option<i64>) -> rusqlite::Result<Vec<String>> {
    let mut statement = connection.prepare_cached(
        "SELECT name FROM record_lists WHERE patron_id IS ?1
         UNION ALL
         SELECT l.name FROM record_lists l
         JOIN record_list_sharees s ON s.list_id = l.id WHERE s.patron_id = ?1",
    )?;
    statement.query_map([owner], |row| row.get(0))?.collect()
}

/// The titles whose record came; those added by a patron who did not come are brought
/// without them (item 33).
fn entries(
    connection: &Connection,
    id: i64,
    list: &KohaList,
    created_at: i64,
    brought: &mut KohaListBrought,
) -> Written<()> {
    for entry in &list.entries {
        let Ok(instance) = instance(connection, entry.biblionumber)? else {
            brought.records_missing += 1;
            continue;
        };
        let added_by = match entry.added_by {
            Some(borrowernumber) => {
                let found = patron(connection, borrowernumber)?.ok();
                brought.adders_missing += usize::from(found.is_none());
                found
            }
            None => None,
        };
        // Two Koha records the switch made one Instance of come once.
        brought.entries += connection
            .execute(
                "INSERT OR IGNORE INTO record_list_entries
                     (list_id, instance_id, added_at, added_by)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, instance, entry.added_at.unwrap_or(created_at), added_by],
            )
            .map_err(storage)?;
    }
    Ok(())
}

/// The patrons who accepted the list, when they came (item 35).
fn shares(
    connection: &Connection,
    (id, owner): (i64, i64),
    list: &KohaList,
    created_at: i64,
    brought: &mut KohaListBrought,
) -> Written<()> {
    for share in &list.shares {
        let Ok(sharee) = patron(connection, share.borrowernumber)? else {
            brought.sharees_missing += 1;
            continue;
        };
        if sharee == owner {
            continue;
        }
        brought.shares += connection
            .execute(
                "INSERT OR IGNORE INTO record_list_sharees (list_id, patron_id, accepted_at)
                 VALUES (?1, ?2, ?3)",
                params![id, sharee, share.accepted_at.unwrap_or(created_at)],
            )
            .map_err(storage)?;
    }
    Ok(())
}
