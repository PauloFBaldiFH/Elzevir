// SPDX-License-Identifier: GPL-3.0-or-later
//! The access key of the AI provider, in a file of its own
//! (docs/specs/interface/assistant.md, items 2.3 and 2.10), and, by the same rules, the
//! password of each server records are copied from (docs/specs/catalog/copy-cataloging.md,
//! item 10a).
//!
//! The file sits in the institution's folder, which only the account that runs the server
//! can read. It is not in the database, in backups, in logs or in diagnoses.

use std::{
    fmt,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Name of the file in the institution's folder.
pub const KEY_FILE: &str = "ai-key.json";
/// Name of the folder with the keys that people have of their own (item 2.11).
pub const OWN_KEYS: &str = "ai-keys";
/// Name of the folder with the passwords of the servers records are copied from.
pub const SERVER_PASSWORDS: &str = "server-passwords";
/// Name of the folder with the security codes of the systems of partner libraries
/// (docs/specs/circulation/interlibrary-loan.md, item 115).
pub const PARTNER_CODES: &str = "partner-codes";
/// Name of the folder with the secrets of the institution's sign-in
/// (docs/specs/operations/institutional-login.md, item 6).
pub const SIGN_IN_SECRETS: &str = "sign-in-secrets";
/// Name of the folder with what opens the servers of vendors
/// (docs/specs/acquisitions/edifact.md, item 92).
pub const EDI_SECRETS: &str = "edi-secrets";
const MAX_FILE: u64 = 8 * 1024;
const MAX_KEY: usize = 4096;
/// A shorter key would give away too much of itself.
const SHORTEST_SHOWN: usize = 12;

/// Why the key file cannot be used. No message carries the key or the path.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum KeyError {
    /// The text typed cannot be a key.
    #[error("invalid_key")]
    Invalid,
    /// The file is a link, a folder or something else.
    #[error("key_file_not_regular")]
    NotRegular,
    /// Other accounts of the computer can read the file.
    #[error("key_file_open_to_others")]
    OpenToOthers,
    /// The file is too large or is not one this module wrote.
    #[error("key_file_malformed")]
    Malformed,
    /// The file could not be read or written.
    #[error("key_file_unavailable")]
    Unavailable,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Contents<K> {
    endpoint: String,
    saved_at: Timestamp,
    key: K,
}

/// The saved key and the only address it may be sent to.
pub struct StoredKey {
    endpoint: String,
    saved_at: Timestamp,
    key: Zeroizing<String>,
}

impl fmt::Debug for StoredKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AI key (redacted)")
    }
}

impl StoredKey {
    /// The key, only for the exact address it was typed for.
    #[must_use]
    pub fn for_address(&self, endpoint: &str) -> Option<&str> {
        (self.endpoint == endpoint).then_some(self.key.as_str())
    }

    /// The last four characters, so a person can tell one key from another.
    #[must_use]
    pub fn ending(&self) -> Option<&str> {
        (self.key.len() >= SHORTEST_SHOWN)
            .then(|| self.key.get(self.key.len() - 4..))
            .flatten()
    }

    /// When the key was saved.
    #[must_use]
    pub const fn saved_at(&self) -> Timestamp {
        self.saved_at
    }
}

/// The secrets that have a file each, in a folder of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Secrets {
    /// The keys of people for the AI provider.
    OwnKeys,
    /// The passwords of the servers records are copied from.
    ServerPasswords,
    /// The security codes of the systems of partner libraries.
    PartnerCodes,
    /// The secrets of the providers of the institution's sign-in.
    SignInSecrets,
    /// The passwords and the keys of the servers of vendors.
    VendorServers,
}

impl Secrets {
    const fn folder(self) -> &'static str {
        match self {
            Self::OwnKeys => OWN_KEYS,
            Self::ServerPasswords => SERVER_PASSWORDS,
            Self::PartnerCodes => PARTNER_CODES,
            Self::SignInSecrets => SIGN_IN_SECRETS,
            Self::VendorServers => EDI_SECRETS,
        }
    }
}

/// The file of one key, of the institution or of one person, or of one password.
#[derive(Clone, Debug)]
pub struct KeyFile {
    folder: PathBuf,
    name: String,
    /// The secret in a typed text, when the text can be one.
    secret_of: fn(&str) -> Option<&str>,
}

/// A key written beside the file in use and not yet in its place. Dropping it erases it.
pub struct StagedKey {
    file: tempfile::NamedTempFile,
    path: PathBuf,
}

impl KeyFile {
    /// The key file of the institution kept in `folder`. Reads nothing.
    #[must_use]
    pub fn of(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            name: KEY_FILE.to_owned(),
            secret_of: key_of,
        }
    }

    /// The file with one of `secrets`, by the name that [`Self::draw`] gave it.
    #[must_use]
    pub fn own(folder: &Path, secrets: Secrets, name: &str) -> Self {
        Self {
            folder: folder.join(secrets.folder()),
            name: format!("{name}.json"),
            secret_of: match secrets {
                Secrets::OwnKeys => key_of,
                Secrets::ServerPasswords => password_of,
                Secrets::PartnerCodes => code_of,
                Secrets::SignInSecrets => sign_in_secret_of,
                Secrets::VendorServers => vendor_secret_of,
            },
        }
    }

    /// A name for one more of `secrets`, which says nothing about whose it is, and the
    /// folder it goes in, for the account that runs the server alone.
    ///
    /// # Errors
    /// Reports a folder that cannot be made.
    pub fn draw(folder: &Path, secrets: Secrets) -> Result<String, KeyError> {
        let mut drawn = [0; 16];
        getrandom::fill(&mut drawn).map_err(|_| KeyError::Unavailable)?;
        #[cfg(unix)]
        let folders = {
            use std::os::unix::fs::DirBuilderExt as _;
            let mut folders = std::fs::DirBuilder::new();
            folders.mode(0o700);
            folders
        };
        #[cfg(not(unix))]
        let folders = std::fs::DirBuilder::new();
        match folders.create(folder.join(secrets.folder())) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                Err(KeyError::Unavailable)
            }
            _ => Ok(format!("{:032x}", u128::from_be_bytes(drawn))),
        }
    }

    /// Erases each of `secrets` whose name is not in `kept`. Goes on after a file that
    /// cannot be erased.
    ///
    /// # Errors
    /// Reports that something stayed.
    pub fn keep_only(folder: &Path, secrets: Secrets, kept: &[&str]) -> Result<(), KeyError> {
        let found = match std::fs::read_dir(folder.join(secrets.folder())) {
            Ok(found) => found,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(KeyError::Unavailable),
        };
        let mut result = Ok(());
        for entry in found {
            let Ok(entry) = entry else {
                result = Err(KeyError::Unavailable);
                continue;
            };
            let name = entry.file_name();
            let name = name.to_str().and_then(|name| name.strip_suffix(".json"));
            let stays = name.is_some_and(|name| kept.contains(&name));
            if !stays && std::fs::remove_file(entry.path()).is_err() {
                result = Err(KeyError::Unavailable);
            }
        }
        result
    }

    fn path(&self) -> PathBuf {
        self.folder.join(&self.name)
    }

    /// The saved key, or `None` when there is no file.
    ///
    /// # Errors
    /// Refuses a file that is not regular, not private or not written by this module.
    pub fn read(&self) -> Result<Option<StoredKey>, KeyError> {
        let path = self.path();
        let found = match std::fs::symlink_metadata(&path) {
            Ok(found) => found,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(KeyError::Unavailable),
        };
        if !found.is_file() {
            return Err(KeyError::NotRegular);
        }
        // On Windows the file has the access of the institution's protected folder.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            if found.permissions().mode() & 0o077 != 0 {
                return Err(KeyError::OpenToOthers);
            }
        }
        let mut text = Zeroizing::new(String::new());
        std::fs::File::open(path)
            .and_then(|file| file.take(MAX_FILE + 1).read_to_string(&mut text))
            .map_err(|_| KeyError::Unavailable)?;
        if text.len() as u64 > MAX_FILE {
            return Err(KeyError::Malformed);
        }
        let saved: Contents<String> =
            serde_json::from_str(&text).map_err(|_| KeyError::Malformed)?;
        let key = Zeroizing::new(saved.key);
        if (self.secret_of)(&key) != Some(key.as_str()) {
            return Err(KeyError::Malformed);
        }
        Ok(Some(StoredKey {
            endpoint: saved.endpoint,
            saved_at: saved.saved_at,
            key,
        }))
    }

    /// Writes a key beside the file in use. [`StagedKey::publish`] puts it in place.
    ///
    /// # Errors
    /// Refuses text that cannot be a key, and reports a folder that cannot be written.
    pub fn stage(
        &self,
        endpoint: &str,
        typed: &str,
        saved_at: Timestamp,
    ) -> Result<StagedKey, KeyError> {
        let key = (self.secret_of)(typed).ok_or(KeyError::Invalid)?;
        let contents = Contents {
            endpoint: endpoint.to_owned(),
            saved_at,
            key,
        };
        let text = Zeroizing::new(serde_json::to_string(&contents).map_err(|_| KeyError::Invalid)?);
        if text.len() as u64 > MAX_FILE {
            return Err(KeyError::Invalid);
        }
        // On Unix a temporary file starts readable by its owner only, and keeps that.
        let mut file =
            tempfile::NamedTempFile::new_in(&self.folder).map_err(|_| KeyError::Unavailable)?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.as_file().sync_all())
            .map_err(|_| KeyError::Unavailable)?;
        Ok(StagedKey {
            file,
            path: self.path(),
        })
    }

    /// Erases the file. Nothing to erase is not an error.
    ///
    /// # Errors
    /// Reports a file that could not be erased.
    pub fn remove(&self) -> Result<(), KeyError> {
        match std::fs::remove_file(self.path()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(KeyError::Unavailable)
            }
            _ => Ok(()),
        }
    }
}

impl StagedKey {
    /// Puts the key in place, over the one there was, in a single step.
    ///
    /// # Errors
    /// The file in use stays as it was.
    pub fn publish(self) -> Result<(), KeyError> {
        self.file
            .persist(self.path)
            .map(drop)
            .map_err(|_| KeyError::Unavailable)
    }
}

/// The rule of [`elzevir_app::source_servers::ServerPassword`]: spaces and accents may be
/// part of it.
fn password_of(typed: &str) -> Option<&str> {
    elzevir_app::source_servers::ServerPassword::new(typed).map(|_| typed)
}

/// The rule of [`elzevir_app::interlibrary::partner_system::SecurityCode`].
fn code_of(typed: &str) -> Option<&str> {
    elzevir_app::interlibrary::partner_system::SecurityCode::new(typed)
        .ok()
        .map(|_| typed.trim())
}

/// The rule of [`elzevir_app::sign_in_providers::ClientSecret`].
fn sign_in_secret_of(typed: &str) -> Option<&str> {
    elzevir_app::sign_in_providers::ClientSecret::new(typed).map(|_| typed.trim())
}

/// The rule of [`elzevir_app::edi::ServerSecret`], of a password or of a key.
fn vendor_secret_of(typed: &str) -> Option<&str> {
    use elzevir_app::edi::{SecretKind, ServerSecret};
    (SecretKind::ALL.into_iter())
        .any(|kind| ServerSecret::new(kind, typed).is_some())
        .then_some(typed)
}

fn key_of(typed: &str) -> Option<&str> {
    // A copied key often brings a space or a line break along.
    let key = typed.trim();
    let valid =
        !key.is_empty() && key.len() <= MAX_KEY && key.bytes().all(|b| b.is_ascii_graphic());
    valid.then_some(key)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "synthetic files")]
    use super::*;

    const ADDRESS: &str = "https://api.example.org/v1/messages";
    const KEY: &str = "fictional-key-0123456789-wxyz";

    fn save(file: &KeyFile, key: &str) {
        file.stage(ADDRESS, key, Timestamp::UNIX_EPOCH)
            .unwrap()
            .publish()
            .unwrap();
    }

    #[test]
    fn a_key_is_kept_for_one_address_and_replaced_whole() {
        let folder = tempfile::tempdir().unwrap();
        let file = KeyFile::of(folder.path());
        assert!(file.read().unwrap().is_none());
        save(&file, &format!("  {KEY}\n"));
        let stored = file.read().unwrap().unwrap();
        assert_eq!(stored.for_address(ADDRESS), Some(KEY));
        assert_eq!(stored.for_address("https://api.example.org/v1/other"), None);
        assert_eq!(stored.ending(), Some("wxyz"));
        assert_eq!(stored.saved_at(), Timestamp::UNIX_EPOCH);
        assert!(!format!("{stored:?} {file:?}").contains(KEY));

        save(&file, r#"short"\key"#);
        let stored = file.read().unwrap().unwrap();
        assert_eq!(stored.for_address(ADDRESS), Some(r#"short"\key"#));
        assert_eq!(stored.ending(), None);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        file.remove().unwrap();
        file.remove().unwrap();
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_staged_key_that_is_not_published_leaves_no_trace() {
        let folder = tempfile::tempdir().unwrap();
        let file = KeyFile::of(folder.path());
        save(&file, KEY);
        drop(
            file.stage(ADDRESS, "another-key-entirely", Timestamp::UNIX_EPOCH)
                .unwrap(),
        );
        assert_eq!(
            file.read().unwrap().unwrap().for_address(ADDRESS),
            Some(KEY)
        );
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn text_that_cannot_be_a_key_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = KeyFile::of(folder.path());
        for typed in [
            "",
            "  ",
            "two words",
            "acentuação",
            &"x".repeat(MAX_KEY + 1),
        ] {
            let staged = file.stage(ADDRESS, typed, Timestamp::UNIX_EPOCH);
            assert_eq!(staged.err(), Some(KeyError::Invalid), "{typed}");
        }
    }

    #[test]
    fn a_password_of_a_server_is_kept_as_typed_for_its_address() {
        let folder = tempfile::tempdir().unwrap();
        let name = KeyFile::draw(folder.path(), Secrets::ServerPasswords).unwrap();
        let file = KeyFile::own(folder.path(), Secrets::ServerPasswords, &name);
        let address = "z3950://z.example.org:210";
        for refused in ["", "two\nlines", &"x".repeat(201)] {
            let staged = file.stage(address, refused, Timestamp::UNIX_EPOCH);
            assert_eq!(staged.err(), Some(KeyError::Invalid));
        }
        let password = " senha fictícia ";
        file.stage(address, password, Timestamp::UNIX_EPOCH)
            .unwrap()
            .publish()
            .unwrap();
        let kept = file.read().unwrap().unwrap();
        assert_eq!(kept.for_address(address), Some(password));
        assert_eq!(kept.for_address("z3950://other.example.org:210"), None);
        // The keys of people are another folder.
        KeyFile::keep_only(folder.path(), Secrets::OwnKeys, &[]).unwrap();
        assert!(file.read().unwrap().is_some());
        KeyFile::keep_only(folder.path(), Secrets::ServerPasswords, &[]).unwrap();
        assert!(file.read().unwrap().is_none());
    }

    #[test]
    fn a_damaged_file_is_told_apart_from_no_key() {
        let folder = tempfile::tempdir().unwrap();
        let file = KeyFile::of(folder.path());
        save(&file, KEY);
        // Keeps the private mode of the file while changing what it says.
        for text in ["", "{}", "not json", &" ".repeat(9000)] {
            std::fs::write(file.path(), text).unwrap();
            assert_eq!(file.read().err(), Some(KeyError::Malformed));
        }
        file.remove().unwrap();
        std::fs::create_dir(file.path()).unwrap();
        assert_eq!(file.read().err(), Some(KeyError::NotRegular));
    }

    #[test]
    fn the_keys_of_people_are_apart_and_those_of_nobody_go() {
        let folder = tempfile::tempdir().unwrap();
        KeyFile::keep_only(folder.path(), Secrets::OwnKeys, &[]).unwrap();
        let library = KeyFile::of(folder.path());
        save(&library, KEY);
        let names: Vec<String> = (0..2)
            .map(|_| KeyFile::draw(folder.path(), Secrets::OwnKeys).unwrap())
            .collect();
        assert_ne!(names[0], names[1]);
        for name in &names {
            save(&KeyFile::own(folder.path(), Secrets::OwnKeys, name), name);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let own = std::fs::metadata(folder.path().join(OWN_KEYS)).unwrap();
            assert_eq!(own.permissions().mode() & 0o777, 0o700);
        }
        KeyFile::keep_only(folder.path(), Secrets::OwnKeys, &[&names[1]]).unwrap();
        let read = |name: &str| {
            KeyFile::own(folder.path(), Secrets::OwnKeys, name)
                .read()
                .unwrap()
        };
        assert!(read(&names[0]).is_none());
        assert_eq!(
            read(&names[1]).unwrap().for_address(ADDRESS),
            Some(names[1].as_str())
        );
        assert!(library.read().unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn only_a_private_regular_file_is_read() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let folder = tempfile::tempdir().unwrap();
        let file = KeyFile::of(folder.path());
        save(&file, KEY);
        let mode = std::fs::metadata(file.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(file.read().err(), Some(KeyError::OpenToOthers));
        let elsewhere = folder.path().join("elsewhere");
        std::fs::rename(file.path(), &elsewhere).unwrap();
        symlink(&elsewhere, file.path()).unwrap();
        assert_eq!(file.read().err(), Some(KeyError::NotRegular));
    }
}
