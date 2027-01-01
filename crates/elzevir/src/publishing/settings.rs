// SPDX-License-Identifier: GPL-3.0-or-later
//! What the operator chose to publish, kept in the data folder and never in a backup.

use crate::access_config::StaffMode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FILE: &str = "publication.toml";
const LIMIT: u64 = 8 * 1024;

/// The directory of Let's Encrypt, the authority when the operator names no other.
const LETS_ENCRYPT: &str = "https://acme-v02.api.letsencrypt.org/directory";

/// How visits reach the library.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Via {
    /// Straight to this computer, with the server's own certificate.
    #[default]
    Direct,
    /// Through a tunnel in the library's own Cloudflare account.
    Tunnel,
}

/// One publication, exactly as the operator confirmed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    /// The name visitors type.
    pub(crate) name: String,
    /// The port of this computer; visitors always use 443 of the public address. Through a
    /// tunnel only programs of this computer reach it.
    pub(crate) port: u16,
    /// How visits reach the library.
    #[serde(default)]
    pub(crate) via: Via,
    /// Whether the staff area answers on the internet too.
    #[serde(default)]
    pub(crate) staff: bool,
    /// The `https` directory of another ACME authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) authority: Option<String>,
    /// The root certificate, in PEM, of that authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) authority_root: Option<PathBuf>,
}

/// Why a publication cannot be accepted as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("the name must be a full internet name, such as library.example.org")]
    Name,
    #[error("the port must be 1024 and above, or 443 without a tunnel")]
    Port,
    #[error("the name must be the catalog's name in the [staff] configuration")]
    CatalogName,
    #[error("the staff area has an address of its own here and is not published")]
    StaffListener,
    #[error(
        "the authority must be an https address, its root an absolute path, and a tunnel has none"
    )]
    Authority,
}

impl Settings {
    /// Normalizes the name and checks the choice against how the staff area is served.
    pub(crate) fn validate(&mut self, staff: &StaffMode) -> Result<(), Refusal> {
        self.name = elzevir_web::normalize_hostname(self.name.trim()).map_err(|_| Refusal::Name)?;
        let last = self.name.rsplit('.').next().unwrap_or_default();
        // One label is a name of the local network, and no name on the internet ends in digits.
        if !self.name.contains('.') || last.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Refusal::Name);
        }
        if self.port < 1024 && (self.port != 443 || self.via == Via::Tunnel) {
            return Err(Refusal::Port);
        }
        match staff {
            StaffMode::Hostname { catalog_host, .. } if *catalog_host == self.name => {}
            StaffMode::Hostname { .. } => return Err(Refusal::CatalogName),
            StaffMode::SeparateListener { .. } if self.staff => return Err(Refusal::StaffListener),
            StaffMode::SameAddress {}
            | StaffMode::SeparateListener { .. }
            | StaffMode::EncryptedNetwork { .. } => {}
        }
        let secure = self.authority.as_deref().is_none_or(|address| {
            address.len() <= 500
                && url::Url::parse(address).is_ok_and(|url| {
                    url.scheme() == "https" && url.has_host() && url.username().is_empty()
                })
        });
        let tunnel = self.via == Via::Tunnel;
        if !secure
            || (tunnel && (self.authority.is_some() || self.authority_root.is_some()))
            || self
                .authority_root
                .as_ref()
                .is_some_and(|p| !p.is_absolute())
        {
            return Err(Refusal::Authority);
        }
        Ok(())
    }

    /// The names the certificate covers, the catalog's first.
    pub(super) fn names(&self, staff: &StaffMode) -> Vec<String> {
        let mut names = vec![self.name.clone()];
        if let StaffMode::Hostname { staff_host, .. } = staff
            && self.staff
        {
            names.push(staff_host.clone());
        }
        names
    }

    pub(super) fn directory(&self) -> &str {
        self.authority.as_deref().unwrap_or(LETS_ENCRYPT)
    }
}

/// The publication in force, or `None` when the library is not published.
pub(super) fn load(data: &Path, staff: &StaffMode) -> Result<Option<Settings>, String> {
    let path = data.join(FILE);
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => {}
    }
    let bytes = super::store::read(&path, LIMIT)?;
    let source = std::str::from_utf8(&bytes).map_err(|_| "invalid publication")?;
    let mut settings: Settings = toml::from_str(source).map_err(|_| "invalid publication")?;
    settings
        .validate(staff)
        .map_err(|error| error.to_string())?;
    Ok(Some(settings))
}

/// Keeps the choice, or forgets it when the operator stops publishing.
pub(super) fn save(data: &Path, settings: Option<&Settings>) -> Result<(), String> {
    let path = data.join(FILE);
    let Some(settings) = settings else {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err("cannot remove the publication".to_owned())
            }
            _ => Ok(()),
        };
    };
    let text = toml::to_string_pretty(settings).map_err(|_| "cannot encode the publication")?;
    crate::private_record::publish(data, &path, text.as_bytes())
}
