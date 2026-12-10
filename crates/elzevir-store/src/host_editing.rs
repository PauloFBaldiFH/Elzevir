// SPDX-License-Identifier: GPL-3.0-or-later
//! The `Hosts` change of an Instance edit (docs/specs/catalog/parts-and-host.md, items 4,
//! 16, 21 and 22): each row becomes a host entry, kept, described or linked to a host of
//! this catalog, and the whole list replaces the Instance's entries in one transaction.

use std::num::NonZeroUsize;

use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::host_editing::{
    HostChoice, HostProblem, HostRefusal, HostTarget, described_entry, linked_entry as host_entry,
    numbered, placed, with_host_entries, with_other_relations,
};
use elzevir_app::hosts::{ControlNumber, described_host, own_control_number};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{ReadFailure, record_changed, refused};
use crate::host_links::would_close_circle;
use crate::statements::{read_statements, replace_property};
use crate::{CommandFailed, StoreError, WriteTx};

type Applied = Result<(), CommandFailed<WriteRefusal>>;

/// Replaces the host entries of `instance` with `choices`, already normalized by the app.
/// Every refused row is named and nothing is written. A host of this catalog without a
/// control number gets its record number as one (item 16), so the entry's `$w` finds it.
pub(crate) fn set_hosts(tx: &WriteTx<'_>, instance: InstanceId, choices: &[HostChoice]) -> Applied {
    let connection = tx.connection();
    let subject = instance_ref(instance.0);
    let relations = relations_of(connection, subject)?;
    let stored: Vec<&Statement> = relations
        .iter()
        .filter(|s| described_host(s).is_some())
        .collect();
    let mut problems = Vec::new();
    let mut entries = Vec::new();
    // The hosts named so far, by a kept entry's link or by a chosen record.
    let mut taken: Vec<i64> = Vec::new();
    let mut kept: Vec<usize> = Vec::new();
    let mut linked: Vec<(usize, i64)> = Vec::new();
    for (row, choice) in choices.iter().enumerate() {
        let place = choice.place.as_deref();
        let entry = match &choice.host {
            HostTarget::Kept(position) => {
                let host = linked_host(connection, instance.0, *position)?;
                match stored.get(*position) {
                    None => Err(HostProblem::Unknown),
                    Some(_) if kept.contains(position) => Err(HostProblem::Twice),
                    Some(_) if host.is_some_and(|host| taken.contains(&host)) => {
                        Err(HostProblem::Twice)
                    }
                    Some(entry) => {
                        kept.push(*position);
                        taken.extend(host);
                        Ok(placed(entry, place))
                    }
                }
            }
            HostTarget::Described(description) => Ok(described_entry(description, place)),
            HostTarget::Record(host) => {
                let entry = if taken.contains(&host.0) {
                    Err(HostProblem::Twice)
                } else {
                    linked_entry(tx, instance.0, host.0, place)?
                };
                if entry.is_ok() {
                    taken.push(host.0);
                    linked.push((row, host.0));
                }
                entry
            }
        };
        match entry {
            Ok(entry) => entries.push(entry),
            Err(problem) => problems.push(HostRefusal { row, problem }),
        }
    }
    if !problems.is_empty() {
        return Err(refused(CatalogRefusal::Hosts(problems)));
    }
    replace_property(
        connection,
        subject,
        "relation",
        &with_host_entries(&relations, entries),
    )?;
    let unlinked: Vec<HostRefusal> = linked
        .into_iter()
        .filter_map(
            |(row, host)| match is_linked(connection, instance.0, host) {
                Ok(true) => None,
                Ok(false) => Some(Ok(HostRefusal {
                    row,
                    problem: HostProblem::Ambiguous,
                })),
                Err(error) => Some(Err(error)),
            },
        )
        .collect::<Result<_, _>>()?;
    if unlinked.is_empty() {
        Ok(())
    } else {
        Err(refused(CatalogRefusal::Hosts(unlinked)))
    }
}

/// The generic relations of `instance` become `posted`; its host entries and named parts,
/// which have their own field, stay (item 21).
pub(crate) fn set_other_relations(
    connection: &Connection,
    instance: InstanceId,
    posted: &[Statement],
) -> Applied {
    let subject = instance_ref(instance.0);
    let relations = relations_of(connection, subject)?;
    replace_property(
        connection,
        subject,
        "relation",
        &with_other_relations(&relations, posted.to_vec()),
    )
}

/// The entry that links `host`, or why the row cannot name it (item 4).
fn linked_entry(
    tx: &WriteTx<'_>,
    instance: i64,
    host: i64,
    place: Option<&str>,
) -> Result<Result<Statement, HostProblem>, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    if host == instance {
        return Ok(Err(HostProblem::Itself));
    }
    if !exists(connection, host)? {
        return Ok(Err(HostProblem::Unknown));
    }
    if would_close_circle(connection, instance, host)? {
        return Ok(Err(HostProblem::Circle));
    }
    give_number(tx, host)?;
    let record =
        crate::export::records_after(connection, Some(InstanceId(host - 1)), NonZeroUsize::MIN)
            .map_err(read_failure)?
            .into_iter()
            .find(|stored| stored.instance.0 == host)
            .ok_or_else(|| StoreError::Sqlite(format!("instance {host} vanished while linked")))?;
    let entry = host_entry(&record.record, place)
        .map_err(|failure| StoreError::Sqlite(failure.to_string()))?;
    Ok(entry.ok_or(HostProblem::Unknown))
}

/// Gives `host` its record number as its control number when it has none, which raises
/// its version and reindexes it (item 22).
///
/// Koha: `C4::Biblio::_koha_marc_update_bib_ids` (`autoControlNumber` set to
/// `biblionumber`), here only for a record chosen as a host.
fn give_number(tx: &WriteTx<'_>, host: i64) -> Applied {
    let connection = tx.connection();
    let subject = instance_ref(host);
    let statements = read_statements(connection, subject)?;
    if own_control_number(&statements).is_some() {
        return Ok(());
    }
    let admin: Vec<Statement> = statements
        .into_iter()
        .filter(|s| s.property == "adminMetadata")
        .collect();
    let number = ControlNumber {
        number: host.to_string(),
        agency: None,
    };
    replace_property(
        connection,
        subject,
        "adminMetadata",
        &numbered(admin, &number),
    )?;
    Ok(record_changed(tx, InstanceId(host))?)
}

fn relations_of(connection: &Connection, subject: EntityRef) -> Result<Vec<Statement>, StoreError> {
    Ok(read_statements(connection, subject)?
        .into_iter()
        .filter(|s| s.property == "relation")
        .collect())
}

fn exists(connection: &Connection, id: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row("SELECT 1 FROM instances WHERE id = ?1", params![id], |_| {
            Ok(())
        })
        .optional()?
        .is_some())
}

/// The host the stored entry at `position` links, if any.
fn linked_host(
    connection: &Connection,
    part: i64,
    position: usize,
) -> Result<Option<i64>, StoreError> {
    let Ok(entry) = i64::try_from(position) else {
        return Ok(None);
    };
    Ok(connection
        .query_row(
            "SELECT host_id FROM instance_hosts WHERE part_id = ?1 AND entry = ?2",
            params![part, entry],
            |row| row.get(0),
        )
        .optional()?)
}

fn is_linked(connection: &Connection, part: i64, host: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM instance_hosts WHERE part_id = ?1 AND host_id = ?2 LIMIT 1",
            params![part, host],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

const fn instance_ref(id: i64) -> EntityRef {
    EntityRef {
        entity: EntityKind::Instance,
        id,
    }
}

fn read_failure(failure: ReadFailure) -> StoreError {
    match failure {
        ReadFailure::Store(error) => error,
        other => StoreError::Sqlite(other.to_string()),
    }
}
