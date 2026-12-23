// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons' own lists on SQLite (docs/specs/opac/lists.md, items 15 to 18, 20 and, for
//! sharing, 22 to 25).
//!
//! A list that a patron neither owns nor shares answers as if it did not exist (item 17).
//! Names are checked against the lists the patron owns or shares, and lists and entries
//! are counted, in the command's transaction (items 2 and 4).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_lists::{
    Invitation, ListSharee, PatronList, PatronListChange, PatronListCommand, PatronListLine,
    PatronListOutput, PatronListRefusal, PatronLists, PatronListsError,
};
use elzevir_app::record_lists::ListId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{
    ListAct, ListName, ListRefusal, ListStanding, WhoMayChange, link_expires, may, one_more_link,
    one_more_list, one_more_sharee,
};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::record_lists::{
    Adding, EntriesFailed, SET_NAME, SET_SORT, add_entries, entries, moment, remove_entries, sort,
    touch,
};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: PatronListRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::PatronLists(refusal))
}

fn invalid(refusal: ListRefusal) -> Failed {
    refused(PatronListRefusal::Invalid(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const SET_WHO_MAY_CHANGE: &str =
    "UPDATE record_lists SET sharees_change = ?2, row_version = row_version + 1 WHERE id = ?1";

/// Applies `opac.change_patron_list` for the command's patron (item 20).
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PatronListCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let patron = command.patron;
    let at = command.at.as_second();
    let output = match &command.change {
        PatronListChange::Create {
            name,
            sort,
            instances,
        } => {
            let owned: i64 = connection
                .query_row(
                    "SELECT count(*) FROM record_lists WHERE patron_id = ?1",
                    [patron.0],
                    |row| row.get(0),
                )
                .map_err(storage)?;
            one_more_list(usize::try_from(owned).unwrap_or(usize::MAX)).map_err(invalid)?;
            name_free(connection, patron, name, None)?;
            connection
                .execute(
                    "INSERT INTO record_lists (patron_id, name, sort, created_at, changed_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)",
                    params![patron.0, name.as_str(), sort.code(), at],
                )
                .map_err(storage)?;
            let list = ListId(connection.last_insert_rowid());
            add(connection, patron, list, instances, at)?;
            PatronListOutput::Saved(list)
        }
        PatronListChange::Rename { list, name } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            name_free(connection, patron, name, Some(*list))?;
            touch(connection, *list, SET_NAME, name.as_str())?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::SetSort { list, sort } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            touch(connection, *list, SET_SORT, sort.code())?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::SetWhoMayChange { list, who } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            touch(connection, *list, SET_WHO_MAY_CHANGE, who.sharees_change())?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::Add { list, instances } => {
            allowed(connection, patron, *list, ListAct::ChangeEntries)?;
            add(connection, patron, *list, instances, at)?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::Remove { list, instances } => {
            allowed(connection, patron, *list, ListAct::ChangeEntries)?;
            remove_entries(connection, *list, instances, at).map_err(storage)?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::Delete { list } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            // The entries and the shares go with the list (`ON DELETE CASCADE`).
            connection
                .execute("DELETE FROM record_lists WHERE id = ?1", [list.0])
                .map_err(storage)?;
            PatronListOutput::Deleted(*list)
        }
        PatronListChange::Invite { list, key_hash } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            invite(connection, *list, key_hash, at)?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::CancelInvitations { list } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            connection
                .execute(
                    "DELETE FROM record_list_invitations WHERE list_id = ?1",
                    [list.0],
                )
                .map_err(storage)?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::Accept { key_hash } => {
            PatronListOutput::Saved(accept(connection, patron, key_hash, at)?)
        }
        PatronListChange::RemoveSharee { list, sharee } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            unshare(connection, *list, *sharee)?;
            PatronListOutput::Saved(*list)
        }
        PatronListChange::Leave { list } => leave(connection, patron, *list)?,
        PatronListChange::Transfer { list, to } => {
            allowed(connection, patron, *list, ListAct::Manage)?;
            transfer(connection, (patron, *to), *list, at)?;
            PatronListOutput::Saved(*list)
        }
    };
    Ok(WriteOutput::PatronLists(output))
}

/// A new link to `list`, after those past their time are gone, within the limit of links
/// waiting (item 22).
fn invite(connection: &Connection, list: ListId, key_hash: &str, at: i64) -> Result<(), Failed> {
    connection
        .execute(
            "DELETE FROM record_list_invitations WHERE list_id = ?1 AND expires_at <= ?2",
            params![list.0, at],
        )
        .map_err(storage)?;
    let waiting: i64 = connection
        .query_row(
            "SELECT count(*) FROM record_list_invitations WHERE list_id = ?1",
            [list.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    one_more_link(usize::try_from(waiting).unwrap_or(usize::MAX)).map_err(invalid)?;
    connection
        .execute(
            "INSERT INTO record_list_invitations (key_hash, list_id, expires_at)
             VALUES (?1, ?2, ?3)",
            params![key_hash, list.0, link_expires(at)],
        )
        .map_err(storage)?;
    Ok(())
}

/// `patron` accepts the link whose key has hash `key_hash`: they share its list and the
/// link stops working (item 23). The owner and a sharee are refused and the link keeps
/// working, for the person it was meant for.
///
/// Koha: `opac-shareshelf.pl`, `cud-accept`, with `Koha::Virtualshelfshare::accept`.
fn accept(
    connection: &Connection,
    patron: PatronId,
    key_hash: &str,
    at: i64,
) -> Result<ListId, Failed> {
    let list = connection
        .query_row(
            "SELECT list_id FROM record_list_invitations WHERE key_hash = ?1 AND expires_at > ?2",
            params![key_hash, at],
            |row| row.get(0).map(ListId),
        )
        .optional()
        .map_err(storage)?
        .ok_or(refused(PatronListRefusal::LinkGone))?;
    match standing(connection, patron, list).map_err(storage)? {
        Some((ListStanding::Owner, _)) => return Err(refused(PatronListRefusal::OwnList(list))),
        Some((ListStanding::Sharee, _)) => {
            return Err(refused(PatronListRefusal::AlreadyShared(list)));
        }
        Some((ListStanding::Stranger, _)) | None => {}
    }
    let sharees: i64 = connection
        .query_row(
            "SELECT count(*) FROM record_list_sharees WHERE list_id = ?1",
            [list.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    one_more_sharee(usize::try_from(sharees).unwrap_or(usize::MAX)).map_err(invalid)?;
    connection
        .execute(
            "INSERT INTO record_list_sharees (list_id, patron_id, accepted_at) VALUES (?1, ?2, ?3)",
            params![list.0, patron.0, at],
        )
        .map_err(storage)?;
    connection
        .execute(
            "DELETE FROM record_list_invitations WHERE key_hash = ?1",
            [key_hash],
        )
        .map_err(storage)?;
    Ok(list)
}

/// `sharee` no longer shares `list`; refused when they did not (item 24).
///
/// Koha: `opac-shelves.pl`, `cud-remove_share`.
fn unshare(connection: &Connection, list: ListId, sharee: PatronId) -> Result<(), Failed> {
    let removed = connection
        .execute(
            "DELETE FROM record_list_sharees WHERE list_id = ?1 AND patron_id = ?2",
            params![list.0, sharee.0],
        )
        .map_err(storage)?;
    if removed == 0 {
        return Err(refused(PatronListRefusal::NotSharee(sharee)));
    }
    Ok(())
}

/// `patron` stops sharing `list`; its owner cannot, and a stranger learns nothing
/// (items 17 and 24).
fn leave(
    connection: &Connection,
    patron: PatronId,
    list: ListId,
) -> Result<PatronListOutput, Failed> {
    match standing(connection, patron, list).map_err(storage)? {
        Some((ListStanding::Sharee, _)) => {
            unshare(connection, list, patron)?;
            Ok(PatronListOutput::Saved(list))
        }
        Some((ListStanding::Owner, _)) => Err(refused(PatronListRefusal::OwnerStays(list))),
        Some((ListStanding::Stranger, _)) | None => Err(refused(PatronListRefusal::Unknown(list))),
    }
}

/// `list` passes from `former` to the sharee `to`, who stops sharing it while `former`
/// starts; the new owner's name rule and list limit apply, and the links waiting stop
/// working (item 25).
///
/// Koha: `Koha::Virtualshelf::transfer_ownership`, called from `opac-shelves.pl`,
/// `cud-transfer`.
fn transfer(
    connection: &Connection,
    (former, to): (PatronId, PatronId),
    list: ListId,
    at: i64,
) -> Result<(), Failed> {
    unshare(connection, list, to)?;
    let name: String = connection
        .query_row(
            "SELECT name FROM record_lists WHERE id = ?1",
            [list.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let owned: i64 = connection
        .query_row(
            "SELECT count(*) FROM record_lists WHERE patron_id = ?1",
            [to.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    one_more_list(usize::try_from(owned).unwrap_or(usize::MAX)).map_err(invalid)?;
    let name = ListName::parse(&name).map_err(invalid)?;
    name_free(connection, to, &name, Some(list))?;
    connection
        .execute(
            "UPDATE record_lists SET patron_id = ?2, changed_at = ?3, row_version = row_version + 1
             WHERE id = ?1",
            params![list.0, to.0, at],
        )
        .map_err(storage)?;
    connection
        .execute(
            "INSERT INTO record_list_sharees (list_id, patron_id, accepted_at) VALUES (?1, ?2, ?3)",
            params![list.0, former.0, at],
        )
        .map_err(storage)?;
    connection
        .execute(
            "DELETE FROM record_list_invitations WHERE list_id = ?1",
            [list.0],
        )
        .map_err(storage)?;
    Ok(())
}

/// How `patron` stands to patron list `list` and who may change its titles; `None` when
/// there is no such patron list.
fn standing(
    connection: &Connection,
    patron: PatronId,
    list: ListId,
) -> rusqlite::Result<Option<(ListStanding, WhoMayChange)>> {
    let Some((owner, sharees_change)) = connection
        .prepare_cached(
            "SELECT patron_id, sharees_change FROM record_lists
             WHERE id = ?1 AND patron_id IS NOT NULL",
        )?
        .query_row([list.0], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))
        .optional()?
    else {
        return Ok(None);
    };
    let who = WhoMayChange::from_sharees_change(sharees_change);
    if owner == patron.0 {
        return Ok(Some((ListStanding::Owner, who)));
    }
    let shared = connection
        .prepare_cached("SELECT 1 FROM record_list_sharees WHERE list_id = ?1 AND patron_id = ?2")?
        .exists(params![list.0, patron.0])?;
    let standing = if shared {
        ListStanding::Sharee
    } else {
        ListStanding::Stranger
    };
    Ok(Some((standing, who)))
}

/// Refuses `act` on `list` unless `patron` may do it: as unknown to a stranger, as the
/// owner's to a sharee (items 17 and 18).
fn allowed(
    connection: &Connection,
    patron: PatronId,
    list: ListId,
    act: ListAct,
) -> Result<(), Failed> {
    match standing(connection, patron, list).map_err(storage)? {
        Some((standing, who)) if may(standing, who, act) => Ok(()),
        Some((ListStanding::Sharee, _)) => Err(refused(PatronListRefusal::OwnerOnly(list))),
        _ => Err(refused(PatronListRefusal::Unknown(list))),
    }
}

/// Refuses `name` when another list that `patron` owns or shares has it, case aside
/// (item 2).
///
/// Koha: `Koha::Virtualshelf::is_shelfname_valid`, which looks at the owner's lists and
/// those shared with them.
fn name_free(
    connection: &Connection,
    patron: PatronId,
    name: &ListName,
    renamed: Option<ListId>,
) -> Result<(), Failed> {
    let mut statement = connection
        .prepare_cached(
            "SELECT id, name FROM record_lists WHERE patron_id = ?1
             UNION ALL
             SELECT l.id, l.name FROM record_lists l
             JOIN record_list_sharees s ON s.list_id = l.id WHERE s.patron_id = ?1",
        )
        .map_err(storage)?;
    let lists = statement
        .query_map([patron.0], |row| {
            Ok((ListId(row.get(0)?), row.get::<_, String>(1)?))
        })
        .map_err(storage)?;
    for list in lists {
        let (id, stored) = list.map_err(storage)?;
        if Some(id) != renamed && name.same_as(&stored) {
            return Err(invalid(ListRefusal::NameTaken));
        }
    }
    Ok(())
}

/// `instances` added by `patron`, only those the OPAC shows (item 19).
fn add(
    connection: &Connection,
    patron: PatronId,
    list: ListId,
    instances: &[elzevir_domain::catalog::InstanceId],
    at: i64,
) -> Result<(), Failed> {
    let adding = Adding {
        list,
        at,
        added_by: Some(patron),
        shown_only: true,
    };
    add_entries(connection, &adding, instances).map_err(|failed| match failed {
        EntriesFailed::Storage(error) => storage(error),
        EntriesFailed::UnknownInstance(instance) => {
            refused(PatronListRefusal::UnknownInstance(instance))
        }
        EntriesFailed::Full(refusal) => invalid(refusal),
    })
}

/// The standing of a row whose owner is `owner`, read by `patron`.
fn standing_of(owner: i64, patron: PatronId) -> ListStanding {
    if owner == patron.0 {
        ListStanding::Owner
    } else {
        ListStanding::Sharee
    }
}

/// The lists that `patron` owns or shares; the owner's name only on shared ones.
const PATRON_LISTS: &str = "
    SELECT l.id, l.name, l.sort, l.patron_id, coalesce(o.preferred_name, o.first_name),
           l.sharees_change,
           (SELECT count(*) FROM record_list_entries e WHERE e.list_id = l.id)
    FROM record_lists l JOIN patrons o ON o.id = l.patron_id
    WHERE l.patron_id = ?1
       OR EXISTS (SELECT 1 FROM record_list_sharees s WHERE s.list_id = l.id AND s.patron_id = ?1)
    ORDER BY l.patron_id <> ?1, l.name COLLATE NOCASE, l.id";

fn read_lines(connection: &Connection, patron: PatronId) -> rusqlite::Result<Vec<PatronListLine>> {
    let mut statement = connection.prepare_cached(PATRON_LISTS)?;
    statement
        .query_map([patron.0], |row| {
            let standing = standing_of(row.get(3)?, patron);
            Ok(PatronListLine {
                id: ListId(row.get(0)?),
                name: row.get(1)?,
                sort: sort(&row.get::<_, String>(2)?)?,
                standing,
                who_may_change: WhoMayChange::from_sharees_change(row.get(5)?),
                owner_name: match standing {
                    ListStanding::Owner => None,
                    _ => row.get(4)?,
                },
                entries: row.get(6)?,
            })
        })?
        .collect()
}

fn read_list(
    connection: &Connection,
    patron: PatronId,
    id: ListId,
) -> rusqlite::Result<Option<PatronList>> {
    let Some((standing, who)) = standing(connection, patron, id)? else {
        return Ok(None);
    };
    if standing == ListStanding::Stranger {
        return Ok(None);
    }
    let (name, sort_code, owner_name, created_at, changed_at) = connection.query_row(
        "SELECT l.name, l.sort, coalesce(o.preferred_name, o.first_name), l.created_at, l.changed_at
         FROM record_lists l JOIN patrons o ON o.id = l.patron_id WHERE l.id = ?1",
        [id.0],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    Ok(Some(PatronList {
        id,
        name,
        sort: sort(&sort_code)?,
        who_may_change: who,
        standing,
        owner_name: owner_name.filter(|_| standing == ListStanding::Sharee),
        created_at: moment(created_at)?,
        changed_at: moment(changed_at)?,
        entries: entries(connection, id)?,
        sharees: if standing == ListStanding::Owner {
            read_sharees(connection, id)?
        } else {
            Vec::new()
        },
    }))
}

/// The patrons `list` is shared with, by given name (item 24).
fn read_sharees(connection: &Connection, list: ListId) -> rusqlite::Result<Vec<ListSharee>> {
    let mut statement = connection.prepare_cached(
        "SELECT s.patron_id, coalesce(p.preferred_name, p.first_name), s.accepted_at
         FROM record_list_sharees s JOIN patrons p ON p.id = s.patron_id
         WHERE s.list_id = ?1 ORDER BY coalesce(p.preferred_name, p.first_name) COLLATE NOCASE, s.patron_id",
    )?;
    statement
        .query_map([list.0], |row| {
            Ok(ListSharee {
                patron: PatronId(row.get(0)?),
                name: row.get(1)?,
                accepted_at: moment(row.get(2)?)?,
            })
        })?
        .collect()
}

/// Links of `list` that still work at `at`, when `patron` owns it (item 22).
fn read_waiting(
    connection: &Connection,
    patron: PatronId,
    list: ListId,
    at: Timestamp,
) -> rusqlite::Result<usize> {
    let waiting: i64 = connection.query_row(
        "SELECT count(*) FROM record_list_invitations i
         JOIN record_lists l ON l.id = i.list_id
         WHERE i.list_id = ?1 AND l.patron_id = ?2 AND i.expires_at > ?3",
        params![list.0, patron.0, at.as_second()],
        |row| row.get(0),
    )?;
    Ok(usize::try_from(waiting).unwrap_or(0))
}

/// The list of a link that still works at `at` (item 23).
fn read_invitation(
    connection: &Connection,
    key_hash: &str,
    at: Timestamp,
) -> rusqlite::Result<Option<Invitation>> {
    connection
        .query_row(
            "SELECT l.id, l.name, coalesce(o.preferred_name, o.first_name) FROM record_list_invitations i
             JOIN record_lists l ON l.id = i.list_id JOIN patrons o ON o.id = l.patron_id
             WHERE i.key_hash = ?1 AND i.expires_at > ?2",
            params![key_hash, at.as_second()],
            |row| {
                Ok(Invitation {
                    list: ListId(row.get(0)?),
                    name: row.get(1)?,
                    owner_name: row.get(2)?,
                })
            },
        )
        .optional()
}

fn unavailable(error: &impl std::fmt::Display) -> PatronListsError {
    PatronListsError::Unavailable(error.to_string())
}

impl PatronLists for ElzevirStore {
    fn patron_lists(&self, patron: PatronId) -> Result<Vec<PatronListLine>, PatronListsError> {
        self.readers()
            .read(|connection| read_lines(connection, patron))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn patron_list(
        &self,
        patron: PatronId,
        id: ListId,
    ) -> Result<Option<PatronList>, PatronListsError> {
        self.readers()
            .read(|connection| read_list(connection, patron, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn waiting_links(
        &self,
        patron: PatronId,
        id: ListId,
        at: Timestamp,
    ) -> Result<usize, PatronListsError> {
        self.readers()
            .read(|connection| read_waiting(connection, patron, id, at))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn invitation(
        &self,
        key_hash: &str,
        at: Timestamp,
    ) -> Result<Option<Invitation>, PatronListsError> {
        self.readers()
            .read(|connection| read_invitation(connection, key_hash, at))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_patron_list(
        &self,
        command: PatronListCommand,
    ) -> Result<PatronListOutput, PatronListsError> {
        let pending =
            self.submit(WriteCommand::PatronLists(command))
                .map_err(|error| match error {
                    SubmitError::Busy => PatronListsError::Busy,
                    SubmitError::Closed => unavailable(&error),
                })?;
        match pending.wait() {
            Ok(WriteOutput::PatronLists(output)) => Ok(output),
            Ok(_) => Err(PatronListsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::PatronLists(refusal))) => {
                Err(PatronListsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
