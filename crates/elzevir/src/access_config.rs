// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed staff topology shared by configuration and local discovery metadata.

use elzevir_web::{AccessError, AccessPolicy};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum StaffMode {
    SameAddress {},
    Hostname {
        catalog_host: String,
        staff_host: String,
    },
    SeparateListener {
        listen: SocketAddr,
        #[serde(default)]
        allow_ips: Vec<String>,
    },
    /// Beside the main address, an HTTPS one for the other computers of the network.
    EncryptedNetwork {
        listen: SocketAddr,
    },
}

impl Default for StaffMode {
    fn default() -> Self {
        Self::SameAddress {}
    }
}

impl StaffMode {
    pub(crate) fn validate(&mut self, catalog: Option<SocketAddr>) -> Result<(), AccessError> {
        match self {
            Self::Hostname {
                catalog_host,
                staff_host,
            } => {
                *catalog_host = elzevir_web::normalize_hostname(catalog_host)?;
                *staff_host = elzevir_web::normalize_hostname(staff_host)?;
                AccessPolicy::hostnames(catalog_host, staff_host).map(drop)
            }
            Self::SeparateListener { listen, allow_ips } => {
                if listen.port() != 0 && catalog == Some(*listen) {
                    return Err(AccessError);
                }
                AccessPolicy::staff_only(allow_ips).map(drop)
            }
            Self::EncryptedNetwork { listen } if listen.port() != 0 && catalog == Some(*listen) => {
                Err(AccessError)
            }
            Self::SameAddress {} | Self::EncryptedNetwork { .. } => Ok(()),
        }
    }

    pub(crate) fn catalog_policy(&self) -> Result<AccessPolicy, AccessError> {
        match self {
            Self::SameAddress {} => Ok(AccessPolicy::default()),
            Self::Hostname {
                catalog_host,
                staff_host,
            } => AccessPolicy::hostnames(catalog_host, staff_host),
            Self::SeparateListener { .. } => Ok(AccessPolicy::catalog_only()),
            Self::EncryptedNetwork { .. } => Ok(AccessPolicy::staff_here_only()),
        }
    }

    /// The address of its own that the staff area has, and who enters by it. The policy of
    /// the protected address is its own ([`crate::local_https`]).
    pub(crate) fn staff_policy(&self) -> Result<Option<(SocketAddr, AccessPolicy)>, AccessError> {
        match self {
            Self::SeparateListener { listen, allow_ips } => {
                Ok(Some((*listen, AccessPolicy::staff_only(allow_ips)?)))
            }
            Self::EncryptedNetwork { listen } => Ok(Some((*listen, AccessPolicy::default()))),
            Self::SameAddress {} | Self::Hostname { .. } => Ok(None),
        }
    }

    /// Whether the other computers of the network bring the staff in by HTTPS alone.
    pub(crate) const fn is_protected(&self) -> bool {
        matches!(self, Self::EncryptedNetwork { .. })
    }

    /// The address of the listener beside the main one, when there is one.
    pub(crate) const fn second_listener(&self) -> Option<SocketAddr> {
        match self {
            Self::SeparateListener { listen, .. } | Self::EncryptedNetwork { listen } => {
                Some(*listen)
            }
            Self::SameAddress {} | Self::Hostname { .. } => None,
        }
    }

    pub(crate) fn observed(&self, address: Option<SocketAddr>) -> Self {
        match (self, address) {
            (Self::SeparateListener { allow_ips, .. }, Some(listen)) => Self::SeparateListener {
                listen,
                allow_ips: allow_ips.clone(),
            },
            (Self::EncryptedNetwork { .. }, Some(listen)) => Self::EncryptedNetwork { listen },
            _ => self.clone(),
        }
    }
}

/// Preserve host isolation for installations that still have a provisioned proxy.
pub(crate) fn check_previous_hosts(
    directory: &std::path::Path,
    current: &StaffMode,
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Intent {
        schema: u8,
        enforce_hosts: bool,
        catalog: String,
        staff: String,
    }
    #[derive(Deserialize)]
    struct Identity {
        schema: u8,
        ready: bool,
        #[serde(alias = "hosts")]
        hostnames: Option<Hosts>,
    }
    #[derive(Deserialize)]
    struct Hosts {
        opac: String,
        staff: String,
    }
    for (name, broker) in [
        ("secrets/cf-intent.json", false),
        ("secrets/broker.json", true),
    ] {
        let path = directory.join(name);
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("Cannot read previous host policy.".into()),
            Ok(_) => {}
        }
        let bytes = zeroize::Zeroizing::new(crate::installation::read_private(&path, 16384)?);
        let invalid = "Invalid previous host policy.";
        let hosts = if broker {
            let identity: Identity = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
            if identity.schema != 1 {
                return Err(invalid.into());
            }
            if !identity.ready {
                continue;
            }
            identity.hostnames.ok_or(invalid)?
        } else {
            let intent: Intent = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
            if intent.schema != 1 {
                return Err(invalid.into());
            }
            if !intent.enforce_hosts {
                continue;
            }
            Hosts {
                opac: intent.catalog,
                staff: intent.staff,
            }
        };
        let mut expected = StaffMode::Hostname {
            catalog_host: hosts.opac,
            staff_host: hosts.staff,
        };
        expected.validate(None).map_err(|_| invalid)?;
        if *current != expected {
            return Err(
                "The configured catalog and staff hostnames must match the previous proxy policy."
                    .into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod previous_policy_tests {
    use super::*;

    #[test]
    fn previous_host_policy_is_checked_before_local_http_starts() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = dir.path().join("secrets");
        std::fs::create_dir(&secrets).unwrap();
        let current = StaffMode::Hostname {
            catalog_host: "library.example".into(),
            staff_host: "staff.example".into(),
        };
        for (name, json) in [
            (
                "cf-intent.json",
                r#"{"schema":1,"enforce_hosts":true,"catalog":"library.example","staff":"staff.example"}"#,
            ),
            (
                "broker.json",
                r#"{"schema":1,"ready":true,"hostnames":{"opac":"library.example","staff":"staff.example"}}"#,
            ),
        ] {
            let path = secrets.join(name);
            std::fs::write(&path, json).unwrap();
            check_previous_hosts(dir.path(), &current).unwrap();
            assert!(check_previous_hosts(dir.path(), &StaffMode::default()).is_err());
            std::fs::write(&path, "{}").unwrap();
            assert!(check_previous_hosts(dir.path(), &current).is_err());
            std::fs::remove_file(path).unwrap();
        }
    }
}
