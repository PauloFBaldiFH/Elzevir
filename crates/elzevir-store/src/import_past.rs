// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screens of the imports already made read
//! (docs/specs/catalog/undoing-an-import.md, items 28 to 32).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::description::whole_title;
use elzevir_app::import::batches::MatchedRecord;
use elzevir_app::import::past::{
    IMPORT_PAGE, ImportLine, ImportView, ImportedLeft, LEFT_PAGE, LeftRecords, PastImportReader,
    SameFile, UnfinishedImport, WouldUndo,
};
use elzevir_app::import::register::{ImportSource, ImportWay};
use elzevir_app::import::undoing::ImportObstacle;
use elzevir_domain::catalog::{BatchId, InstanceId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::cached::CachedStatements;
use crate::import_undo::{WAITS, WENT, would_undo};
use crate::recipe_confirm::count as counted;
use crate::record_batches_read::{count, family, moment, unread};
use crate::statements::read_statements;
use crate::{ElzevirStore, StoreError};

impl PastImportReader for ElzevirStore {
    fn past_imports(&self, page: usize) -> Result<(Vec<ImportLine>, usize), CatalogReadError> {
        self.readers().read(|c| listed(c, page)).map_err(unread)
    }

    fn past_import(
        &self,
        batch: BatchId,
        page: usize,
    ) -> Result<Option<ImportView>, CatalogReadError> {
        self.readers()
            .read(|c| view(c, batch, page))
            .map_err(unread)
    }

    fn would_undo_import(&self, batch: BatchId) -> Result<WouldUndo, CatalogReadError> {
        self.readers()
            .read(|c| {
                let found = would_undo(c, batch)?;
                Ok::<_, StoreError>(WouldUndo {
                    gone: found.gone,
                    restored: found.restored,
                    left: left_of(c, found.left)?,
                })
            })
            .map_err(unread)
    }

    fn kept_imports(&self, until: Date) -> Result<Vec<BatchId>, CatalogReadError> {
        self.readers().read(|c| kept(c, until)).map_err(unread)
    }
}

/// The imports that began up to the day `until` and were not emptied, but for the ones undone
/// that keep no image: nothing of theirs is left to take.
fn kept(connection: &Connection, until: Date) -> Result<Vec<BatchId>, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT i.batch_id FROM import_batches i JOIN operation_batches b ON b.id = i.batch_id
             WHERE date(b.started_at, 'unixepoch') <= ?1
               AND CASE WHEN b.undone_at IS NULL AND i.emptied_at IS NULL THEN 1
                        ELSE EXISTS (SELECT 1 FROM import_batch_rows r
                                     WHERE r.batch_id = i.batch_id AND r.before IS NOT NULL) END
             ORDER BY i.batch_id",
        )?
        .query_map([until.to_string()], |row| Ok(BatchId(row.get(0)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

impl ElzevirStore {
    /// The staged sets whose last confirmed import has more to write, with the titles written
    /// and the titles there are. One that was undone has nothing to go on with.
    ///
    /// # Errors
    ///
    /// Storage failures.
    pub fn unfinished_imports(&self) -> Result<BTreeMap<String, (u64, u64)>, StoreError> {
        self.readers()
            .read(|c| {
                c.prepare(
                    "SELECT r.staged, r.committed, r.total FROM recipe_confirmations r
                     WHERE r.state <> 'done'
                       AND r.id = (SELECT max(id) FROM recipe_confirmations
                                   WHERE staged = r.staged)
                       AND NOT EXISTS (SELECT 1 FROM import_batches i
                                       JOIN operation_batches b ON b.id = i.batch_id
                                       WHERE i.staged = r.staged AND i.selection = r.selection
                                         AND b.undone_at IS NOT NULL)",
                )?
                .query_map([], |row| {
                    let far = (counted(row, 1)?, counted(row, 2)?);
                    Ok((row.get(0)?, far))
                })?
                .collect::<Result<_, rusqlite::Error>>()
            })
            .map_err(StoreError::from)
    }
}

/// The import that took the records of a prepared batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedImport {
    /// Its number.
    pub batch: BatchId,
    /// Records it created or wrote over.
    pub entered: u64,
    /// Whether it was undone.
    pub undone: bool,
}

fn staged_import(c: &Connection, staged: &str) -> Result<Option<StagedImport>, StoreError> {
    Ok(c.query_row_cached(
        "SELECT i.batch_id, b.undone_at IS NOT NULL,
                (SELECT count(DISTINCT r.instance_id) FROM import_batch_rows r
                 WHERE r.batch_id = i.batch_id)
         FROM import_batches i JOIN operation_batches b ON b.id = i.batch_id
         WHERE i.staged = ?1 AND i.selection = ?2 ORDER BY i.batch_id DESC LIMIT 1",
        params![staged, crate::import_register::PREPARED],
        |row| {
            Ok(StagedImport {
                batch: BatchId(row.get(0)?),
                undone: row.get(1)?,
                entered: counted(row, 2)?,
            })
        },
    )
    .optional()?)
}

/// [`ElzevirStore::staged_import`] for the command line, which opens no store to ask it.
///
/// # Errors
///
/// Storage failures.
pub fn cli_staged_import(
    path: &std::path::Path,
    staged: &str,
) -> Result<Option<StagedImport>, StoreError> {
    if !path.exists() {
        return Ok(None);
    }
    staged_import(&crate::schema::open_reader(path)?, staged)
}

impl ElzevirStore {
    /// The last import that took the records of the prepared batch `staged`. One made before
    /// imports noted their batch is not found.
    ///
    /// # Errors
    ///
    /// Storage failures.
    pub fn staged_import(&self, staged: &str) -> Result<Option<StagedImport>, StoreError> {
        self.readers().read(|c| staged_import(c, staged))
    }
}

fn import_of_file(c: &Connection, sha256: &str) -> Result<Option<SameFile>, StoreError> {
    let found: Option<(i64, i64, u32)> = c
        .query_row_cached(
            "SELECT b.id, b.started_at, b.changed
             FROM import_batches i JOIN operation_batches b ON b.id = i.batch_id
             WHERE b.undone_at IS NULL AND json_extract(b.change, '$.sha256') = ?1
             ORDER BY b.id DESC LIMIT 1",
            [sha256],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((batch, started, changed)) = found else {
        return Ok(None);
    };
    Ok(Some(SameFile {
        batch: BatchId(batch),
        started: moment(started)?,
        changed: count(changed),
    }))
}

/// [`ElzevirStore::import_of_file`] for the command line, which opens no store to ask it.
///
/// # Errors
///
/// Storage failures.
pub fn cli_import_of_file(
    path: &std::path::Path,
    sha256: &str,
) -> Result<Option<SameFile>, StoreError> {
    if !path.exists() {
        return Ok(None);
    }
    import_of_file(&crate::schema::open_reader(path)?, sha256)
}

impl ElzevirStore {
    /// The last import of the file with this SHA-256 that was not undone. One made before
    /// imports noted what they took is not found (docs/specs/catalog/import.md, item 16).
    ///
    /// # Errors
    ///
    /// Storage failures.
    pub fn import_of_file(&self, sha256: &str) -> Result<Option<SameFile>, StoreError> {
        self.readers().read(|c| import_of_file(c, sha256))
    }

    /// The stored records `instances` as the review of an import names them
    /// (docs/specs/catalog/record-matching.md, item 8a).
    ///
    /// # Errors
    ///
    /// Storage failures.
    pub fn matched_records(
        &self,
        instances: impl IntoIterator<Item = InstanceId>,
    ) -> Result<BTreeMap<i64, MatchedRecord>, StoreError> {
        let instances: BTreeSet<i64> = instances.into_iter().map(|instance| instance.0).collect();
        self.readers().read(|c| {
            let mut found = BTreeMap::new();
            for id in instances {
                let row = c
                    .query_row_cached(
                        "SELECT i.title, i.date, w.id, w.hub_id
                         FROM instances i JOIN works w ON w.id = i.work_id WHERE i.id = ?1",
                        [id],
                        |row| {
                            Ok(MatchedRecord {
                                title: row.get(0)?,
                                date: row.get(1)?,
                                family: family(row.get(2)?, row.get(3)?),
                            })
                        },
                    )
                    .optional()?;
                let Some(mut record) = row else { continue };
                let entity = EntityRef {
                    entity: EntityKind::Instance,
                    id,
                };
                if let Some(whole) = whole_title(&read_statements(c, entity)?) {
                    record.title = whole;
                }
                found.insert(id, record);
            }
            Ok(found)
        })
    }
}

/// The columns [`stored`] reads.
const IMPORTS: &str = "SELECT b.id, i.way, i.name, i.origin, coalesce(a.login, ''), b.started_at,
            b.finished_at, b.asked, b.changed, b.undone_at, coalesce(u.login, ''), i.emptied_at,
            r.staged, r.actor, r.committed, r.total
     FROM operation_batches b JOIN import_batches i ON i.batch_id = b.id
     LEFT JOIN recipe_confirmations r ON b.undone_at IS NULL AND r.state <> 'done'
         AND r.id = (SELECT max(c.id) FROM recipe_confirmations c
                     WHERE c.staged = i.staged AND c.selection = i.selection)
     LEFT JOIN staff_accounts a ON a.id = b.author_id
     LEFT JOIN staff_accounts u ON u.id = b.undone_by";

/// A row of the register as it is stored: its times are Unix seconds.
struct Stored {
    batch: BatchId,
    way: String,
    name: Option<String>,
    origin: Option<String>,
    author: String,
    started: i64,
    finished: Option<i64>,
    read: u32,
    changed: u32,
    undone: Option<i64>,
    undone_by: String,
    emptied: Option<i64>,
    unfinished: Option<UnfinishedImport>,
}

fn stored(row: &Row<'_>) -> rusqlite::Result<Stored> {
    let staged: Option<String> = row.get(12)?;
    let unfinished = staged
        .map(|staged| {
            Ok::<_, rusqlite::Error>(UnfinishedImport {
                staged,
                actor: row.get(13)?,
                done: counted(row, 14)?,
                of: counted(row, 15)?,
            })
        })
        .transpose()?;
    Ok(Stored {
        batch: BatchId(row.get(0)?),
        way: row.get(1)?,
        name: row.get(2)?,
        origin: row.get(3)?,
        author: row.get(4)?,
        started: row.get(5)?,
        finished: row.get(6)?,
        read: row.get(7)?,
        changed: row.get(8)?,
        undone: row.get(9)?,
        undone_by: row.get(10)?,
        emptied: row.get(11)?,
        unfinished,
    })
}

fn line(row: Stored) -> Result<ImportLine, StoreError> {
    let way = ImportWay::from_code(&row.way)
        .ok_or_else(|| StoreError::Serialize(format!("an import by {}", row.way)))?;
    Ok(ImportLine {
        batch: row.batch,
        source: ImportSource {
            way,
            name: row.name,
            origin: row.origin,
            sha256: None,
        },
        author: row.author,
        started: moment(row.started)?,
        finished: row.finished.map(moment).transpose()?,
        read: count(row.read),
        changed: count(row.changed),
        undone: match row.undone {
            Some(second) => Some((moment(second)?, row.undone_by)),
            None => None,
        },
        emptied: row.emptied.map(moment).transpose()?,
        unfinished: row.unfinished,
    })
}

/// The imports of one page of the list, the newest first, and how many there are.
fn listed(connection: &Connection, page: usize) -> Result<(Vec<ImportLine>, usize), StoreError> {
    let total: u32 =
        connection.query_row_cached("SELECT count(*) FROM import_batches", [], |row| row.get(0))?;
    let rows = connection
        .prepare_cached(&format!("{IMPORTS} ORDER BY b.id DESC LIMIT ?1 OFFSET ?2"))?
        .query_map(window(page, IMPORT_PAGE), stored)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let lines = rows.into_iter().map(line).collect::<Result<_, _>>()?;
    Ok((lines, count(total)))
}

/// How many rows page `page`, from 1, takes, and how many come before it.
fn window(page: usize, size: usize) -> [i64; 2] {
    let before = page.saturating_sub(1).saturating_mul(size);
    [size, before].map(|number| i64::try_from(number).unwrap_or(i64::MAX))
}

fn view(
    connection: &Connection,
    batch: BatchId,
    page: usize,
) -> Result<Option<ImportView>, StoreError> {
    let Some(row) = connection
        .query_row_cached(&format!("{IMPORTS} WHERE b.id = ?1"), [batch.0], stored)
        .optional()?
    else {
        return Ok(None);
    };
    // Each record once, whatever the blocks of it: all of them have one state.
    let (created, written_over, waiting, back): (u32, u32, u32, u32) = connection
        .query_row_cached(
            "SELECT count(*) FILTER (WHERE made), count(*) FILTER (WHERE NOT made),
                    count(*) FILTER (WHERE state = ?2), count(*) FILTER (WHERE state = ?3)
             FROM (SELECT max(entity_kind = 3 AND created) AS made, max(state) AS state
                   FROM import_batch_rows WHERE batch_id = ?1 GROUP BY instance_id)",
            params![batch.0, WAITS, WENT],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    let counts = connection
        .prepare_cached(
            "SELECT obstacle, count(DISTINCT instance_id) AS records FROM import_batch_rows
             WHERE batch_id = ?1 AND obstacle IS NOT NULL
             GROUP BY obstacle ORDER BY records DESC, obstacle",
        )?
        .query_map([batch.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, u32)>>>()?;
    let [size, before] = window(page, LEFT_PAGE);
    let shown = connection
        .prepare_cached(
            "SELECT DISTINCT instance_id, obstacle FROM import_batch_rows
             WHERE batch_id = ?1 AND obstacle IS NOT NULL
             ORDER BY state DESC, instance_id LIMIT ?2 OFFSET ?3",
        )?
        .query_map(params![batch.0, size, before], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
    Ok(Some(ImportView {
        line: line(row)?,
        created: count(created),
        written_over: count(written_over),
        waiting: count(waiting),
        back: count(back),
        left: LeftRecords {
            counts: counts
                .into_iter()
                .map(|(name, records)| Ok((obstacle(&name)?, count(records))))
                .collect::<Result<_, StoreError>>()?,
            shown: shown
                .into_iter()
                .map(|(id, name)| named(connection, InstanceId(id), obstacle(&name)?))
                .collect::<Result<_, _>>()?,
        },
    }))
}

fn obstacle(name: &str) -> Result<ImportObstacle, StoreError> {
    ImportObstacle::from_name(name)
        .ok_or_else(|| StoreError::Serialize(format!("a record left because of {name}")))
}

/// How many of `left` for each reason, and the first ones by name.
fn left_of(
    connection: &Connection,
    mut left: Vec<(InstanceId, ImportObstacle)>,
) -> Result<LeftRecords, StoreError> {
    let mut counts: BTreeMap<String, (ImportObstacle, usize)> = BTreeMap::new();
    for (_, why) in &left {
        counts.entry(why.name()).or_insert((*why, 0)).1 += 1;
    }
    let mut counts: Vec<_> = counts.into_values().collect();
    counts.sort_by_key(|(_, records)| std::cmp::Reverse(*records));
    left.sort_by_key(|(instance, _)| instance.0);
    left.truncate(LEFT_PAGE);
    let shown = left
        .into_iter()
        .map(|(instance, why)| named(connection, instance, why))
        .collect::<Result<_, _>>()?;
    Ok(LeftRecords { counts, shown })
}

/// A record with its title and its place, when it is in the catalog.
fn named(
    connection: &Connection,
    instance: InstanceId,
    obstacle: ImportObstacle,
) -> Result<ImportedLeft, StoreError> {
    let (title, family) = connection
        .query_row_cached(
            "SELECT i.title, w.id, w.hub_id FROM instances i JOIN works w ON w.id = i.work_id
             WHERE i.id = ?1",
            params![instance.0],
            |row| Ok((row.get(0)?, family(row.get(1)?, row.get(2)?))),
        )
        .optional()?
        .unzip();
    Ok(ImportedLeft {
        instance,
        title,
        family,
        obstacle,
    })
}
