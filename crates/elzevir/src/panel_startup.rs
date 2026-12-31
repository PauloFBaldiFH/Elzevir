// SPDX-License-Identifier: GPL-3.0-or-later
//! Inspect the selected personal installation before enabling operational actions.
use crate::{
    first_use,
    server_config::{ServeArgs, Settings},
};
use elzevir_panel::{Inspection, InspectionAction, InstallationIssue, SetupOutcome};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

fn inspect(
    args: &ServeArgs,
    default: Option<&Path>,
) -> Result<(Settings, PathBuf, &'static str), Inspection> {
    let directory = args.data_dir.as_deref().or(default);
    let config = args
        .config
        .clone()
        .or_else(|| directory.map(|d| d.join(first_use::CONFIG)));
    let issue = |reason, path: &Path| Inspection {
        issue: reason,
        location: path.display().to_string(),
        managed: crate::panel_cli::managed(),
        running: false,
        administrator: None,
    };
    let config = config.ok_or_else(|| issue(InstallationIssue::Unavailable, Path::new("")))?;
    match fs::symlink_metadata(&config) {
        Ok(meta) if meta.is_file() => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound && args.config.is_none() => {
            let folder = config
                .parent()
                .ok_or_else(|| issue(InstallationIssue::Unavailable, &config))?;
            let is_new = match fs::symlink_metadata(folder) {
                Err(e) => e.kind() == io::ErrorKind::NotFound,
                Ok(meta) => {
                    meta.is_dir() && fs::read_dir(folder).is_ok_and(|mut d| d.next().is_none())
                }
            };
            let reason = if is_new && args.data_dir.is_none() {
                InstallationIssue::New
            } else if fs::symlink_metadata(folder.join("elzevir.db"))
                .is_ok_and(|meta| meta.is_file())
            {
                InstallationIssue::Legacy
            } else {
                InstallationIssue::Unavailable
            };
            let mut report = issue(reason, folder);
            let state = crate::status::inspect(folder).state;
            report.running = matches!(state, "running" | "degraded");
            if state == "stopped"
                && reason == InstallationIssue::Legacy
                && let Offline::Administrator(present) = offline(folder)
            {
                report.administrator = Some(present);
            }
            return Err(report);
        }
        _ => return Err(issue(InstallationIssue::InvalidConfig, &config)),
    }
    let mut input = args.clone();
    input.config = Some(config.clone());
    let settings = input
        .resolve()
        .map_err(|_| issue(InstallationIssue::InvalidConfig, &config))?;
    // First of all: an interrupted restore can have the database out of its place.
    if crate::restore_journal::pending(&settings.data_dir) {
        return Err(issue(InstallationIssue::Unavailable, &settings.data_dir));
    }
    let db = settings.data_dir.join("elzevir.db");
    match fs::symlink_metadata(&db) {
        Ok(meta) if meta.is_file() && meta.len() > 0 => {}
        Ok(meta) if meta.is_file() => {
            return Err(issue(
                InstallationIssue::MissingDatabase,
                &settings.data_dir,
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(issue(
                InstallationIssue::MissingDatabase,
                &settings.data_dir,
            ));
        }
        _ => return Err(issue(InstallationIssue::Unavailable, &db)),
    }
    let state = crate::status::inspect(&settings.data_dir).state;
    if state == "stopped" {
        match offline(&settings.data_dir) {
            Offline::Administrator(true) | Offline::Interrupted => {}
            Offline::Administrator(false) => {
                return Err(issue(InstallationIssue::MissingAdministrator, &db));
            }
            Offline::Damaged => {
                return Err(issue(
                    InstallationIssue::DamagedDatabase,
                    &settings.data_dir,
                ));
            }
            Offline::Unknown => return Err(issue(InstallationIssue::Unavailable, &db)),
        }
    }
    Ok((settings, config, state))
}

/// What the database of a stopped library says without being opened for writing.
#[derive(Debug, PartialEq, Eq)]
enum Offline {
    /// Whether an account has administration permission.
    Administrator(bool),
    /// The server ended without closing it, as in a power cut. Confirmed changes wait in
    /// the database's own journal, and the next start applies them.
    Interrupted,
    /// It cannot be read.
    Damaged,
    /// Another process holds the library, or a restore is pending.
    Unknown,
}

fn offline(directory: &Path) -> Offline {
    let database = directory.join("elzevir.db");
    let held = || {
        let path = directory.join("elzevir.lock");
        if !fs::symlink_metadata(&path).ok()?.is_file() {
            return None;
        }
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .ok()?;
        lock.try_lock().ok()?;
        Some(lock)
    };
    if crate::restore_journal::pending(directory) {
        return Offline::Unknown;
    }
    let Some(_lock) = held() else {
        return Offline::Unknown;
    };
    if fs::symlink_metadata(directory.join("elzevir.db-wal"))
        .is_ok_and(|file| file.is_file() && file.len() > 0)
    {
        return Offline::Interrupted;
    }
    elzevir_store::inspect_offline_administrator(&database)
        .map_or(Offline::Damaged, Offline::Administrator)
}

/// A backup can start the library where there is none, or bring back the one whose
/// database is gone.
fn restore_source(
    inspection: &Inspection,
    args: &ServeArgs,
    lang: &str,
    finished: &Arc<Mutex<Option<String>>>,
) -> Result<Option<elzevir_panel::RestoreSource>, String> {
    if !inspection.can_restore() {
        return Ok(None);
    }
    let messages = elzevir_panel::Messages::new(lang).map_err(|e| e.to_string())?;
    let directory = PathBuf::from(&inspection.location);
    let name = messages.get("inspect-restore-name");
    let target = if inspection.issue == InstallationIssue::New {
        crate::restore_new::Target::New(crate::restore_new::Destination {
            directory,
            name,
            language: lang.to_owned(),
            listen: args
                .listen
                .unwrap_or_else(crate::server_config::default_listen),
        })
    } else {
        let config = args
            .config
            .clone()
            .unwrap_or_else(|| directory.join(first_use::CONFIG));
        let saved = fs::read_to_string(&config)
            .ok()
            .and_then(|text| crate::server_config::library_name(&text));
        crate::restore_new::Target::Lost {
            directory,
            config,
            name: saved.unwrap_or(name),
        }
    };
    let mut restorer = crate::restore_new::Restorer::new(target, Arc::clone(finished));
    Ok(Some(Box::new(move |request| restorer.collect(&request))))
}

/// Starts the stopped library in the background. False when its database is damaged, which
/// a server that stops at once may have found.
fn started(args: &ServeArgs, settings: &mut Settings, config: &Path) -> Result<bool, String> {
    let saved = args.listen.is_none().then_some(config);
    settings.listen = crate::listen_port::ensure(settings.listen, saved, &settings.lang)?;
    match crate::background::launch(settings, Some(config)) {
        Err(_) if crate::lost_database::unreadable(&settings.data_dir) => Ok(false),
        launched => launched.map(|()| true),
    }
}

pub(crate) fn open(
    args: &ServeArgs,
    ascii: bool,
    auto_start: bool,
    no_self_update: bool,
    backup: Option<&str>,
) -> Result<(), String> {
    let lang = first_use::language(args.lang.as_deref());
    let default = if args.config.is_none() && args.data_dir.is_none() {
        first_use::data_dir().ok()
    } else {
        None
    };
    loop {
        let inspection = match inspect(args, default.as_deref()) {
            Ok((mut settings, config, state)) => {
                let starts = auto_start && state == "stopped" && !crate::panel_cli::managed();
                let damaged = starts && !started(args, &mut settings, &config)?;
                if state != "unavailable" && !damaged {
                    return crate::panel_cli::connected(
                        &settings,
                        Some(config),
                        ascii,
                        no_self_update,
                        backup,
                    );
                }
                Inspection {
                    location: settings.data_dir.display().to_string(),
                    issue: if damaged {
                        InstallationIssue::DamagedDatabase
                    } else {
                        InstallationIssue::Unavailable
                    },
                    managed: crate::panel_cli::managed(),
                    running: false,
                    administrator: None,
                }
            }
            Err(inspection) => inspection,
        };
        let finished = Arc::new(Mutex::new(None));
        let source = restore_source(&inspection, args, lang, &finished)?;
        let is_done = || finished.lock().is_ok_and(|name| name.is_some());
        let action =
            elzevir_panel::inspect_installation(lang, ascii, inspection, backup, source, is_done)
                .map_err(|e| e.to_string())?;
        let name = finished.lock().ok().and_then(|mut name| name.take());
        if let Some(name) = name {
            let start = elzevir_panel::setup_complete(
                lang,
                &name,
                SetupOutcome::Restored,
                !crate::panel_cli::managed(),
                ascii,
            )
            .map_err(|e| e.to_string())?;
            return open(args, ascii, start, no_self_update, None);
        }
        match action {
            None => return Ok(()),
            Some(InspectionAction::Connect) => {
                let Some(directory) = args.data_dir.as_deref().or(default.as_deref()) else {
                    continue;
                };
                if !matches!(
                    crate::status::inspect(directory).state,
                    "running" | "degraded"
                ) {
                    continue;
                }
                let mut selection = args.clone();
                selection.data_dir = Some(directory.to_owned());
                let settings = selection.resolve().map_err(|e| e.to_string())?;
                return crate::panel_cli::connected(&settings, None, ascii, no_self_update, backup);
            }
            Some(InspectionAction::Create) => {}
        }
        let mut init =
            crate::init::InitArgs::first_use(args.lang.clone(), args.listen, args.insecure_cookies);
        init.listen = crate::listen_port::ensure(init.listen, None, lang)?;
        if let Some(setup) = init.review(lang, ascii)? {
            let mut next = args.clone();
            next.lang = Some(setup.language.to_owned());
            next.listen = None;
            let name = setup.name.clone();
            let language = setup.language;
            crate::init::initialize(&init, Some(setup))?;
            let start = elzevir_panel::setup_complete(
                language,
                &name,
                SetupOutcome::Created,
                !crate::panel_cli::managed(),
                ascii,
            )
            .map_err(|e| e.to_string())?;
            return open(&next, ascii, start, no_self_update, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspection_never_creates_files_or_treats_an_unreadable_installation_as_new() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("new library #1");
        let args = ServeArgs::for_status(None, None);
        let issue = || inspect(&args, Some(&folder)).err().unwrap().issue;
        assert_eq!(issue(), InstallationIssue::New);
        assert!(!folder.exists());
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("elzevir.db"), b"existing").unwrap();
        assert_eq!(issue(), InstallationIssue::Legacy);
        fs::write(folder.join("server.toml"), b"invalid TOML").unwrap();
        assert_eq!(issue(), InstallationIssue::InvalidConfig);
        let config = crate::server_config::render_init(
            "Library",
            &folder,
            "127.0.0.1:7390".parse().unwrap(),
            true,
            None,
        )
        .unwrap();
        fs::write(folder.join("server.toml"), config).unwrap();
        fs::File::create(folder.join("elzevir.lock")).unwrap();
        assert_eq!(issue(), InstallationIssue::DamagedDatabase);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
        fs::write(folder.join("elzevir.db"), b"").unwrap();
        assert_eq!(issue(), InstallationIssue::MissingDatabase);
        fs::remove_file(folder.join("elzevir.db")).unwrap();
        assert_eq!(issue(), InstallationIssue::MissingDatabase);
        // An interrupted restore can have the database out of its place: it is recovered,
        // not restored over.
        fs::write(folder.join("elzevir-restore.json"), b"{}").unwrap();
        assert_eq!(issue(), InstallationIssue::Unavailable);
        fs::remove_file(folder.join("elzevir-restore.json")).unwrap();
        {
            let database = crate::open_store(&folder).unwrap();
            database.store.shutdown().unwrap();
        }
        assert_eq!(issue(), InstallationIssue::MissingAdministrator);
        assert!(!folder.join("elzevir.db-shm").exists());
        assert!(!folder.join("elzevir.db-wal").exists());
        fs::write(folder.join("elzevir.db-wal"), b"uncheckpointed").unwrap();
        let (_, _, state) = inspect(&args, Some(&folder)).ok().unwrap();
        assert_eq!(state, "stopped", "the start applies what waits there");
        assert_eq!(
            fs::read(folder.join("elzevir.db-wal")).unwrap(),
            b"uncheckpointed"
        );
        assert!(!folder.join("elzevir.db-shm").exists());
    }

    #[test]
    fn after_a_power_cut_the_library_opens_as_usual_with_what_was_confirmed() {
        let root = tempfile::tempdir().unwrap();
        let running = root.path().join("running");
        let data = crate::open_store(&running).unwrap();
        crate::init::create_administrator(&data.store, "ana", "a long password").unwrap();
        // The files as the power cut leaves them: the server had no time to close.
        let folder = root.path().join("library");
        fs::create_dir(&folder).unwrap();
        for name in ["elzevir.db", "elzevir.db-wal", "elzevir.lock"] {
            fs::copy(running.join(name), folder.join(name)).unwrap();
        }
        assert!(fs::metadata(folder.join("elzevir.db-wal")).unwrap().len() > 0);
        let config = crate::server_config::render_init(
            "Library",
            &folder,
            "127.0.0.1:7390".parse().unwrap(),
            true,
            None,
        )
        .unwrap();
        fs::write(folder.join("server.toml"), config).unwrap();
        let args = ServeArgs::for_status(None, None);
        assert!(inspect(&args, Some(&folder)).is_ok());
        let crate::DataDir { store, _lock: lock } = crate::open_store(&folder).unwrap();
        store.shutdown().unwrap();
        drop(lock);
        assert_eq!(offline(&folder), Offline::Administrator(true));
    }

    #[test]
    fn a_backup_is_offered_only_where_there_is_no_library_to_open() {
        let of = |issue, running, managed| {
            let inspection = Inspection {
                issue,
                location: "/library".into(),
                running,
                managed,
                administrator: None,
            };
            let args = ServeArgs::for_status(None, None);
            restore_source(&inspection, &args, "en", &Arc::default())
                .unwrap()
                .is_some()
        };
        for issue in [
            InstallationIssue::New,
            InstallationIssue::MissingDatabase,
            InstallationIssue::DamagedDatabase,
        ] {
            assert!(of(issue, false, false), "{issue:?}");
            assert!(!of(issue, true, false), "{issue:?}");
            assert!(!of(issue, false, true), "{issue:?}");
        }
        for issue in [
            InstallationIssue::Legacy,
            InstallationIssue::InvalidConfig,
            InstallationIssue::MissingAdministrator,
            InstallationIssue::Unavailable,
        ] {
            assert!(!of(issue, false, false), "{issue:?}");
        }
    }
}
