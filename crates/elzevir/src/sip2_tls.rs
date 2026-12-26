// SPDX-License-Identifier: GPL-3.0-or-later
//! The secure connection of the self-check terminals (docs/specs/circulation/sip2.md, item
//! 43): the certificate and its key, read from the files `[sip2]` names and read again when
//! they change, so that a renewed certificate needs no restart.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use jiff::Timestamp;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection};

/// Most bytes read of each file: a chain of a few certificates has some KiB.
const MAX_FILE: u64 = 256 * 1024;

/// Where the certificate and its key are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Files {
    /// The certificate and those that vouch for it, in PEM.
    pub(crate) certificate: PathBuf,
    /// Its private key, in PEM.
    pub(crate) key: PathBuf,
}

/// When each file was last written.
type Written = (SystemTime, SystemTime);

struct Loaded {
    written: Written,
    config: Arc<ServerConfig>,
    until: Timestamp,
}

/// The certificate in use.
pub(crate) struct Certificate {
    files: Files,
    loaded: Mutex<Loaded>,
}

impl Certificate {
    /// Reads the files.
    ///
    /// # Errors
    ///
    /// What is wrong with them, without a word of the key.
    pub(crate) fn open(files: Files) -> Result<Self, String> {
        let loaded = Mutex::new(load(&files)?);
        Ok(Self { files, loaded })
    }

    /// The last moment it holds.
    pub(crate) fn until(&self) -> Timestamp {
        self.loaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .until
    }

    /// The server's side of a new connection, with the certificate as the files have it now.
    /// Files that are being replaced, or are wrong, leave the one in use.
    pub(crate) fn accept(&self) -> Result<ServerConnection, rustls::Error> {
        let config = {
            let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
            if written(&self.files).is_ok_and(|now| now != loaded.written)
                && let Ok(read) = load(&self.files)
            {
                *loaded = read;
            }
            Arc::clone(&loaded.config)
        };
        ServerConnection::new(config)
    }
}

fn written(files: &Files) -> Result<Written, String> {
    let of = |path: &Path| {
        fs::metadata(path)
            .and_then(|found| found.modified())
            .map_err(|error| format!("{}: {error}", path.display()))
    };
    Ok((of(&files.certificate)?, of(&files.key)?))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let failed = |error: std::io::Error| format!("{}: {error}", path.display());
    if fs::metadata(path).map_err(failed)?.len() > MAX_FILE {
        return Err(format!("{}: too large for a certificate", path.display()));
    }
    fs::read(path).map_err(failed)
}

fn load(files: &Files) -> Result<Loaded, String> {
    // Before the contents: files written meanwhile are read again at the next connection.
    let written = written(files)?;
    let named = |path: &Path, what: &str| format!("{}: {what}", path.display());
    let chain = CertificateDer::pem_slice_iter(&read(&files.certificate)?)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| named(&files.certificate, "not a certificate in PEM"))?;
    let key = PrivateKeyDer::from_pem_slice(&read(&files.key)?)
        .map_err(|_| named(&files.key, "not a private key in PEM"))?;
    let until = chain
        .first()
        .and_then(|first| x509_parser::parse_x509_certificate(first).ok())
        .and_then(|(_, parsed)| {
            Timestamp::from_second(parsed.validity().not_after.timestamp()).ok()
        })
        .ok_or_else(|| named(&files.certificate, "not a certificate in PEM"))?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_no_client_auth().with_single_cert(chain, key))
        .map_err(|_| "the certificate and its key do not match".to_owned())?;
    Ok(Loaded {
        written,
        config: Arc::new(config),
        until,
    })
}
