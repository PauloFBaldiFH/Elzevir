// SPDX-License-Identifier: GPL-3.0-or-later
//! Immutable section versions and selection events (ADR 0025).
#[path = "author_table_verification.rs"]
mod verify;
use elzevir_app::call_number::preview::Version;
use elzevir_app::call_number::versions::{
    Change, Command, History, Impact, Publication, Refusal, Saved,
};
use elzevir_app::call_number::{Managed, System, Tables, Unverified};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::call_number::AuthorTable;
use rusqlite::{OptionalExtension, params};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
pub(crate) use verify::verify;

use crate::{CommandFailed, ElzevirStore, Standing, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;
fn refused(reason: Refusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::AuthorTable(reason))
}

/// Migration 233: adds the declared system when the table lacks it, so that a step run
/// again changes nothing.
pub(crate) fn add_system_column(db: &rusqlite::Connection) -> rusqlite::Result<()> {
    let present: bool = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('author_table_versions')
                         WHERE name = 'system')",
        [],
        |r| r.get(0),
    )?;
    if !present {
        db.execute_batch("ALTER TABLE author_table_versions ADD COLUMN system TEXT;")?;
    }
    Ok(())
}

/// The declared system in column `index`. An identifier this build does not know is an
/// error: reading it as undeclared would hide what the library stated.
fn declared(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Option<System>> {
    let Some(code) = row.get::<_, Option<String>>(index)? else {
        return Ok(None);
    };
    System::parse(&code).map(Some).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            format!("unknown author table system {code}").into(),
        )
    })
}

fn save(tx: &WriteTx<'_>, section: &str, id: i64, record: &Publication) -> Result<(), Failed> {
    let v = &record.version;
    tx.connection()
        .execute(
            "INSERT INTO author_table_versions
 (section,version,format,sha256,content,source,edition,audit_seq,system)
 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                section,
                id,
                v.format(),
                v.sha256(),
                v.content(),
                record.source,
                record.edition,
                tx.audit_seq(),
                record.system.map(System::code)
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

/// Parsed sections by format and digest. Stored content is immutable and its digest is
/// checked on load, so a hit is the same content in any library of this process.
type Parsed = HashMap<(u8, String), Arc<AuthorTable>>;
static PARSED: LazyLock<Mutex<Parsed>> = LazyLock::new(Mutex::default);
/// Enough for the default and 32 named sections plus recent switches.
const PARSED_LIMIT: usize = 40;

fn cached(format: u8, digest: &str) -> Option<Arc<AuthorTable>> {
    // A poisoned cache only costs a fresh parse; content is verified again then.
    let cache = PARSED.lock().ok()?;
    cache.get(&(format, digest.to_owned())).cloned()
}

fn remember(format: u8, digest: &str, table: &Arc<AuthorTable>) {
    // As above: without the cache every read still verifies the stored content.
    if let Ok(mut cache) = PARSED.lock() {
        if cache.len() >= PARSED_LIMIT {
            cache.clear();
        }
        cache.insert((format, digest.to_owned()), Arc::clone(table));
    }
}

/// Selected content of one section, verified against the digest its event selected.
fn selected(
    db: &rusqlite::Connection,
    section: &str,
    version: i64,
    format: Option<u8>,
    digest: Option<&str>,
) -> Result<Result<Arc<AuthorTable>, Unverified>, rusqlite::Error> {
    let (Some(format), Some(digest)) = (format, digest) else {
        return Ok(Err(Unverified));
    };
    if let Some(table) = cached(format, digest) {
        return Ok(Ok(table));
    }
    let content: String = db.query_row(
        "SELECT content FROM author_table_versions WHERE section=?1 AND version=?2",
        params![section, version],
        |r| r.get(0),
    )?;
    let Ok(table) = Version::restore(format, digest, &content) else {
        return Ok(Err(Unverified));
    };
    let table = Arc::new(table);
    remember(format, digest, &table);
    Ok(Ok(table))
}

/// Every managed section's versions, newest first, and latest selection.
pub(crate) fn versions(
    db: &rusqlite::Connection,
) -> Result<std::collections::BTreeMap<String, History>, rusqlite::Error> {
    let mut sections = std::collections::BTreeMap::<String, History>::new();
    let mut latest = db.prepare(
        "SELECT section,revision,version FROM author_table_events e
 WHERE revision=(SELECT max(revision) FROM author_table_events l WHERE l.section=e.section)",
    )?;
    for row in latest.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
        let (section, revision, selected): (String, i64, i64) = row?;
        sections.insert(
            section,
            History {
                revision,
                selected,
                saved: Vec::new(),
            },
        );
    }
    let mut saved = db.prepare(
        "SELECT section,version,sha256,source,edition,system FROM author_table_versions
 ORDER BY section, version DESC",
    )?;
    for row in saved.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Saved {
                version: r.get(1)?,
                sha256: r.get(2)?,
                source: r.get(3)?,
                edition: r.get(4)?,
                system: declared(r, 5)?,
            },
        ))
    })? {
        let (section, version) = row?;
        // A version always has a selection event in the same transaction.
        if let Some(history) = sections.get_mut(&section) {
            history.saved.push(version);
        }
    }
    Ok(sections)
}

/// Every managed section's latest selection, with `file` for the others.
pub(crate) fn resolve(
    db: &rusqlite::Connection,
    file: Option<Arc<AuthorTable>>,
) -> Result<Tables, rusqlite::Error> {
    // One statement reads every latest event, so all sections come from one snapshot.
    // Versions are immutable, so loading their content afterwards keeps that view.
    let mut statement = db.prepare(
        "SELECT e.section,e.revision,e.version,v.format,v.sha256,v.source,v.edition,v.system
 FROM author_table_events e LEFT JOIN author_table_versions v USING(section,version)
 WHERE e.revision=(SELECT max(revision) FROM author_table_events l WHERE l.section=e.section)
 ORDER BY e.section",
    )?;
    let latest = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<u8>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                declared(r, 7)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut tables = Tables::file(file);
    for (section, revision, version, format, sha256, source, edition, system) in latest {
        let table = selected(db, &section, version, format, sha256.as_deref())?;
        let managed = Managed {
            revision,
            version,
            sha256: sha256.unwrap_or_default(),
            source: source.unwrap_or_default(),
            edition: edition.unwrap_or_default(),
            system,
            table,
        };
        tables = tables.with_managed(section, managed);
    }
    Ok(tables)
}
