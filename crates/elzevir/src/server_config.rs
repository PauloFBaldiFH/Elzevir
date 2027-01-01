// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit, bounded server configuration. CLI overrides never rewrite the file.

use std::io::Read;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::toml_fault::Fault;

const MAX_BYTES: usize = 64 * 1024;

/// Default port: unassigned in the IANA registry and away from the 8080,
/// 8000 and 3000 that development servers and other library systems take.
pub(crate) const DEFAULT_PORT: u16 = 7390;

/// Default listen address: loopback only, so a first start exposes nothing.
pub(crate) fn default_listen() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT))
}

/// The existing server flags plus an optional configuration file.
#[derive(clap::Args, Clone, Default)]
pub(crate) struct ServeArgs {
    /// TOML configuration file (paths inside it are relative to its directory).
    #[arg(long)]
    pub(crate) config: Option<PathBuf>,
    /// Institution data directory (overrides the configuration file).
    #[arg(long)]
    pub(crate) data_dir: Option<PathBuf>,
    /// Address to listen on (default: 127.0.0.1:7390).
    #[arg(long)]
    pub(crate) listen: Option<SocketAddr>,
    /// Allow plain-HTTP cookies; use =false to override a true configuration value.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    pub(crate) insecure_cookies: Option<bool>,
    /// Base of the BIBFRAME export IRIs; defaults to the requested host's /bibframe.
    #[arg(long)]
    iri_base: Option<String>,
    /// Override the operating-system language.
    #[arg(long, value_parser = ["en", "pt-BR"])]
    pub(crate) lang: Option<String>,
    /// Most threads for blocking work, 1 to 512 (default: two per core, 4 to 16).
    #[arg(long)]
    pub(crate) blocking_threads: Option<usize>,
}

/// Validated options used to start one institution's server.
pub(crate) struct Settings {
    pub(crate) institution_name: Option<String>,
    pub(crate) lang: String,
    pub(crate) staff: crate::access_config::StaffMode,
    pub(crate) data_dir: PathBuf,
    pub(crate) listen: SocketAddr,
    pub(crate) insecure_cookies: bool,
    pub(crate) iri_base: Option<String>,
    /// The address readers reach the server at, which exports write a deposit's `856` with
    /// (docs/specs/repository/deposit.md, item 26).
    pub(crate) public_address: Option<String>,
    /// The address the staff open Elzevir at, when it is not the one above
    /// (docs/specs/operations/configuration.md, item 2).
    pub(crate) staff_address: Option<String>,
    /// Most threads for blocking work, when the installation sets it
    /// (docs/specs/operations/configuration.md, item 2).
    pub(crate) blocking_threads: Option<usize>,
    /// The servers of the library in front of this one.
    pub(crate) trusted_proxies: Vec<String>,
}

/// Most blocking threads an installation may ask for: Tokio's own default.
const MAX_BLOCKING_THREADS: usize = 512;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct FileConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    institution: Option<Institution>,
    server: Server,
    staff: crate::access_config::StaffMode,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Institution {
    name: String,
}

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Server {
    data_dir: Option<PathBuf>,
    listen: SocketAddr,
    insecure_cookies: bool,
    iri_base: Option<String>,
    /// The address readers reach the server at, such as `https://library.example`.
    #[serde(skip_serializing_if = "Option::is_none")]
    public_address: Option<String>,
    /// The address the staff open Elzevir at, such as `https://staff.library.example`.
    #[serde(skip_serializing_if = "Option::is_none")]
    staff_address: Option<String>,
    /// Interface language; `--lang` overrides it, the system's applies without either.
    #[serde(skip_serializing_if = "Option::is_none")]
    lang: Option<String>,
    /// Most threads for blocking work; two per core, 4 to 16, without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    blocking_threads: Option<usize>,
    /// The servers in front of this one that say who each visitor is; none without it
    /// (docs/specs/operations/access-addresses.md, §9).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    trusted_proxies: Vec<String>,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            data_dir: None,
            listen: default_listen(),
            insecure_cookies: false,
            iri_base: None,
            public_address: None,
            staff_address: None,
            lang: None,
            blocking_threads: None,
            trusted_proxies: Vec::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ConfigError {
    #[error("invalid staff access configuration")]
    InvalidAccess,
    #[error("cannot read configuration {}: {source}", path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("configuration {} exceeds 64 KiB", .0.display())]
    TooLarge(PathBuf),
    #[error("invalid configuration {} at line {}, column {}: {fault}", path.display(), fault.line, fault.column)]
    Invalid { path: PathBuf, fault: Fault },
    #[error("set server.data_dir in the configuration or pass --data-dir")]
    MissingDataDir,
    #[error("data directory must not be empty")]
    EmptyDataDir,
    #[error("institution name must contain 1 to 200 characters and no control characters")]
    InvalidName,
    #[error("language must be en or pt-BR")]
    InvalidLanguage,
    #[error(
        "server.public_address must be an http:// or https:// address without a query, fragment or trailing slash"
    )]
    InvalidPublicAddress,
    #[error(
        "server.staff_address must be an http:// or https:// address without a query, fragment or trailing slash"
    )]
    InvalidStaffAddress,
    #[error("blocking threads must be a number from 1 to 512")]
    InvalidBlockingThreads,
    #[error(
        "server.trusted_proxies must be up to 32 addresses or networks, none so large that it takes in anyone"
    )]
    InvalidProxies,
    #[error("cannot serialize initialization configuration")]
    Serialize,
}

impl ServeArgs {
    pub(crate) fn for_status(config: Option<PathBuf>, data_dir: Option<PathBuf>) -> Self {
        Self {
            config,
            data_dir,
            listen: None,
            insecure_cookies: None,
            iri_base: None,
            lang: None,
            blocking_threads: None,
        }
    }

    pub(crate) fn resolve(self) -> Result<Settings, ConfigError> {
        let mut file = match &self.config {
            Some(path) => load(path)?,
            None => FileConfig::default(),
        };
        file.staff
            .validate(Some(self.listen.unwrap_or(file.server.listen)))
            .map_err(|_| ConfigError::InvalidAccess)?;
        let server = file.server;
        let from_file = server.data_dir.map(|directory| {
            if directory.is_absolute() {
                directory
            } else {
                self.config
                    .as_deref()
                    .and_then(Path::parent)
                    .unwrap_or_else(|| Path::new("."))
                    .join(directory)
            }
        });
        let data_dir = self
            .data_dir
            .or(from_file)
            .ok_or(ConfigError::MissingDataDir)?;
        if data_dir.as_os_str().is_empty() {
            return Err(ConfigError::EmptyDataDir);
        }
        let blocking_threads = self.blocking_threads.or(server.blocking_threads);
        if blocking_threads.is_some_and(|threads| !valid_blocking_threads(threads)) {
            return Err(ConfigError::InvalidBlockingThreads);
        }
        elzevir_web::TrustedProxies::new(&server.trusted_proxies)
            .map_err(|_| ConfigError::InvalidProxies)?;
        Ok(Settings {
            trusted_proxies: server.trusted_proxies,
            blocking_threads,
            lang: crate::first_use::language(self.lang.as_deref().or(server.lang.as_deref()))
                .to_owned(),
            institution_name: file.institution.map(|institution| institution.name),
            staff: file.staff,
            data_dir,
            listen: self.listen.unwrap_or(server.listen),
            insecure_cookies: self.insecure_cookies.unwrap_or(server.insecure_cookies),
            iri_base: self.iri_base.or(server.iri_base),
            public_address: server.public_address,
            staff_address: server.staff_address,
        })
    }
}

fn load(path: &Path) -> Result<FileConfig, ConfigError> {
    let read_error = |source| ConfigError::Read {
        path: path.to_owned(),
        source,
    };
    let file = std::fs::File::open(path).map_err(read_error)?;
    let mut source = String::new();
    file.take(u64::try_from(MAX_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_string(&mut source)
        .map_err(read_error)?;
    if source.len() > MAX_BYTES {
        return Err(ConfigError::TooLarge(path.to_owned()));
    }
    let mut config: FileConfig =
        toml::from_str(&source).map_err(|error: toml::de::Error| ConfigError::Invalid {
            path: path.to_owned(),
            fault: Fault::of(&source, &error, |name| {
                crate::config::has_section(name)
                    .then_some("the other elzevir.toml, the one inside the data directory")
            }),
        })?;
    config.validate()?;
    Ok(config)
}

/// Whether this file, the one of `elzevir init`, takes a section with this name.
pub(crate) fn has_section(name: &str) -> bool {
    match toml::from_str::<FileConfig>(&format!("[{name}]\n")) {
        Ok(_) => true,
        Err(error) => !error.message().starts_with("unknown field"),
    }
}

impl FileConfig {
    fn validate(&mut self) -> Result<(), ConfigError> {
        self.staff
            .validate(None)
            .map_err(|_| ConfigError::InvalidAccess)?;
        if let Some(institution) = &self.institution {
            validate_name(&institution.name)?;
        }
        if self
            .server
            .lang
            .as_deref()
            .is_some_and(|lang| !LANGUAGES.contains(&lang))
        {
            return Err(ConfigError::InvalidLanguage);
        }
        if self
            .server
            .data_dir
            .as_ref()
            .is_some_and(|dir| dir.as_os_str().is_empty())
        {
            return Err(ConfigError::EmptyDataDir);
        }
        if self
            .server
            .public_address
            .as_deref()
            .is_some_and(|address| !valid_public_address(address))
        {
            return Err(ConfigError::InvalidPublicAddress);
        }
        if self
            .server
            .staff_address
            .as_deref()
            .is_some_and(|address| !valid_public_address(address))
        {
            return Err(ConfigError::InvalidStaffAddress);
        }
        if self
            .server
            .blocking_threads
            .is_some_and(|threads| !valid_blocking_threads(threads))
        {
            return Err(ConfigError::InvalidBlockingThreads);
        }
        Ok(())
    }
}

impl Settings {
    /// The address the staff open Elzevir at, for a site that has to send a browser back to
    /// it: the one configured, or what the public address and the staff topology say. A
    /// separate listener, and the protected address of the network, are told by nothing else.
    pub(crate) fn address_of_staff(&self) -> Option<String> {
        use crate::access_config::StaffMode;
        if self.staff_address.is_some() {
            return self.staff_address.clone();
        }
        let public = self.public_address.as_deref()?;
        match &self.staff {
            StaffMode::SameAddress {} => Some(public.to_owned()),
            StaffMode::Hostname { staff_host, .. } => {
                let mut address = url::Url::parse(public).ok()?;
                address.set_host(Some(staff_host)).ok()?;
                Some(address.as_str().trim_end_matches('/').to_owned())
            }
            StaffMode::SeparateListener { .. } | StaffMode::EncryptedNetwork { .. } => None,
        }
    }
}

/// Whether an installation may ask for `threads` blocking threads.
fn valid_blocking_threads(threads: usize) -> bool {
    (1..=MAX_BLOCKING_THREADS).contains(&threads)
}

/// Whether `address` is a web address the exports can put a path after: `http://` or
/// `https://`, a host, an optional path, and no query, fragment, space or trailing `/`.
pub(crate) fn valid_public_address(address: &str) -> bool {
    let Some(rest) = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    address.len() <= 200
        && !host.is_empty()
        && !rest.ends_with('/')
        && !rest
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '@' | '\\'))
}

/// Languages of the interface, as `--lang` accepts them.
pub(crate) const LANGUAGES: [&str; 2] = ["en", "pt-BR"];

pub(crate) fn validate_name(name: &str) -> Result<(), ConfigError> {
    if name.trim().is_empty()
        || name.trim().chars().count() > 200
        || name.chars().any(char::is_control)
    {
        return Err(ConfigError::InvalidName);
    }
    Ok(())
}

/// Serializes the same schema that `serve --config` validates.
pub(crate) fn render_init(
    name: &str,
    data_dir: &Path,
    listen: SocketAddr,
    insecure_cookies: bool,
    language: Option<&str>,
) -> Result<String, ConfigError> {
    validate_name(name)?;
    let mut config = FileConfig {
        institution: Some(Institution {
            name: name.trim().to_owned(),
        }),
        staff: crate::access_config::StaffMode::default(),
        server: Server {
            data_dir: Some(data_dir.to_owned()),
            listen,
            insecure_cookies,
            iri_base: None,
            public_address: None,
            staff_address: None,
            lang: language.map(str::to_owned),
            blocking_threads: None,
            trusted_proxies: Vec::new(),
        },
    };
    config.validate()?;
    let source = toml::to_string_pretty(&config).map_err(|_| ConfigError::Serialize)?;
    if source.len() > MAX_BYTES {
        return Err(ConfigError::Serialize);
    }
    Ok(source)
}

/// Captures the effective server configuration, including command-line overrides.
pub(crate) fn snapshot(settings: &Settings) -> Result<String, ConfigError> {
    toml::to_string_pretty(&FileConfig {
        institution: settings
            .institution_name
            .as_ref()
            .map(|name| Institution { name: name.clone() }),
        staff: settings.staff.clone(),
        server: Server {
            data_dir: Some(settings.data_dir.clone()),
            listen: settings.listen,
            insecure_cookies: settings.insecure_cookies,
            iri_base: settings.iri_base.clone(),
            public_address: settings.public_address.clone(),
            staff_address: settings.staff_address.clone(),
            lang: Some(settings.lang.clone()),
            blocking_threads: settings.blocking_threads,
            trusted_proxies: settings.trusted_proxies.clone(),
        },
    })
    .map_err(|_| ConfigError::Serialize)
}

/// Relocates a validated backup without losing the institution's access policy.
pub(crate) fn relocate(source: &str, directory: &Path) -> Result<String, String> {
    let mut config: FileConfig =
        toml::from_str(source).map_err(|_| "invalid restored server configuration")?;
    config
        .validate()
        .map_err(|_| "invalid restored server configuration")?;
    config
        .staff
        .validate(Some(config.server.listen))
        .map_err(|_| "invalid restored access policy")?;
    config.server.data_dir = Some(directory.to_owned());
    toml::to_string_pretty(&config).map_err(|_| "cannot relocate server configuration".to_owned())
}

/// Gives a restored configuration its folder and an address this computer has.
/// Returns the text and the library's name.
pub(crate) fn adopt(
    source: &str,
    directory: &Path,
    listen: impl FnOnce(SocketAddr) -> SocketAddr,
) -> Result<(String, Option<String>), String> {
    let mut config: FileConfig =
        toml::from_str(source).map_err(|_| "invalid restored server configuration")?;
    config.server.data_dir = Some(directory.to_owned());
    let saved = config.server.listen;
    config.server.listen = listen(saved);
    if config.staff.validate(Some(config.server.listen)).is_err() {
        // The access policy was written for the address it came with.
        config.server.listen = saved;
    }
    let name = config.institution.as_ref().map(|i| i.name.clone());
    let text = toml::to_string_pretty(&config)
        .map_err(|_| "cannot adopt the restored server configuration")?;
    Ok((text, name))
}

/// The name of the library in a server configuration, when it has one.
pub(crate) fn library_name(source: &str) -> Option<String> {
    let config: FileConfig = toml::from_str(source).ok()?;
    config.institution.map(|institution| institution.name)
}

/// Changes only the listen port, as chosen in the port-conflict dialog.
pub(crate) fn with_port(source: &str, port: u16) -> Result<String, String> {
    let mut config: FileConfig =
        toml::from_str(source).map_err(|_| "invalid server configuration")?;
    config.server.listen.set_port(port);
    config
        .validate()
        .map_err(|_| "invalid server configuration")?;
    config
        .staff
        .validate(Some(config.server.listen))
        .map_err(|_| "invalid access policy for the new port")?;
    toml::to_string_pretty(&config).map_err(|_| "cannot encode server configuration".to_owned())
}

/// The settings the panel edits.
pub(crate) struct Edit {
    pub(crate) name: String,
    pub(crate) listen: SocketAddr,
    pub(crate) lang: String,
}

/// Changes the institution name, listen address and language, keeping the
/// rest of the configuration.
pub(crate) fn with_settings(source: &str, edit: Edit) -> Result<String, String> {
    let mut config: FileConfig =
        toml::from_str(source).map_err(|_| "invalid server configuration")?;
    config.institution = Some(Institution {
        name: edit.name.trim().to_owned(),
    });
    config.server.listen = edit.listen;
    config.server.lang = Some(edit.lang);
    config.validate().map_err(|_| "invalid name or language")?;
    config
        .staff
        .validate(Some(config.server.listen))
        .map_err(|_| "invalid access policy for the new address")?;
    toml::to_string_pretty(&config).map_err(|_| "cannot encode server configuration".to_owned())
}

/// How a configuration serves the staff area.
pub(crate) fn staff(source: &str) -> Result<crate::access_config::StaffMode, String> {
    toml::from_str::<FileConfig>(source)
        .map(|config| config.staff)
        .map_err(|_| "invalid server configuration".to_owned())
}

/// Why who opens the library on its network cannot change as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NetworkRefusal {
    #[error("the staff address was set by hand and is changed in the configuration")]
    Custom,
    #[error("this installation only accepts staff over a protected connection")]
    Protected,
    #[error("no free port for the staff area")]
    Port,
    #[error("invalid server configuration")]
    Invalid,
}

/// Changes who opens the library from other computers of the network and nothing else:
/// `here` is this computer alone, `catalog` leaves the staff area on it, `protected` opens
/// both with the staff area over HTTPS, and `all` opens both without protection.
/// `staff_port` finds a free port of this computer for a staff area of its own.
pub(crate) fn with_reach(
    source: &str,
    reach: &str,
    staff_port: impl FnOnce(SocketAddr) -> Option<u16>,
) -> Result<String, NetworkRefusal> {
    use crate::access_config::StaffMode;
    use std::net::Ipv4Addr;
    let mut config: FileConfig = toml::from_str(source).map_err(|_| NetworkRefusal::Invalid)?;
    let now = elzevir_panel::network_reach(
        config.server.listen,
        &crate::addresses::presentation(&config.staff),
    )
    .ok_or(NetworkRefusal::Custom)?;
    if now == reach {
        return Ok(source.to_owned());
    }
    let port = config.server.listen.port();
    match reach {
        "here" => {
            config.server.listen = (Ipv4Addr::LOCALHOST, port).into();
            config.staff = StaffMode::SameAddress {};
        }
        "catalog" | "protected" | "all" => {
            // An address chosen for one network interface stays.
            if config.server.listen.ip().is_loopback() {
                config.server.listen = (Ipv4Addr::UNSPECIFIED, port).into();
            }
            if reach == "all" {
                if !config.server.insecure_cookies {
                    return Err(NetworkRefusal::Protected);
                }
                config.staff = StaffMode::SameAddress {};
            } else if reach == "protected" {
                let mut listen = config.server.listen;
                listen.set_port(staff_port(listen).ok_or(NetworkRefusal::Port)?);
                config.staff = StaffMode::EncryptedNetwork { listen };
            } else if !matches!(config.staff, StaffMode::SeparateListener { .. }) {
                let here = (Ipv4Addr::LOCALHOST, port).into();
                let port = staff_port(here).ok_or(NetworkRefusal::Port)?;
                config.staff = StaffMode::SeparateListener {
                    listen: (Ipv4Addr::LOCALHOST, port).into(),
                    allow_ips: Vec::new(),
                };
            }
        }
        _ => return Err(NetworkRefusal::Invalid),
    }
    config.validate().map_err(|_| NetworkRefusal::Invalid)?;
    config
        .staff
        .validate(Some(config.server.listen))
        .map_err(|_| NetworkRefusal::Invalid)?;
    toml::to_string_pretty(&config).map_err(|_| NetworkRefusal::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> ServeArgs {
        ServeArgs {
            config: None,
            data_dir: Some("local-data".into()),
            listen: None,
            insecure_cookies: None,
            iri_base: None,
            lang: None,
            blocking_threads: None,
        }
    }

    #[test]
    fn blocking_threads_come_from_the_command_line_before_the_file() {
        assert_eq!(args().resolve().unwrap().blocking_threads, None);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("elzevir.toml");
        std::fs::write(
            &path,
            "[server]\ndata_dir = \"data\"\nblocking_threads = 6\n",
        )
        .unwrap();
        let mut from_file = args();
        from_file.data_dir = None;
        from_file.config = Some(path.clone());
        assert_eq!(from_file.resolve().unwrap().blocking_threads, Some(6));
        let mut both = args();
        both.data_dir = None;
        both.config = Some(path);
        both.blocking_threads = Some(12);
        assert_eq!(both.resolve().unwrap().blocking_threads, Some(12));
    }

    #[test]
    fn blocking_threads_outside_one_to_512_are_refused() {
        for threads in [0, 513] {
            let mut asked = args();
            asked.blocking_threads = Some(threads);
            assert!(matches!(
                asked.resolve(),
                Err(ConfigError::InvalidBlockingThreads)
            ));
            let source = format!("[server]\ndata_dir = \"data\"\nblocking_threads = {threads}\n");
            let mut config: FileConfig = toml::from_str(&source).unwrap();
            assert!(matches!(
                config.validate(),
                Err(ConfigError::InvalidBlockingThreads)
            ));
        }
    }

    #[test]
    fn absent_options_keep_loopback_and_secure_defaults() {
        let settings = args().resolve().unwrap();
        assert_eq!(settings.listen, "127.0.0.1:7390".parse().unwrap());
        assert!(!settings.insecure_cookies);
        assert_eq!(settings.data_dir, Path::new("local-data"));
    }

    #[test]
    fn ipv6_and_partial_files_are_typed() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("elzevir.toml");
        std::fs::write(&path, "[server]\nlisten = '[::1]:8081'").unwrap();
        let settings = ServeArgs {
            config: Some(path.clone()),
            ..args()
        }
        .resolve()
        .unwrap();
        assert_eq!(settings.listen, "[::1]:8081".parse().unwrap());
        assert_eq!(settings.data_dir, Path::new("local-data"));
        assert!(!settings.insecure_cookies);
        assert!(matches!(
            ServeArgs {
                config: Some(path),
                data_dir: None,
                ..args()
            }
            .resolve(),
            Err(ConfigError::MissingDataDir)
        ));
    }

    #[test]
    fn empty_cli_directory_is_rejected() {
        assert!(matches!(
            ServeArgs {
                data_dir: Some(PathBuf::new()),
                ..args()
            }
            .resolve(),
            Err(ConfigError::EmptyDataDir)
        ));
    }
    #[test]
    fn iri_base_uses_explicit_cli_then_file_then_request_default() {
        assert!(args().resolve().unwrap().iri_base.is_none());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.toml");
        std::fs::write(
            &path,
            "[server]\niri_base = 'https://catalog.example/bibframe'",
        )
        .unwrap();
        for (override_base, expected) in [
            (None, "https://catalog.example/bibframe"),
            (
                Some("https://other.example/bibframe"),
                "https://other.example/bibframe",
            ),
        ] {
            let settings = ServeArgs {
                config: Some(path.clone()),
                iri_base: override_base.map(str::to_owned),
                ..args()
            }
            .resolve()
            .unwrap();
            assert_eq!(settings.iri_base.as_deref(), Some(expected));
        }
    }

    #[test]
    fn the_address_of_the_staff_follows_the_public_one_or_is_written() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.toml");
        let of = |server: &str, staff: &str| {
            std::fs::write(&path, format!("[server]\n{server}\n[staff]\n{staff}")).unwrap();
            let args = ServeArgs {
                config: Some(path.clone()),
                ..args()
            };
            args.resolve().map(|settings| settings.address_of_staff())
        };
        let public = "public_address = 'https://library.example:8443'";
        let both = "public_address = 'https://library.example'
                    staff_address = 'https://desk.library.example'";
        let same = "mode = 'same_address'";
        let hosts = "mode = 'hostname'
                     catalog_host = 'library.example'
                     staff_host = 'staff.library.example'";
        let apart = "mode = 'separate_listener'
                     listen = '127.0.0.1:7391'";
        for (server, staff, expected) in [
            ("", same, None),
            (public, same, Some("https://library.example:8443")),
            (public, hosts, Some("https://staff.library.example:8443")),
            (public, apart, None),
            (both, apart, Some("https://desk.library.example")),
            (both, same, Some("https://desk.library.example")),
        ] {
            assert_eq!(of(server, staff).unwrap().as_deref(), expected, "{staff}");
        }
        assert!(of("staff_address = 'desk.library.example'", same).is_err());
    }

    #[test]
    fn the_public_address_comes_from_the_file_and_must_be_a_bare_web_address() {
        assert!(args().resolve().unwrap().public_address.is_none());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.toml");
        let resolve = |value: &str| {
            std::fs::write(&path, format!("[server]\npublic_address = '{value}'")).unwrap();
            ServeArgs {
                config: Some(path.clone()),
                ..args()
            }
            .resolve()
        };
        for good in ["https://library.example", "http://10.0.0.2:7390/catalog"] {
            assert_eq!(resolve(good).unwrap().public_address.as_deref(), Some(good));
        }
        for bad in [
            "library.example",
            "ftp://library.example",
            "https://",
            "https://library.example/",
            "https://library.example/?a=1",
            "https://library.example/#top",
            "https://user@library.example",
            "https://library .example",
        ] {
            assert!(
                matches!(resolve(bad), Err(ConfigError::InvalidPublicAddress)),
                "{bad}"
            );
        }
    }
}
