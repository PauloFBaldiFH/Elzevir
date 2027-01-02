// SPDX-License-Identifier: GPL-3.0-or-later
//! Updates user installations using the verified release and backup services.

use std::path::{Path, PathBuf};

pub(crate) fn allowed(executable: &Path, disabled: bool) -> Result<(), String> {
    let parent = executable.parent().ok_or("program directory unavailable")?;
    let package_managed = match std::fs::symlink_metadata(parent.join(".elzevir-no-self-update")) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err("cannot inspect installation update policy".into()),
    };
    let winget = cfg!(windows)
        && executable.components().any(|component| {
            component.as_os_str().eq_ignore_ascii_case("WinGet")
                || component.as_os_str().eq_ignore_ascii_case("WindowsApps")
        });
    if disabled || package_managed || winget {
        return Err(
            "self-update is disabled for this installation; use its package manager or installer"
                .into(),
        );
    }
    Ok(())
}

pub(crate) fn newer(tag: &str, current: &str) -> bool {
    semver::Version::parse(tag.trim_start_matches('v'))
        .ok()
        .zip(semver::Version::parse(current.trim_start_matches('v')).ok())
        .is_some_and(|(release, running)| release.cmp_precedence(&running).is_gt())
}

/// Which version to install, and from where: GitHub, or a package already on this computer.
pub(crate) struct Choice {
    pub version: String,
    pub package: Option<PathBuf>,
    pub checksums: Option<PathBuf>,
}

pub(crate) fn run(
    executable: PathBuf,
    directory: Option<PathBuf>,
    choice: Choice,
    dry_run: bool,
    wait: bool,
) -> Result<(), String> {
    if crate::installation::managed(&executable) {
        return Err(
            "managed installation: use update --config with the service configuration".into(),
        );
    }
    let directory = directory.map_or_else(crate::first_use::data_dir, Ok)?;
    let config = directory.join(crate::first_use::CONFIG);
    let version = choice.version.clone();
    if dry_run {
        println!(
            "{}",
            serde_json::json!({"schema":1,"action":"update","target":crate::release::target()?,"version":version,"config":config})
        );
        return Ok(());
    }
    if cfg!(windows) && wait {
        return Err(
            "omit --wait for a personal update on Windows so the executable can close".into(),
        );
    }
    let version = if version == "latest" {
        crate::release::latest(&crate::release::Metadata)?.tag_name
    } else {
        version
    };
    if !newer(&version, env!("CARGO_PKG_VERSION")) {
        println!(
            "elzevir: already up to date ({})",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    if cfg!(windows) {
        let id = crate::host_jobs::launch(
            &directory,
            crate::host_jobs::Task::PersonalUpdate {
                config,
                version,
                package: choice.package,
                checksums: choice.checksums,
                executable,
            },
        )?;
        println!("{}", serde_json::json!({"id": id, "state": "queued"}));
    } else {
        crate::shutdown::outlive_the_terminal()?;
        execute(
            &directory,
            config,
            Choice {
                version: version.clone(),
                ..choice
            },
            executable,
        )?;
        println!("elzevir: installed {version}");
    }
    Ok(())
}

/// What [`prepare_package`] did: whether a server was stopped and where the
/// backup went (none without an institution).
pub(crate) struct PackagePrepared {
    pub stopped: bool,
    pub backup: Option<PathBuf>,
}

/// Readies the personal institution for a package that is about to replace
/// this program (the desktop window's update): stops the background server and
/// takes an authenticated backup, the steps `update` takes before it swaps the
/// program. Starting the new version is left to the package. Without an
/// institution there is nothing to keep.
pub(crate) fn prepare_package(
    executable: &Path,
    directory: &Path,
) -> Result<PackagePrepared, String> {
    match std::fs::symlink_metadata(directory.join("elzevir.db")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PackagePrepared {
                stopped: false,
                backup: None,
            });
        }
        _ => {}
    }
    let config = directory.join(crate::first_use::CONFIG);
    let settings = require_personal(executable, directory, &config)?;
    let stopped = crate::background::stop(directory)?;
    let _data = crate::backup_cli::lock(directory)?;
    let backup = crate::update::backup_stopped(directory, &settings)?;
    Ok(PackagePrepared {
        stopped,
        backup: Some(backup),
    })
}

pub(crate) fn execute(
    directory: &Path,
    config: PathBuf,
    choice: Choice,
    executable: PathBuf,
) -> Result<(), String> {
    if !crate::release::valid_version(&choice.version)
        || !newer(&choice.version, env!("CARGO_PKG_VERSION"))
    {
        return Err("self-update requires a newer official release".into());
    }
    crate::update::execute(
        directory,
        crate::update::Update {
            config,
            service: None,
            version: choice.version,
            package: choice.package,
            checksums: choice.checksums,
            executable,
        },
    )
}

/// Refuses a program that the system's service manager runs.
pub(crate) fn require_unmanaged(executable: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(crate::installation::record_path(executable)?) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err("executable has a managed installation binding".into()),
    }
}

pub(crate) fn require_personal(
    executable: &Path,
    directory: &Path,
    config: &Path,
) -> Result<crate::server_config::Settings, String> {
    require_unmanaged(executable)?;
    crate::backup_archive::regular(executable)?;
    crate::backup_archive::regular(&directory.join("elzevir.db"))?;
    let config = match std::fs::symlink_metadata(config) {
        Ok(metadata) if metadata.is_file() => Some(config.to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        _ => return Err("invalid personal installation configuration".into()),
    };
    let fallback = config.is_none().then(|| directory.to_owned());
    let settings = crate::server_config::ServeArgs::for_status(config, fallback)
        .resolve()
        .map_err(|error| error.to_string())?;
    if settings
        .data_dir
        .canonicalize()
        .map_err(|error| error.to_string())?
        != directory
            .canonicalize()
            .map_err(|error| error.to_string())?
    {
        return Err("update configuration belongs to another institution".into());
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_package_update_is_prepared_with_an_authenticated_backup() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let program = root.path().join("elzevir");
        std::fs::write(&program, b"program").unwrap();
        let nothing = super::prepare_package(&program, &data).unwrap();
        assert!(!nothing.stopped);
        assert!(nothing.backup.is_none());
        let digest = {
            let setup = crate::open_store(&data).unwrap();
            let digest = setup.store.digest().unwrap();
            setup.store.shutdown().unwrap();
            digest
        };
        let prepared = super::prepare_package(&program, &data).unwrap();
        assert!(!prepared.stopped);
        let backup = prepared.backup.unwrap();
        assert!(backup.starts_with(data.join("backups")));
        assert!(crate::backup_archive::extract(&backup, &data.join("backup.key")).is_ok());
        let stored = crate::open_store(&data).unwrap();
        assert_eq!(stored.store.digest().unwrap(), digest);
        stored.store.shutdown().unwrap();
    }

    #[test]
    fn compares_release_precedence_including_prereleases() {
        assert!(newer("v0.1.0", "0.1.0-alpha.1"));
        assert!(newer("v0.1.0-alpha.10", "0.1.0-alpha.2"));
        assert!(!newer("v0.1.0-alpha.2", "0.1.0"));
        assert!(!newer("v0.1.0+other", "0.1.0"));
        assert!(!newer("latest", "0.1.0"));
    }
}
