// SPDX-License-Identifier: GPL-3.0-or-later
//! Temporary bucket storage for one inspection (ADR 0014).
//!
//! The application layer does no file I/O. The binary implements this port in
//! a scratch subdirectory of the batch's staging directory; tests and small
//! inputs use [`MemoryScratch`].
use std::{collections::BTreeMap, io};

/// Numbered buckets of bytes that exist only while one inspection runs.
///
/// Buckets hold copies of source values, so an implementation keeps them
/// where the staged originals are and removes whatever is left when it is
/// dropped, also after an error.
pub trait Scratch {
    /// Appends bytes to a bucket, creating it when it does not exist.
    /// # Errors
    /// Returns the storage failure; the inspection then refuses.
    fn append(&mut self, bucket: usize, bytes: &[u8]) -> io::Result<()>;

    /// Reads a whole bucket back and removes it. A bucket that was never
    /// written reads as empty.
    /// # Errors
    /// Returns the storage failure; the inspection then refuses.
    fn take(&mut self, bucket: usize) -> io::Result<Vec<u8>>;

    /// Reads at most `length` bytes of a bucket from `offset` and keeps the
    /// bucket. Past its end, or for a bucket never written, reads as empty.
    /// # Errors
    /// Returns the storage failure; the inspection then refuses.
    fn read(&mut self, bucket: usize, offset: u64, length: usize) -> io::Result<Vec<u8>>;

    /// Removes a bucket. A bucket that was never written is already removed.
    /// # Errors
    /// Returns the storage failure; the inspection then refuses.
    fn remove(&mut self, bucket: usize) -> io::Result<()>;
}

/// Buckets kept in memory, for tests and small inputs.
#[derive(Debug, Default)]
pub struct MemoryScratch {
    buckets: BTreeMap<usize, Vec<u8>>,
}

impl MemoryScratch {
    /// Bytes still held, so tests can check that every bucket was taken.
    #[must_use]
    pub fn held(&self) -> usize {
        self.buckets.values().map(Vec::len).sum()
    }
}

impl Scratch for MemoryScratch {
    fn append(&mut self, bucket: usize, bytes: &[u8]) -> io::Result<()> {
        self.buckets
            .entry(bucket)
            .or_default()
            .extend_from_slice(bytes);
        Ok(())
    }

    fn take(&mut self, bucket: usize) -> io::Result<Vec<u8>> {
        Ok(self.buckets.remove(&bucket).unwrap_or_default())
    }

    fn read(&mut self, bucket: usize, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        let bytes = self.buckets.get(&bucket).map_or(&[][..], Vec::as_slice);
        let start = usize::try_from(offset).map_or(bytes.len(), |o| o.min(bytes.len()));
        let rest = bytes.get(start..).unwrap_or_default();
        Ok(rest.get(..length).unwrap_or(rest).to_vec())
    }

    fn remove(&mut self, bucket: usize) -> io::Result<()> {
        self.buckets.remove(&bucket);
        Ok(())
    }
}
