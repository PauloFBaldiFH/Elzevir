// SPDX-License-Identifier: GPL-3.0-or-later
//! The program itself, for the panel: how its update goes and what comes after it.

use elzevir_panel::{Job, ProgramState, UpdateStep};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{
    host_jobs::Task,
    update_journal::{Journal, Phase},
};

/// What tells one installed file from another without reading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Identity {
    bytes: u64,
    modified: Option<SystemTime>,
}

fn identity(program: &Path) -> Option<Identity> {
    let metadata = std::fs::metadata(program).ok()?;
    Some(Identity {
        bytes: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// The program that this panel started from.
pub(super) struct Program {
    path: Option<PathBuf>,
    started: Option<Identity>,
}

impl Program {
    pub(super) fn observe() -> Self {
        Self::at(crate::installation::program().ok())
    }

    fn at(path: Option<PathBuf>) -> Self {
        Self {
            started: path.as_deref().and_then(identity),
            path,
        }
    }

    /// What is happening to the program, given the operations of the library.
    pub(super) fn state(&self, jobs: &[Job], no_self_update: bool) -> ProgramState {
        let Some(path) = &self.path else {
            return ProgramState::Elsewhere;
        };
        let working = jobs
            .iter()
            .find(|job| matches!(job.action, "op-update" | "op-update-recover"))
            .is_some_and(|job| matches!(job.state, "op-queued" | "op-running"));
        if working {
            return ProgramState::Updating(step(path));
        }
        if crate::update_journal::pending(path).unwrap_or(false) {
            return ProgramState::Unfinished;
        }
        let now = identity(path);
        if now.is_some() && now != self.started {
            return ProgramState::Replaced;
        }
        if crate::personal_update::allowed(path, no_self_update).is_err() {
            return ProgramState::Elsewhere;
        }
        ProgramState::Settled
    }

    pub(super) fn update(
        &self,
        directory: &Path,
        config: Option<&Path>,
        version: &str,
        no_self_update: bool,
    ) -> Result<Task, String> {
        let executable = self.path.clone().ok_or("update executable unavailable")?;
        crate::personal_update::allowed(&executable, no_self_update)?;
        if crate::installation::managed(&executable) {
            let config = config
                .ok_or("update requires a configuration file")?
                .canonicalize()
                .map_err(|_| "configuration unavailable")?;
            return Ok(Task::Update {
                name: crate::installation::selected_service(&executable, directory, &config)?,
                config,
                version: version.to_owned(),
                package: None,
                checksums: None,
                executable,
            });
        }
        let config = personal_config(directory, config);
        crate::personal_update::require_personal(&executable, directory, &config)?;
        let version = if version == "latest" {
            crate::release::latest(&crate::release::Metadata)?.tag_name
        } else {
            version.to_owned()
        };
        if !crate::personal_update::newer(&version, env!("CARGO_PKG_VERSION")) {
            return Err("already up to date".to_owned());
        }
        Ok(Task::PersonalUpdate {
            config,
            version,
            package: None,
            checksums: None,
            executable,
        })
    }

    pub(super) fn recover(&self, directory: &Path, config: Option<&Path>) -> Result<Task, String> {
        let executable = self
            .path
            .as_deref()
            .ok_or("recovery executable unavailable")?;
        let journal = Journal::load(executable)?;
        let selected = directory
            .canonicalize()
            .map_err(|_| "selected institution unavailable")?;
        if journal.directory != selected
            || crate::installation::absolute(&personal_config(directory, config))? != journal.config
        {
            return Err("update recovery belongs to another selected institution".to_owned());
        }
        Ok(Task::RecoverUpdate {
            executable: journal.executable,
            config: journal.config,
            set_later_work_aside: false,
        })
    }
}

/// A library created before the configuration file existed has none; its place is known.
fn personal_config(directory: &Path, config: Option<&Path>) -> PathBuf {
    config.map_or_else(
        || directory.join(crate::first_use::CONFIG),
        Path::to_path_buf,
    )
}

fn step(program: &Path) -> UpdateStep {
    // The journal starts when the release is on this computer and was checked.
    match Journal::load(program).map(|journal| journal.phase) {
        Err(_) => UpdateStep::Downloading,
        Ok(Phase::Prepared) => UpdateStep::Copying,
        Ok(Phase::BackedUp | Phase::Swapping) => UpdateStep::Exchanging,
        Ok(Phase::Starting) => UpdateStep::Starting,
        Ok(Phase::Recovering | Phase::Restored) => UpdateStep::Returning,
    }
}

/// The panel of the version that was installed, opened in this terminal.
pub(super) struct Next(Vec<OsString>);

impl Next {
    pub(super) fn new(
        settings: &crate::server_config::Settings,
        config: Option<&Path>,
        ascii: bool,
    ) -> Self {
        let mut arguments: Vec<OsString> = vec!["panel".into()];
        if let Some(config) = config {
            arguments.push("--config".into());
            arguments.push(config.into());
        } else {
            arguments.push("--data-dir".into());
            arguments.push(settings.data_dir.clone().into());
        }
        arguments.push("--lang".into());
        arguments.push(settings.lang.clone().into());
        if ascii {
            arguments.push("--ascii".into());
        }
        Self(arguments)
    }

    pub(super) fn open(self) -> Result<(), String> {
        const REFUSED: &str = "cannot open the new panel; run elzevir again";
        let program = crate::installation::program().map_err(|_| REFUSED)?;
        let mut command = std::process::Command::new(program);
        command.args(self.0);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            // It only returns when it could not take the place of this process.
            drop(command.exec());
            Err(REFUSED.to_owned())
        }
        #[cfg(not(unix))]
        {
            // Windows has no exchange of programs: this one waits for the other to close.
            command.status().map_err(|_| REFUSED)?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(state: &'static str) -> Job {
        Job {
            id: "a".repeat(32),
            at: String::new(),
            action: "op-update",
            state,
            phase: None,
        }
    }

    #[test]
    fn the_panel_knows_when_the_program_it_came_from_was_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("elzevir");
        std::fs::write(&path, b"old").unwrap();
        let program = Program::at(Some(path.clone()));
        assert_eq!(program.state(&[], false), ProgramState::Settled);
        assert_eq!(program.state(&[], true), ProgramState::Elsewhere);
        assert_eq!(
            program.state(&[job("op-running")], false),
            ProgramState::Updating(UpdateStep::Downloading)
        );
        std::fs::write(&path, b"the new version").unwrap();
        assert_eq!(
            program.state(&[job("op-completed")], false),
            ProgramState::Replaced
        );
        // Between two names the program is missing for an instant; nothing was installed.
        std::fs::remove_file(&path).unwrap();
        assert_eq!(program.state(&[], false), ProgramState::Settled);
    }
}
