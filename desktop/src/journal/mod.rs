// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desk did while no server answered, kept on this computer until the server has
//! it (`docs/specs/circulation/offline.md`, section 7).
//!
//! The file only grows: each act is one encrypted record at its end, written to the disk
//! before the screen says that it was recorded. An act undone is another record.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};

pub(crate) mod act;
pub(crate) mod keychain;
pub(crate) mod koc;
mod seal;

use act::Act;
use keychain::{KeychainError, Keys};
use seal::{Heading, Seal, SealError};

/// Most acts of a journal: the lines the server takes in one file.
pub(crate) const MOST_OPERATIONS: usize = 10_000;
/// Largest file read. Every act of a full journal done and undone takes less.
const MOST_BYTES: u64 = 16 * 1024 * 1024;

const FILE: &str = "offline-journal";
/// The journal that takes the place of the other when a part of it is erased.
const NEXT: &str = "offline-journal.next";
const LOCK: &str = "offline-journal.lock";

/// Why the journal did not do what was asked. Nothing is ever erased because of it.
#[derive(Debug, thiserror::Error)]
pub(crate) enum JournalError {
    /// The keychain of the system did not answer.
    #[error("the keychain did not answer: {0}")]
    Keychain(#[from] KeychainError),
    /// There is a journal, and the keychain no longer has its key, or it is not a journal
    /// this version reads.
    #[error("the journal of this computer cannot be read")]
    Unreadable,
    /// Another window of the application has it open.
    #[error("another window has the journal open")]
    InUse,
    /// It has [`MOST_OPERATIONS`] acts.
    #[error("the journal is full")]
    Full,
    /// The disk refused.
    #[error("{0}")]
    Disk(#[from] io::Error),
    /// The record could not be encrypted.
    #[error("{0}")]
    Seal(#[from] SealError),
}

/// An act of the desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Operation {
    /// The record that has it, by which it is undone.
    pub(crate) number: u32,
    /// When it was done, by the clock of this computer, to the second.
    pub(crate) at: DateTime,
    /// What was done.
    pub(crate) act: Act,
}

/// The last file made for the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Handed {
    /// The last record that went into it.
    pub(crate) upto: u32,
    /// The digest of its bytes, by which the server says that it has it.
    #[serde(default)]
    pub(crate) digest: String,
}

/// What one record says.
#[derive(Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case")]
enum Record {
    /// Something was done.
    Done { at: DateTime, act: Act },
    /// What the record `number` says was a mistake.
    Undone { number: u32 },
    /// Every act up to the record `upto` went into a file for the server.
    Handed(Handed),
}

/// The journal of this computer, open.
pub(crate) struct Journal {
    file: File,
    /// Held while the journal is open, so that two windows never write at once.
    _lock: File,
    seal: Seal,
    /// Bytes of the file that hold whole records.
    length: u64,
    /// The number of the last record.
    last: u32,
    operations: Vec<Operation>,
    unread: u32,
    handed: Option<Handed>,
}

/// To the second, which is all that a line of the server has.
fn to_the_second(at: DateTime) -> DateTime {
    at.with().subsec_nanosecond(0).build().unwrap_or(at)
}

fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600);
    options
}

/// Makes a file just created or renamed in `folder` outlive a power cut.
fn settle(folder: &Path) -> io::Result<()> {
    // Windows keeps its folders by itself and refuses to open one as a file.
    #[cfg(unix)]
    File::open(folder)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = folder;
    Ok(())
}

fn locked(folder: &Path) -> Result<File, JournalError> {
    fs::create_dir_all(folder)?;
    let lock = private(OpenOptions::new().create(true).truncate(false).write(true))
        .open(folder.join(LOCK))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(JournalError::InUse),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

impl Journal {
    /// Opens the journal of `folder`, or begins one there.
    pub(crate) fn open(folder: &Path, keys: &dyn Keys) -> Result<Self, JournalError> {
        let lock = locked(folder)?;
        let mut file = private(
            OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true),
        )
        .open(folder.join(FILE))?;
        if file.metadata()?.len() > MOST_BYTES {
            return Err(JournalError::Unreadable);
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        // A record without its end was being written when the power went: nobody was told
        // that it had been recorded.
        let whole = bytes.iter().rposition(|byte| *byte == b'\n');
        bytes.truncate(whole.map_or(0, |end| end.saturating_add(1)));
        if bytes.is_empty() {
            return Self::begin(folder, file, lock, keys);
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines();
        let Heading::Ours(id) = seal::heading(lines.next().unwrap_or_default()) else {
            return Err(JournalError::Unreadable);
        };
        let key = keys.read()?.ok_or(JournalError::Unreadable)?;
        let mut journal = Self {
            file,
            _lock: lock,
            seal: Seal::of(&key, id),
            length: u64::try_from(bytes.len()).map_err(io::Error::other)?,
            last: 0,
            operations: Vec::new(),
            unread: 0,
            handed: None,
        };
        journal.replay(lines);
        Ok(journal)
    }

    fn begin(folder: &Path, file: File, lock: File, keys: &dyn Keys) -> Result<Self, JournalError> {
        // A new key each time: what an older journal left on the disk opens no more.
        let key = seal::new_key()?;
        keys.keep(&key)?;
        let mut journal = Self {
            file,
            _lock: lock,
            seal: Seal::begin(&key)?,
            length: 0,
            last: 0,
            operations: Vec::new(),
            unread: 0,
            handed: None,
        };
        let heading = journal.seal.heading();
        journal.write(&heading)?;
        settle(folder)?;
        Ok(journal)
    }

    /// Reads the records. One that does not open, or is missing, is counted and stays in
    /// the file.
    fn replay<'a>(&mut self, lines: impl Iterator<Item = &'a str>) {
        let mut closed = 0_u32;
        for line in lines {
            let opened = self
                .seal
                .open(line)
                .filter(|(number, _)| *number > self.last);
            let Some((number, text)) = opened else {
                closed = closed.saturating_add(1);
                continue;
            };
            // Between two that open, what is missing is told by the numbers.
            let missing = number.saturating_sub(self.last).saturating_sub(1);
            self.unread = self.unread.saturating_add(missing);
            self.last = number;
            closed = 0;
            match serde_json::from_slice(&text) {
                Ok(record) => self.apply(number, record),
                Err(_) => self.unread = self.unread.saturating_add(1),
            }
        }
        self.unread = self.unread.saturating_add(closed);
        self.last = self.last.saturating_add(closed);
    }

    fn apply(&mut self, number: u32, record: Record) {
        match record {
            Record::Done { at, act } => self.operations.push(Operation { number, at, act }),
            Record::Undone { number } => {
                self.operations.retain(|done| done.number != number);
                // The file no longer says what the desk did; another has to be made.
                self.handed = self.handed.take().filter(|handed| handed.upto < number);
            }
            Record::Handed(handed) => self.handed = Some(handed),
        }
    }

    /// Writes `line` at the end, and returns once it is on the disk.
    fn write(&mut self, line: &str) -> Result<(), JournalError> {
        let end = self
            .length
            .saturating_add(u64::try_from(line.len()).map_err(io::Error::other)?);
        // Over whatever a write that failed, or a power cut, left past the last record.
        let written = (|| {
            self.file.set_len(self.length)?;
            self.file.seek(SeekFrom::Start(self.length))?;
            self.file.write_all(line.as_bytes())?;
            self.file.sync_all()
        })();
        if let Err(error) = written {
            // Best effort: the next write starts by doing the same.
            drop(self.file.set_len(self.length));
            return Err(error.into());
        }
        self.length = end;
        Ok(())
    }

    fn append(&mut self, record: Record) -> Result<u32, JournalError> {
        let number = self.last.checked_add(1).ok_or(JournalError::Full)?;
        let text = serde_json::to_vec(&record).map_err(io::Error::other)?;
        let line = self.seal.line(number, &text)?;
        self.write(&line)?;
        self.last = number;
        self.apply(number, record);
        Ok(number)
    }

    /// Records `act`, done at `at`. The same act in the same second is the same reading of
    /// the same barcode, and is recorded once.
    pub(crate) fn record(&mut self, at: DateTime, act: Act) -> Result<Recorded, JournalError> {
        let at = to_the_second(at);
        if let Some(done) = self
            .operations
            .iter()
            .find(|done| done.at == at && done.act == act)
        {
            return Ok(Recorded::Already(done.number));
        }
        if self.operations.len() >= MOST_OPERATIONS {
            return Err(JournalError::Full);
        }
        self.append(Record::Done { at, act }).map(Recorded::Now)
    }

    /// Takes back the act of the record `number`. Undoing twice changes nothing.
    pub(crate) fn undo(&mut self, number: u32) -> Result<(), JournalError> {
        if self.operations.iter().any(|done| done.number == number) {
            self.append(Record::Undone { number })?;
        }
        Ok(())
    }

    /// Notes that every act recorded up to `upto` went into the file with this `digest`.
    pub(crate) fn hand(&mut self, upto: u32, digest: String) -> Result<(), JournalError> {
        self.append(Record::Handed(Handed { upto, digest }))
            .map(drop)
    }

    /// The last file made for the server.
    pub(crate) fn handed(&self) -> Option<&Handed> {
        self.handed.as_ref()
    }

    /// The number of the last record.
    pub(crate) fn last(&self) -> u32 {
        self.last
    }

    /// Erases the acts that went into a file, once the server has them, and closes the
    /// journal. What was recorded afterwards stays. With nothing left, the file and its key
    /// go, so that not even the disk says who took what.
    pub(crate) fn erase_handed(self, folder: &Path, keys: &dyn Keys) -> Result<(), JournalError> {
        let Some(upto) = self.handed.as_ref().map(|handed| handed.upto) else {
            return Ok(());
        };
        let Self {
            file,
            _lock,
            operations,
            unread,
            ..
        } = self;
        // Windows does not replace a file that is open.
        drop(file);
        let path = folder.join(FILE);
        if unread > 0 {
            // What does not open may be an act nobody sent.
            let beside = free_name(folder, "damaged")?;
            fs::copy(&path, &beside)?;
            File::options().write(true).open(&beside)?.sync_all()?;
        }
        let left: Vec<_> = operations
            .into_iter()
            .filter(|done| done.number > upto)
            .collect();
        if left.is_empty() {
            fs::remove_file(&path)?;
            settle(folder)?;
            if unread == 0 {
                // A key that stays opens nothing, and the next journal takes its place.
                drop(keys.erase());
            }
            return Ok(());
        }
        let next = folder.join(NEXT);
        // The same key, so that a stop halfway leaves one journal or the other readable.
        let key = keys.read()?.ok_or(JournalError::Unreadable)?;
        let seal = Seal::begin(&key)?;
        let mut text = seal.heading();
        for (number, done) in (1..).zip(left) {
            let Operation { at, act, .. } = done;
            let record = serde_json::to_vec(&Record::Done { at, act }).map_err(io::Error::other)?;
            text.push_str(&seal.line(number, &record)?);
        }
        let mut file =
            private(OpenOptions::new().create(true).truncate(true).write(true)).open(&next)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&next, &path)?;
        settle(folder)?;
        Ok(())
    }

    /// The acts not undone, in the order they were recorded.
    pub(crate) fn operations(&self) -> &[Operation] {
        &self.operations
    }

    /// Records of the file that do not open.
    pub(crate) fn unread(&self) -> u32 {
        self.unread
    }
}

/// Whether an act was recorded now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recorded {
    /// Under this number.
    Now(u32),
    /// It was there, under this number.
    Already(u32),
}

/// Whether `folder` has a journal with any record, without asking the keychain for its key.
pub(crate) fn has_records(folder: &Path) -> bool {
    fs::read(folder.join(FILE)).is_ok_and(|bytes| bytes.split(|byte| *byte == b'\n').count() > 2)
}

/// A name for a journal put beside that no file has yet.
fn free_name(folder: &Path, why: &str) -> io::Result<PathBuf> {
    (1..=999)
        .map(|number| folder.join(format!("{FILE}-{why}-{number}")))
        .find(|path| !path.exists())
        .ok_or_else(|| io::ErrorKind::AlreadyExists.into())
}

/// Puts a journal that cannot be read beside, so that the desk goes on with a new one.
/// Returns where it is. A journal that opens stays.
pub(crate) fn set_aside(folder: &Path, keys: &dyn Keys) -> Result<Option<PathBuf>, JournalError> {
    match Journal::open(folder, keys) {
        Ok(_) => return Ok(None),
        Err(JournalError::Unreadable) => {}
        Err(error) => return Err(error),
    }
    let _lock = locked(folder)?;
    let aside = free_name(folder, "unreadable")?;
    fs::rename(folder.join(FILE), &aside)?;
    settle(folder)?;
    Ok(Some(aside))
}

#[cfg(test)]
mod tests;
