// SPDX-License-Identifier: GPL-3.0-or-later
//! Label batches read for the Batches tab and the batch screen
//! (docs/specs/catalog/labels.md, items 57 and 58).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::label_batches::{
    BatchEntry, BatchPage, BatchSummary, EntryId, LabelBatchCommand, LabelBatchError, LabelBatchId,
    LabelBatchOutput, LabelBatches, PAGE_SIZE, pages,
};
use elzevir_app::label_printing::PrintDefaults;
use elzevir_app::print_settings::{DesignId, SheetId};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::ItemId;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, SubmitError};

/// A batch with its entry count and the logins of who created and last changed it.
const BATCH: &str = "SELECT b.id, b.description,
        (SELECT count(*) FROM label_batch_entries e WHERE e.batch_id = b.id),
        b.changed_at, changed.login, b.created_at, created.login
    FROM label_batches b
    LEFT JOIN staff_accounts changed ON changed.id = b.changed_by
    LEFT JOIN staff_accounts created ON created.id = b.created_by";

/// The entries of a batch in order, with what the screen shows of each Item.
const ENTRIES: &str = "SELECT e.id, e.item_id, n.title, i.call_number, i.barcode, p.name, r.name
    FROM label_batch_entries e
    JOIN items i ON i.id = e.item_id
    JOIN instances n ON n.id = i.instance_id
    LEFT JOIN circulation_policies p ON p.id = i.policy_id
    LEFT JOIN branches r ON r.id = i.home_branch
    WHERE e.batch_id = ?1
    ORDER BY e.position, e.id
    LIMIT ?2 OFFSET ?3";

fn summary(row: &Row<'_>) -> Result<BatchSummary, rusqlite::Error> {
    let entries: i64 = row.get(2)?;
    Ok(BatchSummary {
        id: LabelBatchId(row.get(0)?),
        description: row.get(1)?,
        entries: usize::try_from(entries).unwrap_or_default(),
        changed_at: row.get(3)?,
        changed_by: row.get(4)?,
    })
}

fn read_batches(connection: &Connection) -> Result<Vec<BatchSummary>, rusqlite::Error> {
    connection
        .prepare(&format!("{BATCH} ORDER BY b.id DESC"))?
        .query_map([], summary)?
        .collect()
}

fn read_batch(
    connection: &Connection,
    id: LabelBatchId,
    page: usize,
) -> Result<Option<BatchPage>, rusqlite::Error> {
    let found = connection
        .query_row(&format!("{BATCH} WHERE b.id = ?1"), params![id.0], |row| {
            Ok((summary(row)?, row.get(5)?, row.get(6)?))
        })
        .optional()?;
    let Some((batch, created_at, created_by)) = found else {
        return Ok(None);
    };
    let page = page.clamp(1, pages(batch.entries));
    let skipped = (page - 1) * PAGE_SIZE;
    let limit = i64::try_from(PAGE_SIZE).unwrap_or(i64::MAX);
    let offset = i64::try_from(skipped).unwrap_or(i64::MAX);
    let mut entries: Vec<BatchEntry> = connection
        .prepare(ENTRIES)?
        .query_map(params![id.0, limit, offset], |row| {
            Ok(BatchEntry {
                entry: EntryId(row.get(0)?),
                position: 0,
                item: ItemId(row.get(1)?),
                title: row.get(2)?,
                call_number: row.get(3)?,
                barcode: row.get(4)?,
                item_type: row.get(5)?,
                branch: row.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    // Positions count the batch in order, so gaps left by removals do not show.
    for (index, entry) in entries.iter_mut().enumerate() {
        entry.position = skipped + index + 1;
    }
    Ok(Some(BatchPage {
        batch,
        created_at,
        created_by,
        page,
        entries,
    }))
}

/// Every Item of a batch in entry order, or `None` when there is no such batch.
fn read_items(
    connection: &Connection,
    id: LabelBatchId,
) -> Result<Option<Vec<ItemId>>, rusqlite::Error> {
    let found = connection
        .query_row("SELECT 1 FROM label_batches WHERE id = ?1", [id.0], |_| {
            Ok(())
        })
        .optional()?;
    if found.is_none() {
        return Ok(None);
    }
    connection
        .prepare(
            "SELECT item_id FROM label_batch_entries WHERE batch_id = ?1 ORDER BY position, id",
        )?
        .query_map([id.0], |row| Ok(ItemId(row.get(0)?)))?
        .collect::<Result<_, _>>()
        .map(Some)
}

/// The printing defaults' single row.
fn read_defaults(connection: &Connection) -> Result<PrintDefaults, rusqlite::Error> {
    connection
        .query_row(
            "SELECT design_id, sheet_id FROM label_print_defaults WHERE id = 1",
            [],
            |row| {
                Ok(PrintDefaults {
                    design: row.get::<_, Option<i64>>(0)?.map(DesignId),
                    sheet: row.get::<_, Option<i64>>(1)?.map(SheetId),
                })
            },
        )
        .optional()
        .map(Option::unwrap_or_default)
}

fn unavailable(error: &impl std::fmt::Display) -> LabelBatchError {
    LabelBatchError::Unavailable(error.to_string())
}

impl LabelBatches for ElzevirStore {
    fn label_batches(&self) -> Result<Vec<BatchSummary>, LabelBatchError> {
        self.readers()
            .read(read_batches)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn label_batch(
        &self,
        id: LabelBatchId,
        page: usize,
    ) -> Result<Option<BatchPage>, LabelBatchError> {
        self.readers()
            .read(|connection| read_batch(connection, id, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn label_batch_items(&self, id: LabelBatchId) -> Result<Option<Vec<ItemId>>, LabelBatchError> {
        self.readers()
            .read(|connection| read_items(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn label_print_defaults(&self) -> Result<PrintDefaults, LabelBatchError> {
        self.readers()
            .read(read_defaults)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_label_batch(
        &self,
        actor: StaffId,
        command: LabelBatchCommand,
    ) -> Result<LabelBatchOutput, LabelBatchError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::LabelBatches(command))
            .map_err(|error| match error {
                SubmitError::Busy => LabelBatchError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::LabelBatches(output)) => Ok(output),
            Ok(_) => Err(LabelBatchError::Unavailable(
                "the writer answered another command".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::LabelBatches(refusal))) => {
                Err(LabelBatchError::Refused(refusal))
            }
            Err(error) => Err(unavailable(&error)),
        }
    }
}
