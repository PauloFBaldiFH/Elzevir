// SPDX-License-Identifier: GPL-3.0-or-later
//! Durable recovery information belongs to the operator, outside service-writable data.

use crate::{backup_archive as archive, installation};
use serde::{Deserialize, Serialize};
use std::{
    io::Read as _,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    Prepared,
    BackedUp,
    Swapping,
    Starting,
    Recovering,
    Restored,
}
/// Who runs the server of the updated institution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Host<'a> {
    /// The system's service manager, under this name.
    Service(&'a str),
    /// The person's own account: a background server and no service.
    Personal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    /// The private folder that holds the copy or, in a personal installation, the
    /// catalogued backup itself: there, no other account could change it.
    safety_id: String,
    sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Journal {
    schema: u8,
    id: String,
    pub executable: PathBuf,
    pub directory: PathBuf,
    pub config: PathBuf,
    /// Empty in a personal installation.
    pub service: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    personal: bool,
    /// The folder of the downloaded release, next to the program; it only remains when the
    /// update is cut short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scratch: Option<String>,
    pub old_version: String,
    pub new_version: String,
    pub old_hash: String,
    pub new_hash: String,
    pub phase: Phase,
    backup: Option<Backup>,
}
fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
pub(crate) fn path(executable: &Path) -> Result<PathBuf, String> {
    let binding = installation::record_path(executable)?;
    let name = binding
        .file_name()
        .and_then(|value| value.to_str())
        .and_then(|value| value.strip_prefix(".elzevir-instance-"))
        .ok_or("invalid program record name")?;
    Ok(binding.with_file_name(format!(".elzevir-update-{name}")))
}
pub(crate) fn pending(executable: &Path) -> Result<bool, String> {
    Ok(std::fs::symlink_metadata(path(executable)?).is_ok())
}
impl Journal {
    pub(crate) fn begin(
        executable: &Path,
        directory: &Path,
        config: &Path,
        host: Host<'_>,
        previous: &Path,
        version: &str,
        new_hash: String,
    ) -> Result<Self, String> {
        match host {
            Host::Service(name) => installation::verify(executable, directory, config, name)?,
            Host::Personal => {
                crate::personal_update::require_personal(executable, directory, config)?;
                forget_replaced(executable)?;
                if cfg!(windows)
                    && let Err(error) = std::fs::remove_file(executable.with_extension("old"))
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    // The name that versions up to 0.1.0-alpha.5 gave to the replaced program.
                    return Err(STILL_RUNNING.to_owned());
                }
            }
        }
        if pending(executable)? {
            return Err("an interrupted update requires recovery before another update".to_owned());
        }
        let id = previous
            .file_stem()
            .and_then(|value| value.to_str())
            .and_then(|value| value.strip_prefix("elzevir-previous-"))
            .ok_or("invalid previous executable name")?
            .to_owned();
        let journal = Self {
            schema: 1,
            id,
            executable: installation::absolute(executable)?,
            directory: directory
                .canonicalize()
                .map_err(|_| "institution unavailable")?,
            config: installation::absolute(config)?,
            service: match host {
                Host::Service(name) => name.to_owned(),
                Host::Personal => String::new(),
            },
            personal: host == Host::Personal,
            scratch: None,
            old_version: env!("CARGO_PKG_VERSION").to_owned(),
            new_version: version.trim_start_matches('v').to_owned(),
            old_hash: crate::release::hash(executable)?,
            new_hash,
            phase: Phase::Prepared,
            backup: None,
        };
        if installation::absolute(previous)? != journal.previous()? {
            return Err("previous executable must belong to this update".to_owned());
        }
        journal.save()?;
        Ok(journal)
    }
    fn validate(&self) -> Result<(), String> {
        if self.schema != 1
            || !crate::cloud::valid_id(&self.id)
            || !digest(&self.old_hash)
            || !digest(&self.new_hash)
            || !crate::release::valid_version(&format!("v{}", self.new_version))
            || self
                .scratch
                .as_ref()
                .is_some_and(|name| !name.starts_with(".tmp") || name.contains(['/', '\\']))
            || self.old_version.is_empty()
            || self.old_version.len() > 64
            || self.old_version.chars().any(char::is_control)
            || self.backup.as_ref().is_some_and(|backup| {
                !crate::cloud::valid_id(&backup.safety_id) || !digest(&backup.sha256)
            })
        {
            return Err("invalid update recovery journal".to_owned());
        }
        match self.host() {
            Host::Service(name) => {
                installation::verify(&self.executable, &self.directory, &self.config, name)
            }
            // An interrupted return to the previous data may have moved the rest away.
            Host::Personal => crate::personal_update::require_unmanaged(&self.executable),
        }
    }
    pub(crate) fn host(&self) -> Host<'_> {
        if self.personal {
            Host::Personal
        } else {
            Host::Service(&self.service)
        }
    }
    fn save(&self) -> Result<(), String> {
        self.validate()?;
        let bytes =
            serde_json::to_vec(self).map_err(|_| "cannot encode update recovery journal")?;
        if bytes.len() > 16_384 {
            return Err("update recovery journal exceeds limit".to_owned());
        }
        installation::publish_private(&path(&self.executable)?, &bytes)
    }
    pub(crate) fn load(executable: &Path) -> Result<Self, String> {
        let journal: Self =
            serde_json::from_slice(&installation::read_private(&path(executable)?, 16_384)?)
                .map_err(|_| "invalid update recovery journal")?;
        if journal.executable != installation::absolute(executable)? {
            return Err("update journal belongs to another executable".to_owned());
        }
        journal.validate()?;
        Ok(journal)
    }
    pub(crate) fn previous(&self) -> Result<PathBuf, String> {
        self.executable.parent().ok_or("program parent required")?;
        Ok(kept(&self.executable, "previous", &self.id))
    }
    pub(crate) fn phase(&mut self, phase: Phase) -> Result<(), String> {
        self.phase = phase;
        self.save()
    }
    pub(crate) fn staged_in(&mut self, folder: &Path) -> Result<(), String> {
        self.scratch = folder
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        self.save()
    }
    pub(crate) fn protect_backup(&mut self, source: &Path) -> Result<(), String> {
        let maximum = 1024 * 1024 * 1024 * 1024_u64;
        if archive::regular(source)? > maximum {
            return Err("update backup exceeds limit".to_owned());
        }
        let source_hash = crate::release::hash(source)?;
        if self.personal {
            self.backup = Some(Backup {
                safety_id: source
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(elzevir_panel::BackupFormat::parse_filename)
                    .filter(|(_, format)| *format == elzevir_panel::BackupFormat::Age)
                    .map(|(id, _)| id.to_owned())
                    .ok_or("invalid personal update backup")?,
                sha256: source_hash,
            });
            return self.phase(Phase::BackedUp);
        }
        let safety = crate::restore_journal::create_safety(
            &self.directory,
            crate::restore_access::Keeper::Operator,
        )?;
        let id = safety
            .file_name()
            .and_then(|value| value.to_str())
            .and_then(|value| value.rsplit('-').next())
            .ok_or("invalid private update backup")?
            .to_owned();
        let target = safety.join("update.age");
        let mut input = std::fs::File::open(source)
            .map_err(|_| "update backup unavailable")?
            .take(maximum + 1);
        archive::write_new(&target, &[])?;
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .open(&target)
            .map_err(|_| "cannot stage update backup")?;
        let count =
            std::io::copy(&mut input, &mut output).map_err(|_| "cannot stage update backup")?;
        output.sync_all().map_err(|_| "cannot sync update backup")?;
        if count > maximum || crate::release::hash(&target)? != source_hash {
            return Err("update backup changed while staging".to_owned());
        }
        self.backup = Some(Backup {
            safety_id: id,
            sha256: source_hash,
        });
        self.phase(Phase::BackedUp)
    }
    pub(crate) fn has_backup(&self) -> bool {
        self.backup.is_some()
    }
    pub(crate) fn backup(&self) -> Result<PathBuf, String> {
        let backup = self
            .backup
            .as_ref()
            .ok_or("update has no final cold backup")?;
        let path = if self.personal {
            self.directory
                .join("backups")
                .join(elzevir_panel::BackupFormat::Age.filename(&backup.safety_id))
        } else {
            crate::restore_journal::safety_path(&self.directory, &backup.safety_id)?
                .join("update.age")
        };
        if crate::release::hash(&path)? != backup.sha256 {
            return Err("private update backup checksum mismatch".to_owned());
        }
        Ok(path)
    }
    pub(crate) fn rollback_binary(&self) -> Result<(), String> {
        if self.executable.exists() {
            let found = crate::release::hash(&self.executable)?;
            if found == self.old_hash {
                return Ok(());
            }
            if found != self.new_hash {
                return Err(
                    "installed executable differs from both update versions; it was preserved"
                        .to_owned(),
                );
            }
        }
        let previous = self.previous()?;
        if crate::release::hash(&previous)? != self.old_hash {
            return Err("previous executable checksum mismatch".to_owned());
        }
        if self.executable.exists() {
            let failed = kept(&self.executable, "failed", &self.id);
            if std::fs::symlink_metadata(&failed).is_ok() {
                return Err("failed-version destination must be new".to_owned());
            }
            std::fs::rename(&self.executable, failed)
                .map_err(|_| "cannot retain failed update executable")?;
        }
        std::fs::rename(previous, &self.executable)
            .map_err(|_| "cannot recover previous executable")?;
        installation::sync_directory(self.executable.parent().ok_or("program parent required")?)
    }
    /// Leaves the folder of a personal installation as it was, with one program. Where the
    /// panel or the tray still runs the replaced one, the next update removes it.
    fn tidy(&self) -> Result<(), String> {
        if let Some(name) = &self.scratch {
            let folder = self.executable.with_file_name(name);
            if folder.is_dir() {
                std::fs::remove_dir_all(folder).map_err(|_| "cannot remove the download")?;
            }
        }
        let bytes = serde_json::to_vec(&Replaced {
            schema: 1,
            id: self.id.clone(),
            old_hash: self.old_hash.clone(),
            new_hash: self.new_hash.clone(),
        })
        .map_err(|_| "cannot encode the record of the replaced program")?;
        installation::publish_private(&replaced_path(&self.executable)?, &bytes)?;
        forget_replaced(&self.executable)
    }
    pub(crate) fn finish(&self) -> Result<(), String> {
        std::fs::remove_file(path(&self.executable)?)
            .map_err(|_| "cannot finalize update recovery journal")?;
        // An interruption while a record was being written leaves its unpublished copy.
        for record in [path(&self.executable)?, replaced_path(&self.executable)?] {
            if let Err(error) = installation::forget_staged(&record) {
                tracing::warn!(event = "update.leftover_kept", error);
            }
        }
        if self.personal
            && let Err(error) = self.tidy()
        {
            // The update itself is over, and the next one tries again.
            tracing::warn!(event = "update.leftover_kept", error);
        }
        if !self.personal
            && let Err(error) = self.forget_older()
        {
            tracing::warn!(event = "update.leftover_kept", error);
        }
        installation::sync_directory(self.executable.parent().ok_or("program parent required")?)
    }

    /// Removes the programs that updates before this one replaced in an installation with a
    /// service. The one this update replaced stays, to go back by hand.
    fn forget_older(&self) -> Result<(), String> {
        let previous = self.previous()?;
        // An update that was undone put it back in its place.
        if std::fs::symlink_metadata(&previous).is_err() {
            return Ok(());
        }
        let folder = self.executable.parent().ok_or("program parent required")?;
        for entry in std::fs::read_dir(folder).map_err(|_| "program folder unavailable")? {
            let entry = entry.map_err(|_| "program folder unavailable")?;
            let name = entry.file_name();
            let older = name
                .to_str()
                .and_then(|name| name.strip_prefix("elzevir-previous-"))
                .map(|id| id.strip_suffix(".exe").unwrap_or(id))
                .is_some_and(|id| crate::cloud::valid_id(id) && id != self.id);
            if older && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                std::fs::remove_file(entry.path()).map_err(|_| STILL_RUNNING)?;
            }
        }
        Ok(())
    }
}

/// Programs that a finished personal update no longer needs.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Replaced {
    schema: u8,
    id: String,
    old_hash: String,
    new_hash: String,
}

const STILL_RUNNING: &str = "the program replaced by the last update is still running; close the tray icon and the panel, then update again";

fn replaced_path(executable: &Path) -> Result<PathBuf, String> {
    let journal = path(executable)?;
    let name = journal
        .file_name()
        .and_then(|value| value.to_str())
        .and_then(|value| value.strip_prefix(".elzevir-update-"))
        .ok_or("invalid update journal name")?;
    Ok(journal.with_file_name(format!(".elzevir-replaced-{name}")))
}

/// The name of a program that an update keeps next to the installed one.
fn kept(executable: &Path, kind: &str, id: &str) -> PathBuf {
    executable.with_file_name(format!(
        "elzevir-{kind}-{id}{}",
        if cfg!(windows) { ".exe" } else { "" }
    ))
}

/// Removes what the last update left, once nobody runs it. Only the two files of that
/// update go, and only while each is still the program that the update put there.
fn forget_replaced(executable: &Path) -> Result<(), String> {
    let record = replaced_path(executable)?;
    if std::fs::symlink_metadata(&record).is_err() {
        return Ok(());
    }
    let replaced: Replaced = serde_json::from_slice(&installation::read_private(&record, 4096)?)
        .map_err(|_| "invalid record of the replaced program")?;
    if replaced.schema != 1 || !crate::cloud::valid_id(&replaced.id) {
        return Err("invalid record of the replaced program".to_owned());
    }
    let executable = installation::absolute(executable)?;
    for (kind, hash) in [
        ("previous", &replaced.old_hash),
        ("failed", &replaced.new_hash),
    ] {
        let program = kept(&executable, kind, &replaced.id);
        if std::fs::symlink_metadata(&program).is_ok() && crate::release::hash(&program)? == *hash {
            std::fs::remove_file(&program).map_err(|_| STILL_RUNNING)?;
        }
    }
    std::fs::remove_file(record)
        .map_err(|_| "cannot remove the record of the replaced program".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previous_executable_accepts_a_parent_alias_but_rejects_another_directory() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("library");
        let alias = root.path().join("alias");
        let outside = root.path().join("outside");
        for path in [&directory, &alias, &outside] {
            std::fs::create_dir(path).unwrap();
        }
        let config = root.path().join("server.toml");
        let executable = root.path().join("elzevir");
        std::fs::write(&config, b"fictional config").unwrap();
        std::fs::write(&executable, b"old executable").unwrap();
        installation::claim(&executable, &directory, &config, "elzevir").unwrap();
        let name = format!(
            "elzevir-previous-{}{}",
            "a".repeat(32),
            if cfg!(windows) { ".exe" } else { "" }
        );
        assert!(
            Journal::begin(
                &executable,
                &directory,
                &config,
                Host::Service("elzevir"),
                &outside.join(&name),
                "v1.0.0",
                "b".repeat(64)
            )
            .unwrap_err()
            .contains("must belong")
        );
        assert!(!pending(&executable).unwrap());
        let previous = alias.join("..").join(&name);
        let journal = Journal::begin(
            &executable,
            &directory,
            &config,
            Host::Service("elzevir"),
            &previous,
            "v1.0.0",
            "b".repeat(64),
        )
        .unwrap();
        assert_eq!(
            journal.previous().unwrap(),
            root.path().canonicalize().unwrap().join(name)
        );
    }

    #[test]
    fn interruption_between_binary_renames_recovers_the_owned_previous_file() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("library");
        std::fs::create_dir(&directory).unwrap();
        let config = root.path().join("server.toml");
        std::fs::write(&config, b"fictional config").unwrap();
        let executable = root.path().join(if cfg!(windows) {
            "elzevir.exe"
        } else {
            "elzevir"
        });
        std::fs::write(&executable, b"old executable").unwrap();
        installation::claim(&executable, &directory, &config, "elzevir").unwrap();
        let previous = root.path().join(format!(
            "elzevir-previous-{}{}",
            "a".repeat(32),
            if cfg!(windows) { ".exe" } else { "" }
        ));
        let new_file = root.path().join("new");
        std::fs::write(&new_file, b"new executable").unwrap();
        let mut journal = Journal::begin(
            &executable,
            &directory,
            &config,
            Host::Service("elzevir"),
            &previous,
            "v1.0.0",
            crate::release::hash(&new_file).unwrap(),
        )
        .unwrap();
        let age = directory.join(format!("elzevir-{}.age", "b".repeat(32)));
        std::fs::write(&age, b"fictional encrypted backup").unwrap();
        journal.protect_backup(&age).unwrap();
        journal.phase(Phase::Swapping).unwrap();
        std::fs::rename(&executable, &previous).unwrap();
        let recovered = Journal::load(&executable).unwrap();
        recovered.rollback_binary().unwrap();
        assert_eq!(std::fs::read(&executable).unwrap(), b"old executable");
        assert!(recovered.backup().unwrap().is_file());
        recovered.finish().unwrap();
        assert!(!pending(&executable).unwrap());
    }

    /// A service keeps the program that the last update replaced, and no older one.
    #[test]
    fn the_end_of_an_update_removes_the_programs_of_the_older_ones() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().canonicalize().unwrap();
        let directory = folder.join("library");
        std::fs::create_dir(&directory).unwrap();
        let config = folder.join("server.toml");
        let executable = folder.join("elzevir");
        std::fs::write(&config, b"fictional config").unwrap();
        std::fs::write(&executable, b"old executable").unwrap();
        installation::claim(&executable, &directory, &config, "elzevir").unwrap();
        let previous = kept(&executable, "previous", &"a".repeat(32));
        let older = kept(&executable, "previous", &"c".repeat(32));
        let other = folder.join("elzevir-previous-notes.txt");
        for file in [&older, &other] {
            std::fs::write(file, b"fictional").unwrap();
        }
        let begin = || {
            Journal::begin(
                &executable,
                &directory,
                &config,
                Host::Service("elzevir"),
                &previous,
                "v1.0.0",
                "b".repeat(64),
            )
            .unwrap()
        };
        // An update that was undone has no program of its own to keep, and removes nothing.
        begin().finish().unwrap();
        assert!(older.exists());
        std::fs::write(&previous, b"old executable").unwrap();
        begin().finish().unwrap();
        assert!(previous.exists() && other.exists() && !older.exists());
    }
    #[test]
    fn a_record_cut_short_while_written_goes_with_the_end_of_the_update() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().canonicalize().unwrap();
        let directory = folder.join("library");
        std::fs::create_dir(&directory).unwrap();
        let config = folder.join("server.toml");
        let executable = folder.join("elzevir");
        std::fs::write(&config, b"fictional config").unwrap();
        std::fs::write(&executable, b"old executable").unwrap();
        installation::claim(&executable, &directory, &config, "elzevir").unwrap();
        let journal = Journal::begin(
            &executable,
            &directory,
            &config,
            Host::Service("elzevir"),
            &kept(&executable, "previous", &"a".repeat(32)),
            "v1.0.0",
            "b".repeat(64),
        )
        .unwrap();
        let record = path(&executable).unwrap();
        let (_, cut) = installation::stage_private(&record, &folder, b"half a rec")
            .unwrap()
            .keep()
            .unwrap();
        let other = folder.join(".tmpAnother");
        std::fs::write(&other, b"of another program").unwrap();
        journal.finish().unwrap();
        assert!(!cut.exists());
        assert!(other.exists());
    }
}
