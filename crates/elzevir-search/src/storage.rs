// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of an index: how it opens, when it is damaged, and how a batch goes in
//! (docs/specs/catalog/search.md, items 8 and 11 to 11b).
//!
//! The seven indexes share this, because each keeps the same promise: what is in the index
//! can always be made again from the database, so a file that cannot be used never stops
//! the server, and a write that failed never costs the search a document.

use std::io;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use elzevir_app::search::SearchError;
use tantivy::directory::MmapDirectory;
use tantivy::directory::error::OpenReadError;
use tantivy::schema::{Schema, SchemaBuilder, TextOptions};
use tantivy::{Index, IndexReader, IndexSettings, IndexWriter, ReloadPolicy, TantivyError};

use crate::error;

/// Why an index did not open.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Its files cannot be used: one is missing, cut short, or not what was written. What
    /// they held comes back from the database.
    #[error("the search index is damaged: {0}")]
    Damaged(String),
    /// The folder cannot be used now: another process has it, or the system refuses it.
    /// Making the index again would not help.
    #[error("cannot open the search index: {0}")]
    Refused(String),
}

impl From<TantivyError> for OpenError {
    fn from(cause: TantivyError) -> Self {
        let damaged = match &cause {
            TantivyError::IoError(cause) => is_of_the_file(cause),
            TantivyError::OpenReadError(OpenReadError::IoError { io_error, .. }) => {
                is_of_the_file(io_error)
            }
            TantivyError::LockFailure(..)
            | TantivyError::OpenDirectoryError(_)
            | TantivyError::OpenWriteError(_)
            | TantivyError::InvalidArgument(_)
            | TantivyError::SystemError(_) => false,
            _ => true,
        };
        if damaged {
            Self::Damaged(cause.to_string())
        } else {
            Self::Refused(cause.to_string())
        }
    }
}

impl From<io::Error> for OpenError {
    fn from(cause: io::Error) -> Self {
        Self::Refused(cause.to_string())
    }
}

/// Whether `cause` speaks of what is in the file, and not of the system that reads it: a
/// full disk or a folder without permission is not damage.
fn is_of_the_file(cause: &io::Error) -> bool {
    matches!(
        cause.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData | io::ErrorKind::NotFound
    )
}

/// Opens the index of `schema` in `directory`, creating it if empty. An index with another
/// schema is dropped, and with no cursor the indexer replays the whole outbox into the new
/// one. Every file is read once and compared with its checksum, so that damage is found
/// here and not in the middle of a search.
pub(crate) fn opened(directory: &Path, schema: Schema) -> Result<Index, OpenError> {
    let files = MmapDirectory::open(directory).map_err(TantivyError::from)?;
    if !Index::exists(&files).map_err(TantivyError::from)? {
        return Ok(Index::create(files, schema, IndexSettings::default())?);
    }
    let index = Index::open(files)?;
    if index.schema() != schema {
        drop(index);
        std::fs::remove_dir_all(directory)?;
        std::fs::create_dir_all(directory)?;
        let files = MmapDirectory::open(directory).map_err(TantivyError::from)?;
        return Ok(Index::create(files, schema, IndexSettings::default())?);
    }
    let broken = index.validate_checksum()?;
    if let Some(file) = broken.iter().min() {
        return Err(OpenError::Damaged(format!(
            "{} of its files, among them {}, do not hold what was written",
            broken.len(),
            file.display()
        )));
    }
    Ok(index)
}

/// Says in the schema how the words are written, so that an index with them written another
/// way has another schema and is made again when it opens. No document has the field. Two:
/// accents apart from their letters are joined (docs/specs/catalog/search.md, item 2b).
pub(crate) fn mark_written(builder: &mut SchemaBuilder) {
    builder.add_text_field("written_2", TextOptions::default());
}

/// Moves the files of the index in `directory` to `aside`, in place of what an earlier call
/// left there, so that whoever looks for the cause still has them. Folders stay: the
/// catalog's index has the others inside its own.
///
/// # Errors
///
/// When a file cannot be moved.
pub fn set_aside(directory: &Path, aside: &Path) -> io::Result<()> {
    if aside.exists() {
        std::fs::remove_dir_all(aside)?;
    }
    std::fs::create_dir_all(aside)?;
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            std::fs::rename(entry.path(), aside.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Removes the files of the index in `directory`, so that it is made again. Folders stay,
/// as in [`set_aside`].
///
/// # Errors
///
/// When a file cannot be removed.
pub fn emptied(directory: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// The reader of `index`, which sees a commit only when [`Writer::write`] reloads it.
pub(crate) fn reader(index: &Index) -> tantivy::Result<IndexReader> {
    index
        .reader_builder()
        .reload_policy(ReloadPolicy::Manual)
        .try_into()
}

/// How the writer of an index starts.
type Start = Box<dyn Fn() -> tantivy::Result<IndexWriter> + Send + Sync>;

/// The only writer of an index.
///
/// Tantivy's writer does not survive a failed write: its threads are gone, and from then on
/// it deletes the documents it is given to replace without adding the new ones. So a writer
/// that failed is let go of, which also forgets what it had not committed, and the next
/// batch starts another.
pub(crate) struct Writer {
    start: Start,
    reader: IndexReader,
    current: Mutex<Option<IndexWriter>>,
}

impl Writer {
    /// The writer `start` gives, for the index `reader` reads.
    pub(crate) fn new(
        reader: IndexReader,
        start: impl Fn() -> tantivy::Result<IndexWriter> + Send + Sync + 'static,
    ) -> tantivy::Result<Self> {
        let current = Mutex::new(Some(start()?));
        Ok(Self {
            start: Box::new(start),
            reader,
            current,
        })
    }

    /// Makes `changes` and commits them with `payload`, all or nothing, and shows them to
    /// the reader.
    pub(crate) fn write(
        &self,
        payload: &str,
        changes: impl FnOnce(&IndexWriter) -> tantivy::Result<()>,
    ) -> Result<(), SearchError> {
        let mut slot = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        // Taken out while it works: neither a failure nor a panic leaves it here.
        let mut writer = match slot.take() {
            Some(writer) => writer,
            None => (self.start)().map_err(error)?,
        };
        changes(&writer).map_err(error)?;
        let mut commit = writer.prepare_commit().map_err(error)?;
        commit.set_payload(payload);
        commit.commit().map_err(error)?;
        *slot = Some(writer);
        self.reader.reload().map_err(error)
    }

    /// Commits `document` without showing it: the moment between a commit and its reload.
    #[cfg(test)]
    pub(crate) fn commit_unseen(&self, payload: &str, document: tantivy::TantivyDocument) {
        let mut slot = self.current.lock().unwrap();
        let writer = slot.as_mut().unwrap();
        writer.add_document(document).unwrap();
        let mut commit = writer.prepare_commit().unwrap();
        commit.set_payload(payload);
        commit.commit().unwrap();
    }
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
