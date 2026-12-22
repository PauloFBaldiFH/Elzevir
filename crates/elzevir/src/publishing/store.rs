// SPDX-License-Identifier: GPL-3.0-or-later
//! The certificate, the account with the authority and the attempts, private to the server.

use super::Problem;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::Read as _,
    path::{Path, PathBuf},
};

const LIMIT: u64 = 256 * 1024;

/// Reads a bounded regular file, never a link.
pub(super) fn read(path: &Path, limit: u64) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    if crate::backup_archive::regular(path)? > limit {
        return Err("publication record exceeds limit".to_owned());
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    std::fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|_| "publication record unavailable")?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > limit) {
        return Err("publication record exceeds limit".to_owned());
    }
    Ok(bytes)
}

/// A certificate as the authority delivered it, with its private key.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Certificate {
    pub(super) directory: String,
    pub(super) names: Vec<String>,
    pub(super) chain: String,
    pub(super) key: String,
}

impl Drop for Certificate {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.key);
    }
}

/// The account that asked for the certificates of one authority.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Account {
    pub(super) directory: String,
    pub(super) credentials: instant_acme::AccountCredentials,
}

/// Attempts since the last success, kept so that a restart does not repeat them at once.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Attempts {
    pub(super) directory: String,
    pub(super) names: Vec<String>,
    /// Failures in a row.
    pub(super) failures: u32,
    /// The attempts of the last hour, in seconds since the epoch.
    pub(super) recent: Vec<i64>,
    /// When the server tries again by itself.
    pub(super) next: Option<i64>,
    pub(super) problem: Option<Problem>,
}

/// The private folder of the publication.
#[derive(Clone)]
pub(super) struct Store {
    data: PathBuf,
    folder: PathBuf,
}

impl Store {
    pub(super) fn new(data: &Path) -> Self {
        Self {
            data: data.to_owned(),
            folder: data.join("https"),
        }
    }

    /// `None` when the record is missing or damaged: it can always be made again.
    fn load<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        serde_json::from_slice(&read(&self.folder.join(name), LIMIT).ok()?).ok()
    }

    fn save(&self, name: &str, record: &impl Serialize) -> Result<(), String> {
        crate::backup_cli::make_directory(&self.folder)?;
        crate::file_owner::private_tree(&self.folder, &self.data)?;
        let bytes = zeroize::Zeroizing::new(
            serde_json::to_vec(record).map_err(|_| "cannot encode the publication record")?,
        );
        crate::private_record::publish(&self.data, &self.folder.join(name), &bytes)
    }

    pub(super) fn certificate(&self) -> Option<Certificate> {
        self.load("certificate.json")
    }

    pub(super) fn save_certificate(&self, certificate: &Certificate) -> Result<(), String> {
        self.save("certificate.json", certificate)
    }

    pub(super) fn account(&self) -> Option<Account> {
        self.load("account.json")
    }

    pub(super) fn save_account(&self, account: &Account) -> Result<(), String> {
        self.save("account.json", account)
    }

    pub(super) fn attempts(&self) -> Attempts {
        self.load("attempts.json").unwrap_or_default()
    }

    pub(super) fn save_attempts(&self, attempts: &Attempts) -> Result<(), String> {
        self.save("attempts.json", attempts)
    }
}
