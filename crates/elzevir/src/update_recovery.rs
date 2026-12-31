// SPDX-License-Identifier: GPL-3.0-or-later
//! Recovery validates the operator's journal before any service or data change.
use crate::update_journal::{Host, Journal, Phase};
use std::path::{Path, PathBuf};
#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is an independent flag of the command line"
)]
pub(crate) struct Args {
    #[arg(long)]
    executable: PathBuf,
    #[arg(long)]
    config: Option<PathBuf>,
    #[arg(long)]
    confirm_recovery: bool,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    wait: bool,
    /// Goes back to the copy made before the update even when the library was used after it.
    /// The database that is replaced stays kept as a previous copy.
    #[arg(long)]
    set_later_work_aside: bool,
}

/// Neither version opens the library, and going back would leave work behind.
pub(crate) const LATER_WORK: &str = "the library was used after the copy made before the update, and \
    neither version starts with what is there now; nothing was removed. To go back to that copy, \
    repeat with --set-later-work-aside: the database in use now stays kept as a previous copy";

/// The state of the receipt of a recovery that failed, where the panel has more to say of it.
pub(crate) fn outcome(error: &str) -> Option<&'static str> {
    (error == LATER_WORK).then_some("later_work")
}

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let journal = Journal::load(&args.executable)?;
    if let Some(config) = &args.config
        && crate::installation::absolute(config)? != journal.config
    {
        return Err("recovery configuration differs from the private journal".to_owned());
    }
    if args.dry_run {
        println!(
            "{}",
            serde_json::json!({"schema":1,"action":"recover_update","executable":journal.executable,"directory":journal.directory,"config":journal.config,"service":journal.service,"old_version":journal.old_version,"new_version":journal.new_version,"phase":journal.phase})
        );
        return Ok(());
    }
    if !args.confirm_recovery {
        return Err("update recovery requires --confirm-recovery".to_owned());
    }
    let id = crate::host_jobs::launch(
        &journal.directory,
        crate::host_jobs::Task::RecoverUpdate {
            executable: journal.executable.clone(),
            config: journal.config.clone(),
            set_later_work_aside: args.set_later_work_aside,
        },
    )?;
    println!("{}", serde_json::json!({"id":id,"state":"queued"}));
    if args.wait {
        crate::host_jobs::wait(&journal.directory, &id)?;
    }
    Ok(())
}
trait Backend {
    fn healthy(&self, journal: &Journal, hash: &str) -> Result<bool, String>;
    fn stop(&self, journal: &Journal) -> Result<(), String>;
    fn start(&self, journal: &Journal) -> Result<(), String>;
    /// Whether the library recorded anything after `backup` was made.
    fn later_work(&self, journal: &Journal, backup: &Path) -> Result<bool, String>;
    fn restore(&self, journal: &Journal, backup: &Path) -> Result<(), String>;
}
struct Native;
impl Backend for Native {
    fn healthy(&self, journal: &Journal, hash: &str) -> Result<bool, String> {
        let expected = if hash == journal.new_hash {
            &journal.new_version
        } else {
            &journal.old_version
        };
        let status = crate::status::inspect(&journal.directory);
        Ok(status.state == "running"
            && status
                .health
                .is_some_and(|health| health.version == *expected))
    }
    fn stop(&self, journal: &Journal) -> Result<(), String> {
        match journal.host() {
            Host::Service(name) => crate::service::native_action("stop", name),
            Host::Personal => crate::background::stop(&journal.directory).map(drop),
        }
    }
    fn start(&self, journal: &Journal) -> Result<(), String> {
        match journal.host() {
            Host::Service(name) => {
                crate::service::native_action("start", name)?;
                crate::host_jobs::wait_healthy(&journal.directory)
            }
            Host::Personal => {
                crate::background::restart(&journal.executable, &journal.directory, &journal.config)
            }
        }
    }
    fn later_work(&self, journal: &Journal, backup: &Path) -> Result<bool, String> {
        let copy =
            crate::backup_archive::extract_full(backup, &journal.directory.join("backup.key"))?;
        let last = |path: &Path| elzevir_store::last_recorded(path);
        let copied = last(&copy.directory.path().join("database.sqlite"))
            .map_err(|_| "the copy made before the update could not be read")?;
        // A database that cannot be read has nothing to go on with, and stays kept.
        Ok(last(&journal.directory.join("elzevir.db")).is_ok_and(|now| now > copied))
    }
    fn restore(&self, journal: &Journal, backup: &Path) -> Result<(), String> {
        if crate::restore_journal::pending(&journal.directory) {
            crate::restore_journal::recover(&journal.directory, Some(&journal.config))?;
        }
        crate::backup_cli::restore_rollback(
            backup,
            &journal.directory.join("backup.key"),
            &journal.directory,
            Some(&journal.config),
        )
    }
}
pub(crate) fn execute(
    directory: &Path,
    executable: &Path,
    config: &Path,
    set_later_work_aside: bool,
) -> Result<(), String> {
    if crate::installation::managed(executable) {
        crate::service::require_operator()?;
    }
    let _lock = crate::installation::lock(executable)?;
    let mut journal = Journal::load(executable)?;
    if directory
        .canonicalize()
        .map_err(|_| "institution unavailable")?
        != journal.directory
        || crate::installation::absolute(config)? != journal.config
    {
        return Err("update recovery belongs to another selected institution".to_owned());
    }
    recover_with(&mut journal, &Native, set_later_work_aside)
}

/// Whether the library runs with what is there now, once `hash`'s version is asked to start.
fn starts(journal: &Journal, backend: &impl Backend, hash: &str) -> Result<bool, String> {
    // A version that does not start is the reason to go back, not a failure of the recovery.
    Ok(backend.start(journal).is_ok() && backend.healthy(journal, hash)?)
}

/// Ends an update cut short (docs/specs/operations/distribution.md, item 6). Whatever the
/// library did since is only in the database in place, so that database stays while either
/// version works with it.
fn recover_with(
    journal: &mut Journal,
    backend: &impl Backend,
    set_later_work_aside: bool,
) -> Result<(), String> {
    let current = if journal.executable.exists() {
        Some(crate::release::hash(&journal.executable)?)
    } else {
        None
    };
    if current
        .as_ref()
        .is_some_and(|hash| *hash != journal.old_hash && *hash != journal.new_hash)
    {
        return Err(
            "executable changed outside the update; all recovery files were preserved".to_owned(),
        );
    }
    let pending_restore = crate::restore_journal::pending(&journal.directory);
    let restore_data = pending_restore
        || current.as_deref() != Some(journal.old_hash.as_str())
        || journal.has_backup()
            && matches!(
                journal.phase,
                Phase::Swapping | Phase::Starting | Phase::Recovering
            );
    if !pending_restore
        && let Some(hash) = &current
        && (*hash == journal.new_hash || !restore_data)
        && backend.healthy(journal, hash)?
    {
        return journal.finish();
    }
    let backup = if restore_data {
        Some(journal.backup()?)
    } else {
        None
    };
    let later_work = match &backup {
        Some(backup) if !pending_restore => backend.later_work(journal, backup)?,
        _ => false,
    };
    // The server may be only off: the new version is asked before anything goes back.
    if !pending_restore
        && current.as_deref() == Some(journal.new_hash.as_str())
        && matches!(journal.phase, Phase::Swapping | Phase::Starting)
        && starts(journal, backend, &journal.new_hash)?
    {
        return journal.finish();
    }
    backend.stop(journal)?;
    if journal.phase != Phase::Restored {
        journal.phase(Phase::Recovering)?;
    }
    journal.rollback_binary()?;
    if later_work && !set_later_work_aside {
        if starts(journal, backend, &journal.old_hash)? {
            return journal.finish();
        }
        return Err(LATER_WORK.to_owned());
    }
    if let Some(backup) = backup {
        backend.restore(journal, &backup)?;
    }
    journal.phase(Phase::Restored)?;
    backend.start(journal)?;
    if !backend.healthy(journal, &journal.old_hash)? {
        return Err("previous service did not confirm recovery; journal retained".to_owned());
    }
    journal.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Fixture {
        _root: tempfile::TempDir,
        journal: Journal,
    }
    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let directory = root.path().join("library");
            std::fs::create_dir(&directory).unwrap();
            let config = root.path().join("server.toml");
            std::fs::write(&config, b"fictional configuration").unwrap();
            let executable = root.path().join("elzevir");
            std::fs::write(&executable, b"old executable").unwrap();
            crate::installation::claim(&executable, &directory, &config, "elzevir").unwrap();
            let new = root.path().join("new");
            std::fs::write(&new, b"new executable").unwrap();
            let previous = root.path().join(format!(
                "elzevir-previous-{}{}",
                "a".repeat(32),
                if cfg!(windows) { ".exe" } else { "" }
            ));
            let journal = Journal::begin(
                &executable,
                &directory,
                &config,
                Host::Service("elzevir"),
                &previous,
                "v1.0.0",
                crate::release::hash(&new).unwrap(),
            )
            .unwrap();
            Self {
                _root: root,
                journal,
            }
        }
        fn swap(&mut self) {
            let backup = self.journal.directory.join("fixture.age");
            std::fs::write(&backup, b"fictional encrypted snapshot").unwrap();
            self.journal.protect_backup(&backup).unwrap();
            self.journal.phase(Phase::Swapping).unwrap();
            std::fs::rename(&self.journal.executable, self.journal.previous().unwrap()).unwrap();
            std::fs::write(&self.journal.executable, b"new executable").unwrap();
            self.journal.phase(Phase::Starting).unwrap();
        }
    }
    struct Fake {
        healthy: Cell<bool>,
        fail_start: bool,
        /// The versions that open the library as it is; none of them needs a restore.
        opens: Option<Vec<String>>,
        later_work: bool,
        calls: RefCell<Vec<&'static str>>,
    }
    impl Fake {
        fn new(healthy: bool) -> Self {
            Self {
                healthy: Cell::new(healthy),
                fail_start: false,
                opens: None,
                later_work: false,
                calls: RefCell::new(vec![]),
            }
        }
    }
    impl Backend for Fake {
        fn healthy(&self, _: &Journal, _: &str) -> Result<bool, String> {
            Ok(self.healthy.get())
        }
        fn stop(&self, _: &Journal) -> Result<(), String> {
            self.calls.borrow_mut().push("stop");
            self.healthy.set(false);
            Ok(())
        }
        fn start(&self, journal: &Journal) -> Result<(), String> {
            self.calls.borrow_mut().push("start");
            let restored = self.calls.borrow().contains(&"restore");
            let hash = crate::release::hash(&journal.executable)?;
            if self.fail_start
                || !restored
                    && self
                        .opens
                        .as_ref()
                        .is_some_and(|open| !open.contains(&hash))
            {
                return Err("forced start failure".to_owned());
            }
            self.healthy.set(true);
            Ok(())
        }
        fn later_work(&self, _: &Journal, _: &Path) -> Result<bool, String> {
            Ok(self.later_work)
        }
        fn restore(&self, _: &Journal, _: &Path) -> Result<(), String> {
            self.calls.borrow_mut().push("restore");
            Ok(())
        }
    }
    #[test]
    fn interrupted_stop_restarts_the_old_version_without_requiring_a_cold_backup() {
        let mut fixture = Fixture::new();
        fixture.journal.phase(Phase::Starting).unwrap();
        let backend = Fake::new(false);
        recover_with(&mut fixture.journal, &backend, false).unwrap();
        assert_eq!(*backend.calls.borrow(), ["stop", "start"]);
        assert!(!crate::update_journal::pending(&fixture.journal.executable).unwrap());
    }
    #[test]
    fn healthy_new_version_finishes_without_reverting_database_writes() {
        let mut fixture = Fixture::new();
        fixture.swap();
        let backend = Fake::new(true);
        recover_with(&mut fixture.journal, &backend, false).unwrap();
        assert!(backend.calls.borrow().is_empty());
        assert_eq!(
            std::fs::read(&fixture.journal.executable).unwrap(),
            b"new executable"
        );
    }
    #[test]
    fn healthy_old_binary_during_rollback_still_requires_database_recovery() {
        let mut fixture = Fixture::new();
        fixture.swap();
        fixture.journal.phase(Phase::Recovering).unwrap();
        fixture.journal.rollback_binary().unwrap();
        let backend = Fake::new(true);
        recover_with(&mut fixture.journal, &backend, false).unwrap();
        assert_eq!(*backend.calls.borrow(), ["stop", "restore", "start"]);
    }
    #[test]
    fn a_new_version_that_was_only_off_stays_with_what_the_library_did() {
        for later_work in [false, true] {
            let mut fixture = Fixture::new();
            fixture.swap();
            let backend = Fake {
                later_work,
                ..Fake::new(false)
            };
            recover_with(&mut fixture.journal, &backend, false).unwrap();
            assert_eq!(*backend.calls.borrow(), ["start"]);
            assert_eq!(
                std::fs::read(&fixture.journal.executable).unwrap(),
                b"new executable"
            );
            assert!(!crate::update_journal::pending(&fixture.journal.executable).unwrap());
        }
    }
    #[test]
    fn a_new_version_that_does_not_start_goes_back_with_its_database() {
        let mut fixture = Fixture::new();
        fixture.swap();
        let backend = Fake {
            opens: Some(vec![]),
            ..Fake::new(false)
        };
        recover_with(&mut fixture.journal, &backend, false).unwrap();
        assert_eq!(
            *backend.calls.borrow(),
            ["start", "stop", "restore", "start"]
        );
        assert_eq!(
            std::fs::read(&fixture.journal.executable).unwrap(),
            b"old executable"
        );
    }
    #[test]
    fn work_done_after_the_copy_is_never_left_behind_without_asking() {
        // The previous version works with the database as it is.
        let mut fixture = Fixture::new();
        fixture.swap();
        let backend = Fake {
            later_work: true,
            opens: Some(vec![fixture.journal.old_hash.clone()]),
            ..Fake::new(false)
        };
        recover_with(&mut fixture.journal, &backend, false).unwrap();
        assert_eq!(*backend.calls.borrow(), ["start", "stop", "start"]);

        // None does: it stops there, as many times as it is asked.
        let mut fixture = Fixture::new();
        fixture.swap();
        for expected in [["start", "stop", "start"].as_slice(), &["stop", "start"]] {
            let backend = Fake {
                later_work: true,
                opens: Some(vec![]),
                ..Fake::new(false)
            };
            let error = recover_with(&mut fixture.journal, &backend, false).unwrap_err();
            assert_eq!(outcome(&error), Some("later_work"));
            assert_eq!(*backend.calls.borrow(), expected);
            assert!(crate::update_journal::pending(&fixture.journal.executable).unwrap());
        }
        let backend = Fake {
            later_work: true,
            opens: Some(vec![]),
            ..Fake::new(false)
        };
        recover_with(&mut fixture.journal, &backend, true).unwrap();
        assert_eq!(*backend.calls.borrow(), ["stop", "restore", "start"]);
        assert!(!crate::update_journal::pending(&fixture.journal.executable).unwrap());
    }
    #[test]
    fn divergent_binary_and_tampered_backup_are_preserved_before_service_changes() {
        for tamper_binary in [true, false] {
            let mut fixture = Fixture::new();
            fixture.swap();
            let target = if tamper_binary {
                fixture.journal.executable.clone()
            } else {
                fixture.journal.backup().unwrap()
            };
            std::fs::write(&target, b"unexpected contents").unwrap();
            let backend = Fake::new(false);
            assert!(recover_with(&mut fixture.journal, &backend, false).is_err());
            assert!(backend.calls.borrow().is_empty());
            assert_eq!(std::fs::read(&target).unwrap(), b"unexpected contents");
            assert!(crate::update_journal::pending(&fixture.journal.executable).unwrap());
        }
    }
    #[test]
    fn retry_after_failed_restart_does_not_restore_the_database_twice() {
        let mut fixture = Fixture::new();
        fixture.swap();
        let mut failing = Fake::new(false);
        failing.fail_start = true;
        assert!(recover_with(&mut fixture.journal, &failing, false).is_err());
        assert_eq!(
            *failing.calls.borrow(),
            ["start", "stop", "restore", "start"]
        );
        let mut reloaded = Journal::load(&fixture.journal.executable).unwrap();
        let backend = Fake::new(false);
        recover_with(&mut reloaded, &backend, false).unwrap();
        assert_eq!(*backend.calls.borrow(), ["stop", "start"]);
    }
    #[test]
    fn explicit_configuration_with_missing_parent_is_rejected_even_in_dry_run() {
        let fixture = Fixture::new();
        assert!(
            run(&Args {
                executable: fixture.journal.executable.clone(),
                config: Some(fixture.journal.directory.join("missing/server.toml")),
                confirm_recovery: false,
                dry_run: true,
                wait: false,
                set_later_work_aside: false,
            })
            .is_err()
        );
    }
}
