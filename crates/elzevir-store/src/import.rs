// SPDX-License-Identifier: GPL-3.0-or-later
//! The writer queue as the import's record sink (docs/specs/catalog/import.md).

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, ImportRecord, NewRecord};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::register::{ImportCommand, ImportSource, ImportStep};
use elzevir_app::import::{PendingRecord, RecordRejected, RecordSink, SinkClosed};
use elzevir_app::matching::Matching;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BatchId;
use jiff::Timestamp;

use crate::{CommandFailed, ElzevirHandler, ElzevirStore, Pending};

/// A record queued by an import, waiting for the writer's answer.
pub struct PendingAdd(Pending<ElzevirHandler>);

impl RecordSink for ElzevirStore {
    type Pending = PendingAdd;

    fn submit(
        &self,
        record: NewRecord,
        matching: Option<Matching>,
    ) -> Result<PendingAdd, SinkClosed> {
        submit(self, None, record, matching)
    }
}

/// The writer queue for one import under its number, which keeps what each record does
/// (docs/specs/catalog/undoing-an-import.md, item 1).
pub struct NumberedImport<'a> {
    store: &'a ElzevirStore,
    actor: Option<i64>,
    batch: BatchId,
}

impl ElzevirStore {
    /// Gives an import of records its number, on behalf of `staff`, or of nobody at the
    /// command line.
    ///
    /// # Errors
    /// Why the writer did not open it.
    pub fn open_import(
        &self,
        staff: Option<StaffId>,
        source: ImportSource,
        at: Timestamp,
    ) -> Result<NumberedImport<'_>, String> {
        self.open_staged_import(staff, source, None, at)
    }

    /// [`ElzevirStore::open_import`] for the records of the prepared batch `staged`.
    ///
    /// # Errors
    /// Why the writer gave no number.
    pub fn open_staged_import(
        &self,
        staff: Option<StaffId>,
        source: ImportSource,
        staged: Option<String>,
        at: Timestamp,
    ) -> Result<NumberedImport<'_>, String> {
        let actor = staff.map(|staff| staff.0);
        let command = ImportCommand::Open { source, staged, at };
        match import_step(self, actor, command)? {
            ImportStep::Opened(batch) => Ok(NumberedImport {
                store: self,
                actor,
                batch,
            }),
            ImportStep::Closed(_) | ImportStep::Undone(_) | ImportStep::Emptied { .. } => {
                Err(UNEXPECTED.to_owned())
            }
        }
    }
}

impl ElzevirStore {
    /// The import `batch`, which has a number already, as [`ElzevirStore::open_import`] gave it.
    #[must_use]
    pub fn numbered(&self, staff: Option<StaffId>, batch: BatchId) -> NumberedImport<'_> {
        NumberedImport {
            store: self,
            actor: staff.map(|staff| staff.0),
            batch,
        }
    }
}

impl NumberedImport<'_> {
    /// The number.
    #[must_use]
    pub const fn batch(&self) -> BatchId {
        self.batch
    }

    /// Ends the import of a file of `read` records; the number under which what it did is
    /// kept, none when it entered nothing.
    ///
    /// # Errors
    /// Why the writer did not end it: what entered stays, under the number.
    pub fn close(self, read: u64, at: Timestamp) -> Result<Option<BatchId>, String> {
        let command = ImportCommand::Close {
            batch: self.batch,
            read,
            at,
        };
        match import_step(self.store, self.actor, command)? {
            ImportStep::Closed(batch) => Ok(batch),
            ImportStep::Opened(_) | ImportStep::Undone(_) | ImportStep::Emptied { .. } => {
                Err(UNEXPECTED.to_owned())
            }
        }
    }
}

const UNEXPECTED: &str = "the writer answered an import with another result";

fn import_step(
    store: &ElzevirStore,
    actor: Option<i64>,
    command: ImportCommand,
) -> Result<ImportStep, String> {
    let command = WriteCommand::Catalog(CatalogCommand::Import(command));
    let pending = store
        .writer
        .submit_waiting(actor, command)
        .map_err(|_| SinkClosed.to_string())?;
    match pending.wait() {
        Ok(WriteOutput::Catalog(CatalogOutput::Import(step))) => Ok(step),
        Ok(_) => Err(UNEXPECTED.to_owned()),
        Err(failed) => Err(failed.to_string()),
    }
}

impl RecordSink for NumberedImport<'_> {
    type Pending = PendingAdd;

    fn submit(
        &self,
        mut record: NewRecord,
        matching: Option<Matching>,
    ) -> Result<PendingAdd, SinkClosed> {
        record.instance.import = Some(self.batch);
        submit(self.store, self.actor, record, matching)
    }
}

fn submit(
    store: &ElzevirStore,
    actor: Option<i64>,
    record: NewRecord,
    matching: Option<Matching>,
) -> Result<PendingAdd, SinkClosed> {
    let command = match matching {
        Some(matching) => CatalogCommand::ImportRecord(Box::new(ImportRecord { record, matching })),
        None => CatalogCommand::AddRecord(Box::new(record)),
    };
    store
        .writer
        .submit_waiting(actor, WriteCommand::Catalog(command))
        .map(PendingAdd)
        .map_err(|_| SinkClosed)
}

impl PendingRecord for PendingAdd {
    fn wait(self) -> Result<CatalogOutput, RecordRejected> {
        match self.0.wait() {
            Ok(WriteOutput::Catalog(output)) => Ok(output),
            Ok(_) => Err(RecordRejected::Storage(
                "the writer answered a record with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => {
                Err(RecordRejected::Refused(refusal))
            }
            Err(CommandFailed::Rejected(refusal)) => {
                Err(RecordRejected::Storage(refusal.to_string()))
            }
            Err(CommandFailed::Storage(error)) => Err(RecordRejected::Storage(error.to_string())),
            Err(CommandFailed::WriterGone) => Err(RecordRejected::WriterGone),
        }
    }
}
