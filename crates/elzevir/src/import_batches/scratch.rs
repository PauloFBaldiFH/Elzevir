// SPDX-License-Identifier: GPL-3.0-or-later
//! Key discovery buckets in a private subdirectory of one batch (ADR 0014).
//!
//! Bucket files hold copies of source values, so they live beside the staged
//! original with the same permissions, count against the staging quota while
//! they exist, and are removed when the inspection ends, on error too, by the
//! next analysis and when the batches are opened after a crash. The tables of a
//! dump wait in the same place until they become a set (ADR 0047).

use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};

use cap_fs_ext::DirExt as _;
use cap_std::fs::Dir;
use elzevir_app::import::scratch::Scratch;

use super::{create_dir, io_error, open_private_dir, private_options};

/// Scratch subdirectory name inside a batch directory.
pub(super) const SCRATCH: &str = "key-scratch";
/// Most bytes one inspection may spill, before the quota that is left.
pub(super) const MAX_KEY_SPILL_BYTES: u64 = 1024 * 1024 * 1024;

/// Bucket files for one inspection, removed when dropped.
pub(super) struct KeyScratch<'a> {
    batch: &'a Dir,
    directory: Option<Dir>,
}

impl<'a> KeyScratch<'a> {
    /// Replaces any leftover scratch in the batch with an empty private one.
    pub(super) fn create(batch: &'a Dir) -> Result<Self, String> {
        remove(batch)?;
        create_dir(batch, SCRATCH).map_err(io_error)?;
        let directory = open_private_dir(batch, SCRATCH)?;
        Ok(Self {
            batch,
            directory: Some(directory),
        })
    }

    /// Creates the file of the table at `place`.
    pub(super) fn write_table(&self, place: usize) -> io::Result<std::fs::File> {
        let mut options = private_options();
        options.write(true).create_new(true);
        let file = self.directory()?.open_with(table(place), &options)?;
        Ok(file.into_std())
    }

    /// Opens the file of the table at `place`.
    pub(super) fn read_table(&self, place: usize) -> io::Result<std::fs::File> {
        let mut options = private_options();
        options.read(true);
        let file = self.directory()?.open_with(table(place), &options)?;
        Ok(file.into_std())
    }

    fn directory(&self) -> io::Result<&Dir> {
        self.directory
            .as_ref()
            .ok_or_else(|| io::Error::other("scratch closed"))
    }
}

fn table(place: usize) -> String {
    format!("table-{place:02}")
}

fn name(bucket: usize) -> String {
    format!("bucket-{bucket:03}")
}

impl Scratch for KeyScratch<'_> {
    fn append(&mut self, bucket: usize, bytes: &[u8]) -> io::Result<()> {
        let mut options = private_options();
        options.append(true).create(true);
        let mut file = self.directory()?.open_with(name(bucket), &options)?;
        file.write_all(bytes)
    }

    fn take(&mut self, bucket: usize) -> io::Result<Vec<u8>> {
        let directory = self.directory()?;
        let mut options = private_options();
        options.read(true);
        let mut file = match directory.open_with(name(bucket), &options) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        directory.remove_file(name(bucket))?;
        Ok(bytes)
    }

    fn read(&mut self, bucket: usize, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        let mut options = private_options();
        options.read(true);
        let mut file = match self.directory()?.open_with(name(bucket), &options) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take(u64::try_from(length).unwrap_or(u64::MAX))
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn remove(&mut self, bucket: usize) -> io::Result<()> {
        match self.directory()?.remove_file(name(bucket)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

impl Drop for KeyScratch<'_> {
    fn drop(&mut self) {
        drop(self.directory.take());
        // Best effort: a leftover is removed by the next analysis of this
        // batch, by cleanup, or when the batches are opened again.
        remove(self.batch).ok();
    }
}

/// Removes a batch's scratch subdirectory and every bucket in it.
pub(super) fn remove(batch: &Dir) -> Result<(), String> {
    match batch.symlink_metadata(SCRATCH) {
        Ok(meta) if meta.is_dir() => batch.remove_dir_all(SCRATCH).map_err(io_error),
        Ok(_) => Err("key scratch must be a directory".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

/// Bytes held by a batch's scratch, for the staging quota.
///
/// An analysis may be adding or removing buckets while another operator
/// stages, so entries that vanish while they are counted count as zero.
pub(super) fn size(batch: &Dir) -> Result<u64, String> {
    let directory = match batch.open_dir_nofollow(SCRATCH) {
        Ok(directory) => directory,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(io_error(error)),
    };
    let mut bytes = 0_u64;
    for entry in directory.entries().map_err(io_error)? {
        let name = entry.map_err(io_error)?.file_name();
        match directory.symlink_metadata(&name) {
            Ok(meta) if meta.is_file() => bytes = bytes.saturating_add(meta.len()),
            Ok(_) => return Err("key scratch entries must be regular files".into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(error)),
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch() -> (tempfile::TempDir, Dir) {
        let temp = tempfile::tempdir().unwrap();
        let dir = Dir::open_ambient_dir(temp.path(), cap_std::ambient_authority()).unwrap();
        (temp, dir)
    }

    #[test]
    fn buckets_round_trip_count_against_the_quota_and_vanish_when_dropped() {
        let (temp, dir) = batch();
        let mut scratch = KeyScratch::create(&dir).unwrap();
        scratch.append(7, b"abc").unwrap();
        scratch.append(7, b"de").unwrap();
        scratch.append(9, b"x").unwrap();
        assert_eq!(size(&dir).unwrap(), 6);
        assert_eq!(scratch.read(7, 1, 3).unwrap(), b"bcd");
        assert_eq!(scratch.read(7, 4, 9).unwrap(), b"e");
        assert_eq!(scratch.read(7, 9, 9).unwrap(), b"");
        assert_eq!(scratch.read(6, 0, 9).unwrap(), b"");
        assert_eq!(scratch.take(7).unwrap(), b"abcde");
        assert_eq!(scratch.take(7).unwrap(), b"");
        assert_eq!(scratch.take(8).unwrap(), b"");
        assert_eq!(size(&dir).unwrap(), 1);
        scratch.remove(9).unwrap();
        scratch.remove(9).unwrap();
        assert_eq!(size(&dir).unwrap(), 0);
        drop(scratch);
        assert!(!temp.path().join(SCRATCH).exists());
        assert_eq!(size(&dir).unwrap(), 0);
    }

    #[test]
    fn a_leftover_from_a_crash_is_replaced_and_a_file_in_its_place_refuses() {
        let (temp, dir) = batch();
        std::fs::create_dir(temp.path().join(SCRATCH)).unwrap();
        std::fs::write(temp.path().join(SCRATCH).join("bucket-001"), b"old").unwrap();
        let mut scratch = KeyScratch::create(&dir).unwrap();
        assert_eq!(scratch.take(1).unwrap(), b"");
        drop(scratch);
        std::fs::write(temp.path().join(SCRATCH), b"not a directory").unwrap();
        assert!(KeyScratch::create(&dir).is_err());
        assert!(remove(&dir).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn opening_the_batches_sweeps_crash_leftovers_unless_an_analysis_runs() {
        use std::os::unix::fs::DirBuilderExt as _;
        let data = tempfile::tempdir().unwrap();
        drop(super::super::Batches::open(data.path(), 1, true).unwrap());
        let leftover = data
            .path()
            .join("imports")
            .join("0123456789abcdef0123456789abcdef")
            .join(SCRATCH);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&leftover)
            .unwrap();
        std::fs::write(leftover.join("bucket-000"), b"old").unwrap();
        let dir = Dir::open_ambient_dir(data.path(), cap_std::ambient_authority()).unwrap();
        let analysis = super::super::lock_file(&dir, super::super::RELATION_LOCK).unwrap();
        drop(super::super::Batches::open(data.path(), 1, false).unwrap());
        assert!(leftover.join("bucket-000").exists());
        drop(analysis);
        drop(super::super::Batches::open(data.path(), 1, false).unwrap());
        assert!(!leftover.exists());
    }

    #[cfg(unix)]
    #[test]
    fn scratch_is_private() {
        use std::os::unix::fs::PermissionsExt as _;
        let (temp, dir) = batch();
        let mut scratch = KeyScratch::create(&dir).unwrap();
        scratch.append(0, b"v").unwrap();
        let mode = |path: std::path::PathBuf| {
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode(temp.path().join(SCRATCH)), 0o700);
        assert_eq!(mode(temp.path().join(SCRATCH).join("bucket-000")), 0o600);
    }
}
