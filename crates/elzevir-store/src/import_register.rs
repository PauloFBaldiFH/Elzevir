// SPDX-License-Identifier: GPL-3.0-or-later
//! The number of an import of records and what the import did to the catalog, which is what
//! undoes it (docs/specs/catalog/undoing-an-import.md, items 1 to 13).

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, ImportOutcome, ImportRecord,
};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::entity_image::EntityImage;
use elzevir_app::import::joint_catalog::Checkpoint;
use elzevir_app::import::register::{
    EMPTIED_AT_ONCE, ImportCommand, ImportSource, ImportStep, ImportUndoRefusal,
};
use elzevir_app::matching::{ItemsDecision, RecordAction, decide};
use elzevir_app::undo::parts;
use elzevir_domain::catalog::{BatchId, InstanceId, ItemId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::record_bin::entity;
use crate::statements::kind_number;
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// The tables of what an import creates that is of no one record, by the kind the register
/// keeps, with the query of the last number each has.
const SHARED: [(&str, &str); 6] = [
    ("hub", "SELECT coalesce(max(id), 0) FROM hubs"),
    ("agent", "SELECT coalesce(max(id), 0) FROM agents"),
    ("subject", "SELECT coalesce(max(id), 0) FROM subjects"),
    ("term", "SELECT coalesce(max(id), 0) FROM terms"),
    (
        "sublocation",
        "SELECT coalesce(max(id), 0) FROM sublocations",
    ),
    ("collection", "SELECT coalesce(max(id), 0) FROM collections"),
];

/// What stands for the selection of a batch whose records are sent one by one, without pages.
pub(crate) const PREPARED: &str = "prepared";

/// Runs a command of an import inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &ImportCommand) -> Result<CatalogOutput, Failed> {
    let step = match command {
        ImportCommand::Open { source, staged, at } => {
            let staged = staged.as_deref().map(|staged| (staged, PREPARED));
            ImportStep::Opened(open(tx, source, staged, 1, at.as_second())?)
        }
        ImportCommand::Close { batch, read, at } => {
            if !going_on(tx.connection(), *batch)? {
                return Err(crate::catalog::refused(CatalogRefusal::NotImporting(
                    *batch,
                )));
            }
            ImportStep::Closed(close(tx.connection(), *batch, *read, at.as_second())?)
        }
        ImportCommand::Undo { batch, at } => {
            ImportStep::Undone(crate::import_undo::undo_slice(tx, *batch, *at)?)
        }
        ImportCommand::Empty { batch, at } => ImportStep::Emptied {
            finished: empty(tx.connection(), *batch, at.as_second())?,
        },
    };
    Ok(CatalogOutput::Import(step))
}

/// Takes away the images and the records read of some blocks of `batch`, dated `at` from the
/// first time on (item 37). Whether none is left.
fn empty(connection: &Connection, batch: BatchId, at: i64) -> Result<bool, Failed> {
    let known = connection
        .execute(
            "UPDATE import_batches SET emptied_at = coalesce(emptied_at, ?2) WHERE batch_id = ?1",
            params![batch.0, at],
        )
        .map_err(StoreError::from)?;
    if known == 0 {
        let unknown = ImportUndoRefusal::Unknown(batch);
        return Err(crate::catalog::refused(CatalogRefusal::ImportUndo(unknown)));
    }
    let gone = connection
        .execute(
            "UPDATE import_batch_rows
             SET before = NULL, after = NULL, source_before = NULL, original_before = NULL
             WHERE batch_id = ?1 AND (instance_id, entity_kind, entity_id) IN (
                 SELECT instance_id, entity_kind, entity_id FROM import_batch_rows
                 WHERE batch_id = ?1 AND before IS NOT NULL LIMIT ?2)",
            params![batch.0, i64::try_from(EMPTIED_AT_ONCE).unwrap_or(i64::MAX)],
        )
        .map_err(StoreError::from)?;
    Ok(gone < EMPTIED_AT_ONCE)
}

/// Gives an import its number.
fn open(
    tx: &WriteTx<'_>,
    source: &ImportSource,
    staged: Option<(&str, &str)>,
    asked: u64,
    at: i64,
) -> Result<BatchId, StoreError> {
    let connection = tx.connection();
    let change = match &source.sha256 {
        Some(sha256) => serde_json::json!({ "import": source, "sha256": sha256 }),
        None => serde_json::json!({ "import": source }),
    };
    // The command line takes the number of a person without an account here: the audit log
    // keeps it, and the register, which names accounts only, says nobody.
    connection.execute(
        "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
         VALUES ('imports', ?1, (SELECT id FROM staff_accounts WHERE id = ?2), ?3, ?4)",
        params![change.to_string(), tx.actor(), at, count(asked)],
    )?;
    let batch = connection.last_insert_rowid();
    connection.execute(
        "INSERT INTO import_batches (batch_id, way, name, origin, staged, selection)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            batch,
            source.way.code(),
            source.name,
            source.origin,
            staged.map(|(staged, _)| staged),
            staged.map(|(_, selection)| selection)
        ],
    )?;
    Ok(BatchId(batch))
}

/// A count as the register keeps it, which has at least one.
fn count(records: u64) -> i64 {
    i64::try_from(records).unwrap_or(i64::MAX).max(1)
}

/// The number of the import that writes `records` at once, or by `pages`, of which the first
/// takes it.
pub(crate) fn open_pages(
    tx: &WriteTx<'_>,
    source: &ImportSource,
    pages: Option<&Checkpoint>,
    records: usize,
) -> Result<BatchId, StoreError> {
    let going_on = match pages {
        None => None,
        Some(pages) => by_pages(tx.connection(), pages)?,
    };
    if let Some(batch) = going_on {
        return Ok(BatchId(batch));
    }
    let staged = pages.map(|pages| (pages.batch.as_str(), pages.selection.as_str()));
    open(tx, source, staged, whole(pages, records), entered_at(tx)?)
}

/// The import whose pages `pages` goes on with, when an earlier page began it.
pub(crate) fn by_pages(
    connection: &Connection,
    pages: &Checkpoint,
) -> Result<Option<i64>, StoreError> {
    Ok(connection
        .query_row_cached(
            "SELECT i.batch_id FROM import_batches i
             JOIN operation_batches b ON b.id = i.batch_id
             WHERE i.staged = ?1 AND i.selection = ?2 AND b.finished_at IS NULL
               AND b.undone_at IS NULL",
            params![pages.batch, pages.selection],
            |row| row.get(0),
        )
        .optional()?)
}

/// How many records the whole import has.
fn whole(pages: Option<&Checkpoint>, records: usize) -> u64 {
    u64::try_from(pages.map_or(records, |pages| pages.page.total)).unwrap_or(u64::MAX)
}

/// Ends the import that wrote `records` at once, or by `pages` when this is the last one.
pub(crate) fn close_pages(
    tx: &WriteTx<'_>,
    batch: BatchId,
    pages: Option<&Checkpoint>,
    records: usize,
) -> Result<(), StoreError> {
    if pages.is_none_or(|pages| pages.page.end >= pages.page.total) {
        let asked = whole(pages, records);
        close(tx.connection(), batch, asked, entered_at(tx)?)?;
    }
    Ok(())
}

/// Whether `batch` is an import that has not ended nor been undone.
fn going_on(connection: &Connection, batch: BatchId) -> Result<bool, StoreError> {
    Ok(connection.query_row_cached(
        "SELECT EXISTS (SELECT 1 FROM import_batches i
                        JOIN operation_batches b ON b.id = i.batch_id
                        WHERE b.id = ?1 AND b.finished_at IS NULL AND b.undone_at IS NULL)",
        params![batch.0],
        |row| row.get(0),
    )?)
}

/// Ends an import; one that entered nothing leaves no batch (item 4).
fn close(
    connection: &Connection,
    batch: BatchId,
    read: u64,
    at: i64,
) -> Result<Option<BatchId>, StoreError> {
    let gone = connection.execute(
        "DELETE FROM operation_batches
         WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM import_batch_rows WHERE batch_id = ?1)",
        params![batch.0],
    )?;
    if gone > 0 {
        return Ok(None);
    }
    connection.execute(
        "UPDATE operation_batches SET asked = ?2, finished_at = max(?3, started_at)
         WHERE id = ?1",
        params![batch.0, count(read), at],
    )?;
    Ok(Some(batch))
}

/// A block as it was before the import wrote on it, and of an Instance the records it had
/// been read from.
struct Kept {
    image: EntityImage,
    source: Option<Vec<u8>>,
    original: Option<Vec<u8>>,
}

/// The catalog before a record of an import is written.
pub(crate) struct Before {
    batch: BatchId,
    /// The last number of each of [`SHARED`].
    last: [i64; SHARED.len()],
    /// What the record may write over.
    kept: Vec<(EntityRef, Kept)>,
}

/// The import `command` writes a record of, and the record with its matching.
fn importing(command: &CatalogCommand) -> Option<(BatchId, Option<&ImportRecord>)> {
    match command {
        CatalogCommand::AddRecord(record) => Some((record.instance.import?, None)),
        CatalogCommand::ImportRecord(import) => {
            Some((import.record.instance.import?, Some(import)))
        }
        _ => None,
    }
}

/// What has to be known before `command` writes a record of a numbered import; none for any
/// other command.
pub(crate) fn before(tx: &WriteTx<'_>, command: &CatalogCommand) -> Result<Option<Before>, Failed> {
    let Some((batch, import)) = importing(command) else {
        return Ok(None);
    };
    let connection = tx.connection();
    if !going_on(connection, batch)? {
        return Err(crate::catalog::refused(CatalogRefusal::NotImporting(batch)));
    }
    let kept = match import {
        Some(import) => written_over(connection, import)?,
        None => Vec::new(),
    };
    Ok(Some(Before {
        batch,
        last: last_numbers(connection)?,
        kept,
    }))
}

fn last_numbers(connection: &Connection) -> Result<[i64; SHARED.len()], StoreError> {
    let mut last = [0; SHARED.len()];
    for (place, (_, query)) in last.iter_mut().zip(SHARED) {
        *place = connection.query_row_cached(query, [], |row| row.get(0))?;
    }
    Ok(last)
}

/// What a record that replaces may write over: the one Instance the review found, with its
/// Work, and the Items that have its barcodes. Without a review nothing is replaced
/// ([`crate::matching::import_record`] refuses it).
fn written_over(
    connection: &Connection,
    import: &ImportRecord,
) -> Result<Vec<(EntityRef, Kept)>, StoreError> {
    let Some([instance]) = import
        .record
        .instance
        .reviewed
        .as_deref()
        .map(|scope| scope.candidates.as_slice())
    else {
        return Ok(Vec::new());
    };
    let decision = decide(&import.matching, true);
    let mut blocks = Vec::new();
    if decision.record == RecordAction::Replace {
        let work: Option<i64> = connection
            .query_row_cached(
                "SELECT work_id FROM instances WHERE id = ?1",
                params![instance.0],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(work) = work {
            blocks.push(entity(EntityKind::Work, work));
            blocks.push(entity(EntityKind::Instance, instance.0));
        }
    }
    if decision.items == ItemsDecision::Replace {
        for item in import.record.items.entries() {
            if let Some(barcode) = item.barcode()
                && let Some((item, _)) = crate::matching::item_by_barcode(connection, barcode)?
            {
                blocks.push(entity(EntityKind::Item, item.0));
            }
        }
    }
    blocks
        .into_iter()
        .map(|block| Ok((block, kept(connection, block)?)))
        .collect()
}

fn kept(connection: &Connection, block: EntityRef) -> Result<Kept, StoreError> {
    let read = |query| -> Result<Option<Vec<u8>>, StoreError> {
        if block.entity != EntityKind::Instance {
            return Ok(None);
        }
        Ok(connection
            .query_row_cached(query, params![block.id], |row| row.get(0))
            .optional()?)
    };
    Ok(Kept {
        image: crate::record_bin::whole_now(connection, block)?,
        source: read("SELECT record FROM source_records WHERE instance_id = ?1")?,
        original: read("SELECT original FROM original_records WHERE instance_id = ?1")?,
    })
}

/// Keeps what the record of `before` did, as `output` says.
pub(crate) fn keep(
    tx: &WriteTx<'_>,
    before: Before,
    output: &WriteOutput,
) -> Result<(), StoreError> {
    let connection = tx.connection();
    let (instance, created, items) = match output {
        WriteOutput::Catalog(CatalogOutput::Record {
            instance, items, ..
        }) => (*instance, true, items),
        WriteOutput::Catalog(CatalogOutput::Imported(outcome)) => match outcome {
            ImportOutcome::Created {
                instance, items, ..
            } => (*instance, true, &items.added),
            ImportOutcome::Replaced { instance, items }
            | ImportOutcome::Matched { instance, items } => (*instance, false, &items.added),
            ImportOutcome::Skipped => return Ok(()),
        },
        _ => return Ok(()),
    };
    let record = Record {
        tx,
        batch: before.batch,
        instance,
    };
    if created {
        let work = connection.query_row_cached(
            "SELECT work_id FROM instances WHERE id = ?1",
            params![instance.0],
            |row| row.get(0),
        )?;
        record.created(EntityKind::Work, work)?;
        record.created(EntityKind::Instance, instance.0)?;
    }
    for item in items {
        record.created(EntityKind::Item, item.0)?;
    }
    for (block, kept) in before.kept {
        record.changed(block, &kept)?;
    }
    made(connection, before.batch, &before.last)?;
    Ok(())
}

/// Notes an Item the import added to `instance` outside the command of a record.
pub(crate) fn added_item(
    tx: &WriteTx<'_>,
    batch: BatchId,
    instance: InstanceId,
    item: ItemId,
) -> Result<(), StoreError> {
    let record = Record {
        tx,
        batch,
        instance,
    };
    record.created(EntityKind::Item, item.0)
}

/// Notes that the import only gave `block`, of the stored record `instance`, the number it
/// has where it came from (item 10).
pub(crate) fn bound(
    tx: &WriteTx<'_>,
    batch: BatchId,
    instance: InstanceId,
    block: EntityRef,
) -> Result<(), StoreError> {
    let record = Record {
        tx,
        batch,
        instance,
    };
    record.write(block, false, None)
}

/// When the command being written was entered in the audit log.
pub(crate) fn entered_at(tx: &WriteTx<'_>) -> Result<i64, StoreError> {
    Ok(tx.connection().query_row_cached(
        "SELECT unixepoch(at) FROM audit_log WHERE seq = ?1",
        params![tx.audit_seq()],
        |row| row.get(0),
    )?)
}

/// Keeps what has a number after `last`: only this transaction writes, so it is all of it.
fn made(
    connection: &Connection,
    batch: BatchId,
    last: &[i64; SHARED.len()],
) -> Result<(), StoreError> {
    let now = last_numbers(connection)?;
    for (((kind, _), last), now) in SHARED.iter().zip(last).zip(now) {
        if now <= *last {
            continue;
        }
        let table = match *kind {
            "hub" => "hubs",
            "agent" => "agents",
            "subject" => "subjects",
            "term" => "terms",
            "sublocation" => "sublocations",
            _ => "collections",
        };
        connection.execute_cached(
            &format!(
                "INSERT OR IGNORE INTO import_batch_made (batch_id, kind, made_id)
                 SELECT ?1, ?2, id FROM {table} WHERE id > ?3"
            ),
            params![batch.0, kind, last],
        )?;
    }
    Ok(())
}

/// The record of the file being written: its Instance.
struct Record<'a, 'tx> {
    tx: &'a WriteTx<'tx>,
    batch: BatchId,
    instance: InstanceId,
}

impl Record<'_, '_> {
    fn created(&self, kind: EntityKind, id: i64) -> Result<(), StoreError> {
        self.write(entity(kind, id), true, None)
    }

    /// Keeps the images of a block the record wrote over, when anything of it changed.
    fn changed(&self, block: EntityRef, before: &Kept) -> Result<(), StoreError> {
        let after = crate::record_bin::whole_now(self.tx.connection(), block)?;
        let differs = parts(&before.image, &after).is_some_and(|parts| !parts.is_empty());
        if block.entity == EntityKind::Item && !differs {
            return Ok(());
        }
        self.write(block, false, Some((before, &after)))
    }

    /// Writes the row of a block. What the import created stays so however often the file
    /// brings it, and of what it changed twice the first image before stays with the last
    /// one after (item 12).
    fn write(
        &self,
        block: EntityRef,
        created: bool,
        images: Option<(&Kept, &EntityImage)>,
    ) -> Result<(), StoreError> {
        let connection = self.tx.connection();
        let new: bool = !connection.query_row_cached(
            "SELECT EXISTS (SELECT 1 FROM import_batch_rows
                            WHERE batch_id = ?1 AND instance_id = ?2)",
            params![self.batch.0, self.instance.0],
            |row| row.get::<_, bool>(0),
        )?;
        let texts = images
            .map(|(before, after)| Ok::<_, StoreError>((before.image.encode()?, after.encode()?)))
            .transpose()?;
        connection.execute_cached(
            "INSERT INTO import_batch_rows (batch_id, instance_id, entity_kind, entity_id,
                 created, audit_seq, before, after, source_before, original_before)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT DO UPDATE SET
                 audit_seq = excluded.audit_seq,
                 after = iif(created, NULL, coalesce(excluded.after, after)),
                 before = iif(created, NULL, coalesce(before, excluded.before)),
                 source_before = iif(before IS NULL, excluded.source_before, source_before),
                 original_before =
                     iif(before IS NULL, excluded.original_before, original_before)",
            params![
                self.batch.0,
                self.instance.0,
                kind_number(block.entity),
                block.id,
                created,
                self.tx.audit_seq(),
                texts.as_ref().map(|(before, _)| before),
                texts.as_ref().map(|(_, after)| after),
                images.and_then(|(before, _)| before.source.as_ref()),
                images.and_then(|(before, _)| before.original.as_ref()),
            ],
        )?;
        if new {
            connection.execute_cached(
                "UPDATE operation_batches SET changed = changed + 1 WHERE id = ?1",
                params![self.batch.0],
            )?;
        }
        Ok(())
    }
}

/// Takes away what the imports keep of the blocks of one kind that `deletion` had, before
/// they go for good (item 13).
pub(crate) fn forget(
    connection: &Connection,
    kind: EntityKind,
    deleted: &str,
    deletion: i64,
) -> rusqlite::Result<()> {
    connection.execute(
        &format!(
            "DELETE FROM import_batch_rows
             WHERE entity_kind = ?2
               AND entity_id IN (SELECT id FROM {deleted}
                                 WHERE audit_seq = ?1 AND image IS NOT NULL
                                   AND purged_at IS NULL)"
        ),
        params![deletion, kind_number(kind)],
    )?;
    Ok(())
}
