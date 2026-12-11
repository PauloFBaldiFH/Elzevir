// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's lists under the LGPD and when patrons merge (docs/specs/opac/lists.md,
//! items 27 to 29): anonymizing deletes them, the data export carries them, and merging
//! moves them to the patron kept.

use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::ListName;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

/// Item 27: the lists `patron` owns go with their entries, sharees and links, they stop
/// sharing other lists, and entries they added elsewhere stay without them.
///
/// Koha: `Koha::Virtualshelves::disown_or_delete` with `ListOwnershipUponPatronDeletion`
/// at `delete`, its default.
pub(crate) const ANONYMIZED: [&str; 3] = [
    // The entries, sharees and links go with the list (`ON DELETE CASCADE`).
    "DELETE FROM record_lists WHERE patron_id = ?1",
    "DELETE FROM record_list_sharees WHERE patron_id = ?1",
    "UPDATE record_list_entries SET added_by = NULL WHERE added_by = ?1",
];

/// Item 29: the lists of `merged` become `keeper`'s, numbered when a name is taken; its
/// shares move unless `keeper` owns or shares the list already; the entries it added
/// become `keeper`'s.
///
/// Koha: `Koha::Patron::merge_with`, which moves `virtualshelves.owner`,
/// `virtualshelfshares.borrowernumber` and `virtualshelfcontents.borrowernumber`.
pub(crate) fn merge(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> rusqlite::Result<()> {
    let mut taken = names(connection, keeper, merged)?;
    let moving: Vec<(i64, String)> = connection
        .prepare_cached("SELECT id, name FROM record_lists WHERE patron_id = ?1 ORDER BY id")?
        .query_map([merged.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (list, stored) in moving {
        let name = free_name(&stored, &taken);
        connection.execute(
            "UPDATE record_lists SET patron_id = ?2, name = ?3, row_version = row_version + 1
             WHERE id = ?1",
            params![list, keeper.0, name],
        )?;
        taken.push(name);
    }
    // The patron kept owns now a list they shared.
    connection.execute(
        "DELETE FROM record_list_sharees
         WHERE patron_id = ?1 AND list_id IN (SELECT id FROM record_lists WHERE patron_id = ?1)",
        [keeper.0],
    )?;
    for sql in [
        "DELETE FROM record_list_sharees
         WHERE patron_id = ?2
           AND list_id IN (SELECT id FROM record_lists WHERE patron_id = ?1
                           UNION SELECT list_id FROM record_list_sharees WHERE patron_id = ?1)",
        "UPDATE record_list_sharees SET patron_id = ?1 WHERE patron_id = ?2",
        "UPDATE record_list_entries SET added_by = ?1 WHERE added_by = ?2",
    ] {
        connection.execute(sql, params![keeper.0, merged.0])?;
    }
    Ok(())
}

/// The names of the lists `patron` owns or shares, which another of theirs may not take
/// (item 2), but for those `merged` owns: they are the lists that move.
fn names(
    connection: &Connection,
    patron: PatronId,
    merged: PatronId,
) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT name FROM record_lists WHERE patron_id = ?1
             UNION ALL
             SELECT l.name FROM record_lists l
             JOIN record_list_sharees s ON s.list_id = l.id
             WHERE s.patron_id = ?1 AND l.patron_id <> ?2",
        )?
        .query_map([patron.0, merged.0], |row| row.get(0))?
        .collect()
}

/// `stored`, or the first of `stored (2)`, `stored (3)` and so on that no name in `taken`
/// matches, case aside.
pub(crate) fn free_name(stored: &str, taken: &[String]) -> String {
    let Ok(name) = ListName::parse(stored) else {
        // The table's CHECK keeps a stored name between 1 and 100 characters.
        return stored.to_owned();
    };
    let free = |candidate: &ListName| !taken.iter().any(|other| candidate.same_as(other));
    if free(&name) {
        return name.as_str().to_owned();
    }
    // Of `taken.len() + 1` numbers, one at least is free.
    (2..=taken.len() + 2)
        .map(|n| name.numbered(n))
        .find(free)
        .map_or_else(|| stored.to_owned(), String::from)
}

/// A list as the export reads it: id, name, sort, dates, who may change, whether the
/// patron owns it, the owner's given name and when the patron accepted it.
type ExportRow = (
    i64,
    String,
    String,
    i64,
    i64,
    bool,
    bool,
    Option<String>,
    Option<i64>,
);

/// Item 28: the lists `patron` owns, with their entries, sharees and waiting links, and
/// those shared with them, with their owner's given name.
pub(crate) fn export(connection: &Connection, patron: PatronId) -> rusqlite::Result<Value> {
    let mut statement = connection.prepare_cached(
        "SELECT l.id, l.name, l.sort, l.created_at, l.changed_at, l.sharees_change,
                l.patron_id = ?1, o.first_name, s.accepted_at
         FROM record_lists l JOIN patrons o ON o.id = l.patron_id
         LEFT JOIN record_list_sharees s ON s.list_id = l.id AND s.patron_id = ?1
         WHERE l.patron_id = ?1 OR s.patron_id = ?1
         ORDER BY l.patron_id <> ?1, l.id",
    )?;
    let rows = statement
        .query_map([patron.0], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<ExportRow>>>()?;
    let mut lists = Vec::with_capacity(rows.len());
    for (id, name, sort, created_at, changed_at, sharees_change, owned, owner_name, accepted_at) in
        rows
    {
        lists.push(if owned {
            json!({
                "name": name,
                "owner": "self",
                "sort": sort,
                "created_at": created_at,
                "changed_at": changed_at,
                "sharees_change": sharees_change,
                "entries": rows_of(connection, ENTRIES, id)?,
                "sharees": rows_of(connection, SHAREES, id)?,
                "waiting_links": rows_of(connection, WAITING, id)?,
            })
        } else {
            // A shared list is someone else's: its name and owner, not its contents.
            json!({
                "name": name,
                "owner": "other",
                "owner_name": owner_name,
                "accepted_at": accepted_at,
            })
        });
    }
    Ok(Value::Array(lists))
}

const ENTRIES: &str = "SELECT e.instance_id AS instance, n.title, e.added_at
     FROM record_list_entries e JOIN instances n ON n.id = e.instance_id
     WHERE e.list_id = ?1 ORDER BY e.id";

const SHAREES: &str = "SELECT p.first_name AS name, s.accepted_at
     FROM record_list_sharees s JOIN patrons p ON p.id = s.patron_id
     WHERE s.list_id = ?1 ORDER BY s.accepted_at, s.patron_id";

/// Without the key's hash: the key opens the list.
const WAITING: &str = "SELECT expires_at FROM record_list_invitations
     WHERE list_id = ?1 ORDER BY expires_at";

/// The rows `sql` reads for `list`, as objects.
fn rows_of(connection: &Connection, sql: &str, list: i64) -> rusqlite::Result<Value> {
    let mut statement = connection.prepare_cached(sql)?;
    let rows = statement
        .query_map([list], |row| {
            crate::patron_export::object(row).map(Value::Object)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}
