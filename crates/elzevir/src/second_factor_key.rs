// SPDX-License-Identifier: GPL-3.0-or-later
//! The key of the installation that closes the keys of the second factor, in a file of the
//! data folder (docs/specs/operations/second-factor.md, items 19 and 20).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use elzevir_identity::codes::{INSTALLATION_KEY_BYTES, InstallationKey};
use zeroize::Zeroizing;

/// The name of the file. No backup takes it.
pub(crate) const FILE: &str = "second-factor.key";

/// The most bytes read of it: a key has 43.
const MOST: u64 = 128;

type Key = Zeroizing<[u8; INSTALLATION_KEY_BYTES]>;

/// The file of the key.
pub(crate) struct KeyFile(PathBuf);

impl KeyFile {
    /// The one of the data folder. Reads nothing.
    #[must_use]
    pub(crate) fn of(data_dir: &Path) -> Self {
        Self(data_dir.join(FILE))
    }

    /// Writes `new` whole or not at all, and never over a file that is there.
    fn keep(&self, new: &Key) -> std::io::Result<()> {
        let folder = self.0.parent().unwrap_or_else(|| Path::new("."));
        // Made for the account that runs the server alone, as every temporary file is.
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        let text = Zeroizing::new(URL_SAFE_NO_PAD.encode(new.as_slice()));
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        match file.persist_noclobber(&self.0) {
            // Made meanwhile, and that is the one that counts.
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error.error),
            Ok(_) => Ok(()),
        }
    }
}

impl InstallationKey for KeyFile {
    fn read(&self) -> Option<Key> {
        use std::io::Read as _;
        let mut text = Zeroizing::new(String::new());
        let file = std::fs::File::open(&self.0).ok()?;
        file.take(MOST).read_to_string(&mut text).ok()?;
        let bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(text.trim()).ok()?);
        bytes.as_slice().try_into().ok().map(Zeroizing::new)
    }

    fn read_or_keep(&self, new: Key) -> Option<Key> {
        if !self.0.try_exists().ok()? {
            self.keep(&new)
                .inspect_err(|error| {
                    eprintln!("elzevir: the key of the second factor cannot be kept: {error}");
                })
                .ok()?;
        }
        self.read()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> Key {
        Zeroizing::new([byte; INSTALLATION_KEY_BYTES])
    }

    #[test]
    fn the_first_key_stays_and_is_of_the_server_alone() {
        let folder = tempfile::tempdir().unwrap();
        let file = KeyFile::of(folder.path());
        assert!(file.read().is_none());
        assert_eq!(file.read_or_keep(key(7)), Some(key(7)));
        assert_eq!(file.read_or_keep(key(8)), Some(key(7)));
        assert_eq!(file.read(), Some(key(7)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(folder.path().join(FILE)).unwrap();
            assert_eq!(mode.permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_file_that_is_no_key_is_not_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        std::fs::write(&path, "damaged").unwrap();
        let file = KeyFile::of(folder.path());
        assert!(file.read().is_none());
        assert!(file.read_or_keep(key(7)).is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "damaged");
    }

    #[test]
    fn a_folder_that_is_not_there_keeps_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let file = KeyFile::of(&folder.path().join("gone"));
        assert!(file.read_or_keep(key(7)).is_none());
    }
}
