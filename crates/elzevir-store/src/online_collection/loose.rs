// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of packages without a record that show in the public search
//! (docs/specs/acquisitions/electronic-resources.md, section 12).

use elzevir_app::online_collection::access::HeldTitle;
use elzevir_app::online_collection::packages::PackageId;
use elzevir_app::online_collection::title_search::{
    LooseTitle, LooseTitleDocuments, REINDEX_LOOSE_TITLES,
};
use elzevir_app::online_collection::titles::{TitleCommand, TitleId};
use elzevir_app::online_collection::{OnlineCommand, OnlineOutput};
use elzevir_app::search::SearchError;
use elzevir_domain::catalog::InstanceId;
use rusqlite::Connection;

use super::access;
use crate::cached::CachedStatements as _;
use crate::{ElzevirStore, StoreError, WriteTx};

/// Whether the titles of the package show without a record.
pub(super) fn is_shown(connection: &Connection, package: PackageId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM online_shown_packages WHERE package_id = ?1")?
        .exists([package.0])
}

/// Shows them from now on, or no more.
pub(super) fn say_shown(
    connection: &Connection,
    package: PackageId,
    shown: bool,
) -> rusqlite::Result<()> {
    let sql = if shown {
        "INSERT OR IGNORE INTO online_shown_packages (package_id) VALUES (?1)"
    } else {
        "DELETE FROM online_shown_packages WHERE package_id = ?1"
    };
    connection.execute_cached(sql, [package.0]).map(drop)
}

/// Has the index built again after what `command` did, when it may hold something else now.
pub(super) fn announce_after(
    tx: &WriteTx<'_>,
    command: &OnlineCommand,
    output: &OnlineOutput,
) -> Result<(), StoreError> {
    let turned = match (command, output) {
        (OnlineCommand::Package(_), _) => true,
        // A file is worth one round at its end, not one for each slice.
        (
            OnlineCommand::Titles(
                TitleCommand::Apply { .. }
                | TitleCommand::LookAgain { .. }
                | TitleCommand::Tie { .. },
            ),
            OnlineOutput::Titles(done),
        ) => done.is_finished && is_shown(tx.connection(), done.package)?,
        _ => false,
    };
    if turned {
        announce(tx)?;
    }
    Ok(())
}

/// Has the index built again when `instance`, about to be deleted, leaves a title of a
/// package that shows them without a record.
pub(crate) fn announce_deletion(tx: &WriteTx<'_>, instance: InstanceId) -> Result<(), StoreError> {
    let leaves = tx
        .connection()
        .prepare_cached(
            "SELECT 1 FROM online_titles t
             JOIN online_shown_packages s ON s.package_id = t.package_id
             WHERE t.instance_id = ?1",
        )?
        .exists([instance.0])?;
    if leaves {
        announce(tx)?;
    }
    Ok(())
}

fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    tx.emit_effect(REINDEX_LOOSE_TITLES, &serde_json::json!({}))
}

/// Those of `ids`, in that order, that have no record and whose package shows them.
pub(super) fn held(connection: &Connection, ids: &[TitleId]) -> rusqlite::Result<Vec<HeldTitle>> {
    let mut held = Vec::with_capacity(ids.len());
    for id in ids {
        held.extend(access::held_loose(connection, *id)?);
    }
    Ok(held)
}

impl LooseTitleDocuments for ElzevirStore {
    fn loose_title_documents(&self) -> Result<Vec<LooseTitle>, SearchError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached(
                        "SELECT t.id, t.listed ->> 'title',
                                t.print_number || ' ' || t.online_number || ' '
                                    || (t.listed ->> 'author')
                         FROM online_titles t
                         JOIN online_shown_packages s ON s.package_id = t.package_id
                         JOIN online_packages k ON k.id = t.package_id AND k.in_use = 1
                         WHERE t.instance_id IS NULL
                         ORDER BY t.id",
                    )?
                    .query_map([], |row| {
                        Ok(LooseTitle {
                            id: TitleId(row.get(0)?),
                            name: row.get(1)?,
                            others: row.get(2)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error: rusqlite::Error| SearchError(error.to_string()))
    }
}
