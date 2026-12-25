// SPDX-License-Identifier: GPL-3.0-or-later
//! The sets offered for harvest, on SQLite (docs/specs/opac/oai-pmh.md, items 11 to 11h).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::oai::{
    MAX_SETS, OaiSet, OaiSetCommand, OaiSetEditor, OaiSetError, OaiSetFields, OaiSetId,
    OaiSetRefresh, OaiSetRefusal, OaiSetStore, OaiUnavailable,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// Moves the OAI-PMH date of every record now in the set `?1`: its header names its sets.
const DATE_RECORDS: &str =
    "UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
     WHERE instance_id IN (SELECT instance_id FROM oai_set_records
                           WHERE set_id = ?1 AND present = 1)";

fn refused(refusal: OaiSetRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OaiSets(refusal))
}

/// Applies a change of the sets.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &OaiSetCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let set = match command {
        OaiSetCommand::Add(fields) => add(connection, fields)?,
        OaiSetCommand::Change {
            set,
            row_version,
            fields,
        } => {
            change(connection, *set, *row_version, fields)?;
            *set
        }
        OaiSetCommand::Delete {
            set, row_version, ..
        } => {
            current(connection, *set, *row_version)?;
            connection
                .execute(DATE_RECORDS, [set.0])
                .map_err(StoreError::from)?;
            connection
                .execute("DELETE FROM oai_sets WHERE id = ?1", [set.0])
                .map_err(StoreError::from)?;
            *set
        }
        OaiSetCommand::Refresh(refresh) => {
            write(connection, refresh).map_err(StoreError::from)?;
            refresh.set
        }
    };
    Ok(WriteOutput::OaiSets(set))
}

fn add(
    connection: &Connection,
    fields: &OaiSetFields,
) -> Result<OaiSetId, CommandFailed<WriteRefusal>> {
    let fields = fields.checked().map_err(refused)?;
    let kept: i64 = connection
        .query_row("SELECT count(*) FROM oai_sets", [], |row| row.get(0))
        .map_err(StoreError::from)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_SETS) {
        return Err(refused(OaiSetRefusal::TooMany));
    }
    free(connection, &fields.spec, None)?;
    connection
        .execute(
            "INSERT INTO oai_sets (spec, name, description, search) VALUES (?1, ?2, ?3, ?4)",
            params![fields.spec, fields.name, fields.description, fields.search],
        )
        .map_err(StoreError::from)?;
    Ok(OaiSetId(connection.last_insert_rowid()))
}

fn change(
    connection: &Connection,
    set: OaiSetId,
    row_version: i64,
    fields: &OaiSetFields,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let fields = fields.checked().map_err(refused)?;
    let spec = current(connection, set, row_version)?;
    if spec != fields.spec {
        free(connection, &fields.spec, Some(set))?;
        // Nobody harvested the new setSpec: who left the old one never was in it.
        connection
            .execute(
                "DELETE FROM oai_set_records WHERE set_id = ?1 AND present = 0",
                [set.0],
            )
            .map_err(StoreError::from)?;
        connection
            .execute(DATE_RECORDS, [set.0])
            .map_err(StoreError::from)?;
    }
    connection
        .execute(
            "UPDATE oai_sets SET spec = ?2, name = ?3, description = ?4, search = ?5,
                    row_version = row_version + 1
             WHERE id = ?1",
            params![
                set.0,
                fields.spec,
                fields.name,
                fields.description,
                fields.search
            ],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// The `setSpec` of `set`, when it still is at `row_version`.
fn current(
    connection: &Connection,
    set: OaiSetId,
    row_version: i64,
) -> Result<String, CommandFailed<WriteRefusal>> {
    let found: Option<(String, i64)> = connection
        .query_row(
            "SELECT spec, row_version FROM oai_sets WHERE id = ?1",
            [set.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    match found {
        None => Err(refused(OaiSetRefusal::Unknown)),
        Some((_, version)) if version != row_version => Err(refused(OaiSetRefusal::Stale)),
        Some((spec, _)) => Ok(spec),
    }
}

/// Refuses a `setSpec` that a set other than `except` has.
fn free(
    connection: &Connection,
    spec: &str,
    except: Option<OaiSetId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let taken: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM oai_sets WHERE spec = ?1 AND id IS NOT ?2)",
            params![spec, except.map(|set| set.0)],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if taken {
        return Err(refused(OaiSetRefusal::SpecTaken(spec.to_owned())));
    }
    Ok(())
}

/// Writes who entered and who left a set, and moves their dates. A reading of another
/// version of the set, or of an older index than the last one written, changes nothing.
fn write(connection: &Connection, refresh: &OaiSetRefresh) -> rusqlite::Result<()> {
    let newest: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM oai_sets s, oai_sets_read r
                        WHERE s.id = ?1 AND s.row_version = ?2 AND r.cursor <= ?3)",
        params![refresh.set.0, refresh.row_version, refresh.cursor],
        |row| row.get(0),
    )?;
    if !newest {
        return Ok(());
    }
    connection.execute("UPDATE oai_sets_read SET cursor = ?1", [refresh.cursor])?;
    let mut line = connection.prepare_cached(
        "INSERT INTO oai_set_records (set_id, instance_id, present, changed_at)
         VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
         ON CONFLICT (set_id, instance_id) DO UPDATE
             SET present = excluded.present, changed_at = excluded.changed_at
             WHERE present <> excluded.present",
    )?;
    let mut date = connection.prepare_cached(
        "UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE instance_id = ?1",
    )?;
    let entered = refresh.joined.iter().map(|record| (record, true));
    let left = refresh.left.iter().map(|record| (record, false));
    for (record, present) in entered.chain(left) {
        if line.execute(params![refresh.set.0, record.0, present])? > 0 {
            date.execute([record.0])?;
        }
    }
    Ok(())
}

/// Every set, by its `setSpec`.
pub(crate) fn sets(connection: &Connection) -> rusqlite::Result<Vec<OaiSet>> {
    connection
        .prepare_cached(
            "SELECT id, spec, name, description, search, row_version FROM oai_sets
             ORDER BY spec",
        )?
        .query_map([], |row| {
            Ok(OaiSet {
                id: OaiSetId(row.get(0)?),
                fields: OaiSetFields {
                    spec: row.get(1)?,
                    name: row.get(2)?,
                    description: row.get(3)?,
                    search: row.get(4)?,
                },
                row_version: row.get(5)?,
            })
        })?
        .collect()
}

/// The `setSpec` of every set each of `records` is in now.
pub(crate) fn specs_of(
    connection: &Connection,
    records: &[InstanceId],
) -> rusqlite::Result<BTreeMap<InstanceId, Vec<String>>> {
    let mut statement = connection.prepare_cached(
        "SELECT s.spec FROM oai_set_records r JOIN oai_sets s ON s.id = r.set_id
         WHERE r.instance_id = ?1 AND r.present = 1 ORDER BY s.spec",
    )?;
    let mut found = BTreeMap::new();
    for &record in records {
        let specs = statement
            .query_map([record.0], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        if !specs.is_empty() {
            found.insert(record, specs);
        }
    }
    Ok(found)
}

fn unavailable(error: impl std::fmt::Display) -> OaiUnavailable {
    OaiUnavailable(error.to_string())
}

impl OaiSetStore for ElzevirStore {
    fn sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable> {
        self.readers()
            .read(sets)
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn records_of(&self, set: OaiSetId) -> Result<BTreeSet<InstanceId>, OaiUnavailable> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT instance_id FROM oai_set_records WHERE set_id = ?1 AND present = 1",
                )?
                .query_map([set.0], |row| row.get(0).map(InstanceId))?
                .collect::<rusqlite::Result<_>>()
            })
            .map_err(unavailable)
    }

    fn read_up_to(&self) -> Result<i64, OaiUnavailable> {
        self.readers()
            .read(|c| c.query_row("SELECT cursor FROM oai_sets_read", [], |row| row.get(0)))
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn refresh(&self, refresh: OaiSetRefresh) -> Result<(), OaiUnavailable> {
        self.submit(WriteCommand::OaiSets(OaiSetCommand::Refresh(refresh)))
            .map_err(unavailable)?
            .wait()
            .map(|_| ())
            .map_err(unavailable)
    }
}

impl OaiSetEditor for ElzevirStore {
    fn records_with_items(&self) -> Result<u64, OaiUnavailable> {
        self.readers()
            .read(crate::harvest_items::records)
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn change_oai_sets(
        &self,
        actor: StaffId,
        command: OaiSetCommand,
    ) -> Result<OaiSetId, OaiSetError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::OaiSets(command))
            .map_err(|error| match error {
                SubmitError::Busy => OaiSetError::Busy,
                SubmitError::Closed => unavailable(error).into(),
            })?;
        match pending.wait() {
            Ok(WriteOutput::OaiSets(set)) => Ok(set),
            Ok(_) => Err(unavailable("another command answered").into()),
            Err(CommandFailed::Rejected(WriteRefusal::OaiSets(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(OaiSetError::Denied),
            Err(failure) => Err(unavailable(failure).into()),
        }
    }
}
