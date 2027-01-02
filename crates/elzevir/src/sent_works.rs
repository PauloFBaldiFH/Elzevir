// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of the works authors send (docs/specs/repository/academic-output.md, item 17):
//! each waits in a file of its own while it arrives, and then enters the storage of the
//! digital repository.

use std::io::{ErrorKind, Read, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use elzevir_app::repository::RepositoryError;
use elzevir_app::submissions::{KeptSubmissions, Spool, Spooled, SubmissionDesk};
use elzevir_store::ElzevirStore;

use crate::InstitutionLock;
use crate::repository_fs::{FsObjectStore, MIN_FREE};

/// The most bytes of a file, whatever the library chose.
const MOST: u64 = 1 << 30;

/// How much is copied at a time.
const CHUNK: usize = 64 * 1024;

/// Where the files wait: beside the data, so that the room asked for is the room there is.
struct Waiting(PathBuf);

fn failure(error: &std::io::Error) -> RepositoryError {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => RepositoryError::InsufficientSpace,
        _ => RepositoryError::Unavailable,
    }
}

impl Spool for Waiting {
    fn take(
        &self,
        source: &mut dyn Read,
        most: u64,
    ) -> Result<(Box<dyn Spooled>, u64), RepositoryError> {
        let failed = |error| failure(&error);
        // It has no name, or on Windows is erased as it is closed, so nothing of it stays when
        // the server stops.
        let mut file = tempfile::tempfile_in(&self.0).map_err(failed)?;
        let mut chunk = vec![0; CHUNK];
        let mut bytes = 0_u64;
        loop {
            let read = match source.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(failure(&error)),
            };
            bytes += read as u64;
            if bytes > most {
                return Err(RepositoryError::TooLarge);
            }
            if fs4::available_space(&self.0).map_err(failed)? < MIN_FREE {
                return Err(RepositoryError::InsufficientSpace);
            }
            file.write_all(chunk.get(..read).unwrap_or_default())
                .map_err(failed)?;
        }
        file.rewind().map_err(failed)?;
        Ok((Box::new(file), bytes))
    }
}

/// The works sent to the library whose data is in `data_dir`.
pub(crate) fn desk(
    store: &Arc<ElzevirStore>,
    data_dir: &Path,
    lock: Arc<InstitutionLock>,
) -> Result<Arc<dyn SubmissionDesk>, String> {
    let objects =
        FsObjectStore::new(data_dir, lock, MOST, MIN_FREE).map_err(|error| error.to_string())?;
    let waiting = Waiting(data_dir.to_owned());
    Ok(Arc::new(KeptSubmissions::new(
        Arc::clone(store),
        objects,
        waiting,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_waits_whole_and_one_too_large_does_not() {
        let here = tempfile::tempdir().unwrap();
        let waiting = Waiting(here.path().to_owned());
        // The room of the computer that tests is not what is tested.
        if fs4::available_space(here.path()).unwrap() < MIN_FREE {
            return;
        }
        let sent = vec![7_u8; CHUNK + 3];
        let (mut file, bytes) = waiting.take(&mut &*sent, sent.len() as u64).unwrap();
        let mut kept = Vec::new();
        file.read_to_end(&mut kept).unwrap();
        assert_eq!((kept, bytes), (sent.clone(), sent.len() as u64));
        let too_large = waiting.take(&mut &*sent, CHUNK as u64);
        assert_eq!(too_large.err(), Some(RepositoryError::TooLarge));
        // Windows shows the file in its folder until it is closed.
        drop(file);
        assert_eq!(std::fs::read_dir(here.path()).unwrap().count(), 0);
    }
}
