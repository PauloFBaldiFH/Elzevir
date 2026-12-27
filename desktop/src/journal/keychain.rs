// SPDX-License-Identifier: GPL-3.0-or-later
//! The key of the journal, which lives in the keychain of the system and in no file:
//! the Windows Credential Manager, the macOS Keychain, or the Secret Service on Linux.

use std::sync::Arc;

#[cfg(target_os = "macos")]
use apple_native_keyring_store::keychain::Store;
use keyring_core::{CredentialStore, Entry, Error};
#[cfg(windows)]
use windows_native_keyring_store::Store;
#[cfg(target_os = "linux")]
use zbus_secret_service_keyring_store::Store;
use zeroize::Zeroizing;

/// Bytes of the key.
pub(crate) const KEY_BYTES: usize = 32;
/// A key, wiped from memory when it is no longer used.
pub(crate) type Key = Zeroizing<[u8; KEY_BYTES]>;

/// The name under which the keychain shows the entry.
const SERVICE: &str = "io.github.paulofbaldifh.elzevir";
const ENTRY: &str = "offline-journal";

/// Why the keychain gave no answer, in its own words.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct KeychainError(pub(crate) String);

/// Where the key is kept.
pub(crate) trait Keys: Send + Sync {
    /// The key, or `None` when there is none.
    fn read(&self) -> Result<Option<Key>, KeychainError>;
    /// Keeps `key` in the place of the one before it.
    fn keep(&self, key: &Key) -> Result<(), KeychainError>;
    /// Erases the key.
    fn erase(&self) -> Result<(), KeychainError>;
}

/// The keychain of the person signed in to the system.
pub(crate) struct Keychain;

impl Keychain {
    /// Asked anew each time: a keychain that did not answer may answer later.
    fn entry() -> Result<Entry, KeychainError> {
        let refused = |error: Error| KeychainError(error.to_string());
        let store: Arc<CredentialStore> = Store::new().map_err(refused)?;
        store.build(SERVICE, ENTRY, None).map_err(refused)
    }
}

impl Keys for Keychain {
    fn read(&self) -> Result<Option<Key>, KeychainError> {
        match Self::entry()?.get_secret().map(Zeroizing::new) {
            // An entry of another length is not a key of ours, so what it closed is lost.
            Ok(secret) => Ok(<[u8; KEY_BYTES]>::try_from(secret.as_slice())
                .ok()
                .map(Zeroizing::new)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(KeychainError(error.to_string())),
        }
    }

    fn keep(&self, key: &Key) -> Result<(), KeychainError> {
        Self::entry()?
            .set_secret(key.as_slice())
            .map_err(|error| KeychainError(error.to_string()))
    }

    fn erase(&self) -> Result<(), KeychainError> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(KeychainError(error.to_string())),
        }
    }
}
