// SPDX-License-Identifier: GPL-3.0-or-later
//! Immutable section versions and selection events (ADR 0024).
#[path = "author_table_verification.rs"]
mod verify;
use elzevir_app::call_number::preview::Version;
use elzevir_app::call_number::versions::{Change, Command, Impact, Publication, Refusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::call_number::AuthorTable;
use rusqlite::{OptionalExtension, params};
pub(crate) use verify::verify;

use crate::{CommandFailed, ElzevirStore, Standing, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;
fn refused(reason: Refusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::AuthorTable(reason))
}

fn save(tx: &WriteTx<'_>, section: &str, id: i64, record: &Publication) -> Result<(), Failed> {
    let v = &record.version;
    tx.connection()
        .execute(
            "INSERT INTO author_table_versions
 (section,version,format,sha256,content,source,edition,audit_seq)
 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                section,
                id,
                v.format(),
                v.sha256(),
                v.content(),
                record.source,
                record.edition,
                tx.audit_seq()
            ],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

pub(crate) fn apply(tx: &WriteTx<'_>, command: &Command) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    // The generic writer also accepts system jobs. Section changes require a real account.
    let denied = || CommandFailed::Rejected(WriteRefusal::NotPermitted(Permission::Administration));
    let actor = tx.actor().ok_or_else(denied)?;
    if !matches!(
        crate::staff_profiles::standing(db, actor)?,
        Standing::Active(_)
    ) {
        return Err(denied());
    }
    command.check().map_err(refused)?;
    let section = &command.section;
    let current: Option<(i64, i64)> = db
        .query_row(
            "SELECT revision, version FROM author_table_events
         WHERE section = ?1 ORDER BY revision DESC LIMIT 1",
            [section],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    if current.map_or(0, |c| c.0) != command.expected {
        return Err(refused(Refusal::Stale));
    }
    let profiles = crate::catalog_settings::saved_profiles(db).map_err(StoreError::from)?;
    if Impact::review(section, &profiles).map_err(StoreError::from)? != command.impact {
        return Err(refused(Refusal::Stale));
    }
    let revision = command
        .expected
        .checked_add(1)
        .ok_or_else(|| refused(Refusal::Invalid))?;
    let selected = match &command.change {
        Change::Publish { new, baseline } => {
            if let Some(old) = baseline {
                save(tx, section, 0, old)?;
            }
            save(tx, section, revision, new)?;
            revision
        }
        Change::Rollback { version } => {
            if current.is_none_or(|(_, v)| v == *version) {
                return Err(refused(Refusal::Target));
            }
            let (format, digest, content): (u8, String, String) = db
                .query_row(
                    "SELECT format, sha256, content FROM author_table_versions
                 WHERE section = ?1 AND version = ?2",
                    params![section, version],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(StoreError::from)?
                .ok_or_else(|| refused(Refusal::Target))?;
            Version::restore(format, &digest, &content).map_err(|_| refused(Refusal::Corrupt))?;
            *version
        }
    };
    db.execute(
        "INSERT INTO author_table_events(section,revision,version,audit_seq) VALUES (?1,?2,?3,?4)",
        params![section, revision, selected, tx.audit_seq()],
    )
    .map_err(StoreError::from)?;
    Ok(WriteOutput::AuthorTable(revision))
}

/// One committed selection from a single SQLite snapshot.
pub struct ManagedTable {
    /// Latest event, used as the next concurrency precondition.
    pub revision: i64,
    /// Creation revision of the selected content.
    pub version: i64,
    /// Exact validated lookup table.
    pub table: AuthorTable,
}

impl ElzevirStore {
    /// Read a managed section. Only an unmanaged section returns no selection.
    ///
    /// # Errors
    /// Fails on missing referenced content, invalid bytes or a failed database read.
    pub fn managed_author_table(&self, section: &str) -> Result<Option<ManagedTable>, StoreError> {
        self.readers().read(|db| {
            // A broken reference must not make the latest event disappear.
            let result = db
                .query_row(
                    "SELECT e.revision,e.version,v.format,v.sha256,v.content
 FROM author_table_events e LEFT JOIN author_table_versions v USING(section,version)
 WHERE e.section=?1 ORDER BY e.revision DESC LIMIT 1",
                    [section],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get::<_, u8>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                        ))
                    },
                )
                .optional()?;
            result
                .map(|(revision, version, format, digest, content)| {
                    let table = Version::restore(format, &digest, &content)
                        .map_err(|e| StoreError::Serialize(e.to_string()))?;
                    Ok(ManagedTable {
                        revision,
                        version,
                        table,
                    })
                })
                .transpose()
        })
    }
}
