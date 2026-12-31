// SPDX-License-Identifier: GPL-3.0-or-later
//! Restores a backup from the panel into a library that does not exist yet (backup.md,
//! "Restore on a new installation"), or over one whose database is missing or damaged
//! (backup.md, "When the library's database is damaged or missing").
//!
//! A new library is prepared in a private folder beside the destination, which receives its name
//! in one step at the end. A refusal, a full disk or a power cut leaves no half library.

use crate::backup_archive as archive;
use elzevir_panel::{BackupFormat, BackupScope, ObservationRequest, Operation, RestoreReview};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Where the library goes and what it uses when the backup does not say.
pub(crate) struct Destination {
    /// The data folder, absent or empty.
    pub directory: PathBuf,
    /// Name of a library whose backup holds only the database.
    pub name: String,
    pub language: String,
    pub listen: SocketAddr,
}

/// The library that the backup brings back.
pub(crate) enum Target {
    /// None exists yet.
    New(Destination),
    /// It exists, stopped, and its database is missing or cannot be read.
    Lost {
        /// Its data folder.
        directory: PathBuf,
        /// Its server configuration.
        config: PathBuf,
        /// Its name, when the backup does not say.
        name: String,
    },
}

impl Target {
    /// Restores the checked archive and returns the name of the library.
    fn receive(&self, extracted: archive::Extracted) -> Result<String, String> {
        match self {
            Self::New(destination) => create(extracted, destination),
            Self::Lost {
                directory,
                config,
                name,
            } => {
                let restored = extracted.library().unwrap_or_else(|| name.clone());
                let kept = crate::backup_cli::restore_lost(extracted, directory, config)?;
                crate::previous_copies::after_restore(directory, &kept);
                Ok(restored)
            }
        }
    }
}

/// The panel's side of the restore: checks the chosen file, then applies the reviewed one.
pub(crate) struct Restorer {
    target: Target,
    reviewed: Option<(RestoreReview, PathBuf, PathBuf, String)>,
    result: Option<&'static str>,
    finished: Arc<Mutex<Option<String>>>,
}

impl Restorer {
    /// `finished` receives the name of the library once it exists.
    pub(crate) fn new(target: Target, finished: Arc<Mutex<Option<String>>>) -> Self {
        Self {
            target,
            reviewed: None,
            result: None,
            finished,
        }
    }

    pub(crate) fn collect(&mut self, request: &ObservationRequest) -> elzevir_panel::Snapshot {
        match request {
            ObservationRequest::Operate(Operation::Restore { input, key }) => {
                self.reviewed = None;
                self.result = match self.review(input, key) {
                    Ok(()) => None,
                    Err(error) => Some(crate::panel_cli::restore_notice(&error)),
                };
            }
            ObservationRequest::Operate(Operation::ApplyRestore(review)) => {
                self.result = self.apply(review).err();
            }
            _ => {}
        }
        elzevir_panel::Snapshot {
            status: elzevir_panel::ServerStatus::Stopped,
            operations: elzevir_panel::Operations {
                review: self.reviewed.as_ref().map(|(review, ..)| review.clone()),
                result: self.result,
                backup_folder: std::env::home_dir(),
                ..elzevir_panel::Operations::default()
            },
            ..elzevir_panel::Snapshot::default()
        }
    }

    fn review(&mut self, input: &str, key: &str) -> Result<(), archive::ReadError> {
        let input =
            crate::installation::absolute(Path::new(input)).map_err(archive::ReadError::Source)?;
        let key = if key.is_empty() {
            PathBuf::new()
        } else {
            crate::installation::absolute(Path::new(key))?
        };
        let extracted = archive::extract(&input, &key)?;
        let signature = crate::managed_restore::signature(&extracted.manifest)?;
        let manifest = extracted.manifest.clone();
        let review = RestoreReview {
            format: if extracted.unencrypted {
                BackupFormat::Zstandard
            } else {
                BackupFormat::Age
            },
            personal_offline: true,
            token: archive::identifier()?,
            id: manifest.id,
            created: manifest.created_at,
            scope: manifest.scope,
            library: extracted.library(),
            cloud: extracted.cloud(),
            managed: false,
            file: input
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        };
        self.reviewed = Some((review, input, key, signature));
        Ok(())
    }

    fn apply(&mut self, review: &RestoreReview) -> Result<(), &'static str> {
        let (_, input, key, signature) = self
            .reviewed
            .take()
            .filter(|(current, ..)| current == review)
            .ok_or("restore-stale")?;
        let extracted = archive::extract(&input, &key)
            .map_err(|error| crate::panel_cli::restore_notice(&error))?;
        if crate::managed_restore::signature(&extracted.manifest).as_ref() != Ok(&signature) {
            return Err("restore-stale");
        }
        let name = self.target.receive(extracted).map_err(|error| {
            tracing::warn!(target: "elzevir::ops", event = "restore.new_failed", %error);
            "restore-new-failed"
        })?;
        if let Ok(mut finished) = self.finished.lock() {
            *finished = Some(name);
        }
        Ok(())
    }
}

/// Creates the library from the checked archive and returns its name.
fn create(extracted: archive::Extracted, to: &Destination) -> Result<String, String> {
    let parent = to
        .directory
        .parent()
        .ok_or("data directory needs a parent")?;
    let existing = parent
        .ancestors()
        .find(|path| path.is_dir())
        .ok_or("data directory needs an existing ancestor")?;
    crate::local_disk::check(existing)?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let full = extracted.manifest.scope == BackupScope::Full;
    let name = to
        .directory
        .file_name()
        .ok_or("data directory needs a name")?;
    let prefix = crate::restore_journal::new_stage_prefix(parent, name)?;
    let stage =
        crate::private_temp::directory_named_in(parent, &prefix).map_err(|e| e.to_string())?;
    let library = stage.path().join("data");
    crate::backup_cli::make_directory(&library)?;
    // The replacement needs an institution with its lock and owner. This one is empty.
    crate::open_store(&library)?
        .store
        .shutdown()
        .map_err(|error| error.to_string())?;
    crate::backup_cli::restore_into(extracted, &library)?;
    let config = library.join(crate::first_use::CONFIG);
    let (source, name) = if full {
        let text = std::fs::read_to_string(&config).map_err(|error| error.to_string())?;
        crate::server_config::adopt(&text, &to.directory, |listen| here(listen, to.listen))?
    } else {
        let source = crate::server_config::render_init(
            &to.name,
            &to.directory,
            to.listen,
            to.listen.ip().is_loopback(),
            Some(&to.language),
        )
        .map_err(|error| error.to_string())?;
        (source, None)
    };
    if config.exists() {
        std::fs::remove_file(&config).map_err(|error| error.to_string())?;
    }
    archive::write_new(&config, source.as_bytes())?;
    if !full {
        // A full backup brings its own schedule, or its own choice of none.
        crate::operations::start_daily(
            &library,
            &jiff::tz::TimeZone::system(),
            jiff::Timestamp::now(),
        )?;
    }
    publish(&library, &to.directory)?;
    Ok(name.unwrap_or_else(|| to.name.clone()))
}

/// The address the library answered at, unless it belonged to the computer it came from.
fn here(saved: SocketAddr, default: SocketAddr) -> SocketAddr {
    if std::net::TcpListener::bind((saved.ip(), 0)).is_ok() {
        saved
    } else {
        SocketAddr::new(default.ip(), saved.port())
    }
}

/// Gives the finished library its place. Only an empty folder is replaced.
fn publish(library: &Path, directory: &Path) -> Result<(), String> {
    let emptied = match std::fs::remove_dir(directory) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err("the destination is not empty".to_owned()),
    };
    std::fs::rename(library, directory).map_err(|error| {
        if emptied && std::fs::create_dir(directory).is_err() {
            return format!("cannot publish the library nor put its empty folder back: {error}");
        }
        format!("cannot publish the library: {error}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        root: tempfile::TempDir,
        archive: PathBuf,
    }

    /// A library with a name, an address of another computer, and its backup.
    fn fixture(scope: BackupScope) -> Fixture {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        std::fs::create_dir(&source).unwrap();
        let data = crate::open_store(&source).unwrap();
        crate::init::create_administrator(&data.store, "ana", "a long password").unwrap();
        let archive = root.path().join("library.elzevir.zst");
        let config = "[institution]\nname = 'Example Library'\n\
            [server]\nlisten = '192.0.2.7:7411'\n";
        archive::create_selected(
            &source,
            config,
            &archive,
            Some(data.store.readers()),
            &(Arc::new(|| false) as crate::cancellation::Control),
            elzevir_panel::BackupOptions {
                scope,
                ..Default::default()
            },
            |_| Ok(()),
        )
        .unwrap();
        data.store.shutdown().unwrap();
        Fixture { root, archive }
    }

    fn restorer(fixture: &Fixture) -> (Restorer, PathBuf, Arc<Mutex<Option<String>>>) {
        let directory = fixture.root.path().join("home").join("elzevir");
        let finished = Arc::new(Mutex::new(None));
        let destination = Destination {
            directory: directory.clone(),
            name: "Restored library".into(),
            language: "en".into(),
            listen: "127.0.0.1:7390".parse().unwrap(),
        };
        let restorer = Restorer::new(Target::New(destination), Arc::clone(&finished));
        (restorer, directory, finished)
    }

    fn check(restorer: &mut Restorer, archive: &Path) -> elzevir_panel::Operations {
        let request = ObservationRequest::Operate(Operation::Restore {
            input: archive.display().to_string(),
            key: String::new(),
        });
        restorer.collect(&request).operations
    }

    fn entries(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_reviewed_backup_becomes_the_library_with_its_name_and_accounts() {
        let fixture = fixture(BackupScope::Full);
        let (mut restorer, directory, finished) = restorer(&fixture);
        let review = check(&mut restorer, &fixture.archive).review.unwrap();
        // The check alone creates nothing.
        assert!(!directory.parent().unwrap().exists());
        let done = restorer.collect(&ObservationRequest::Operate(Operation::ApplyRestore(
            review,
        )));
        assert_eq!(done.operations.result, None);
        assert_eq!(finished.lock().unwrap().as_deref(), Some("Example Library"));
        assert_eq!(entries(directory.parent().unwrap()), ["elzevir"]);
        let settings =
            crate::server_config::ServeArgs::for_status(Some(directory.join("server.toml")), None)
                .resolve()
                .unwrap();
        assert_eq!(settings.data_dir, directory);
        // What an interruption leaves is known as this library's, and can be removed.
        let parent = directory.parent().unwrap();
        assert_eq!(
            crate::restore_journal::new_stage_prefix(parent, directory.file_name().unwrap()),
            crate::restore_journal::stage_prefix(&directory)
        );
        // The other computer's address does not exist here. Its port stays.
        assert_eq!(settings.listen, "127.0.0.1:7411".parse().unwrap());
        assert!(
            elzevir_store::inspect_offline_administrator(&directory.join("elzevir.db")).unwrap()
        );
        crate::open_store(&directory)
            .unwrap()
            .store
            .shutdown()
            .unwrap();
    }

    #[test]
    fn a_backup_of_the_database_alone_receives_new_settings() {
        let fixture = fixture(BackupScope::Database);
        let (mut restorer, directory, finished) = restorer(&fixture);
        let review = check(&mut restorer, &fixture.archive).review.unwrap();
        restorer.collect(&ObservationRequest::Operate(Operation::ApplyRestore(
            review,
        )));
        assert_eq!(
            finished.lock().unwrap().as_deref(),
            Some("Restored library")
        );
        let text = std::fs::read_to_string(directory.join("server.toml")).unwrap();
        assert!(text.contains("Restored library") && text.contains("127.0.0.1:7390"));
    }

    #[test]
    fn a_library_that_lost_its_database_gets_it_back_and_keeps_the_damaged_file() {
        let fixture = fixture(BackupScope::Database);
        let directory = fixture.root.path().join("source");
        let config = directory.join("server.toml");
        std::fs::write(&config, "[institution]\nname = 'Our Library'\n").unwrap();
        std::fs::write(directory.join("elzevir.db"), b"damaged by the disk").unwrap();
        let finished = Arc::new(Mutex::new(None));
        let target = Target::Lost {
            directory: directory.clone(),
            config: config.clone(),
            name: "Our Library".into(),
        };
        let mut restorer = Restorer::new(target, Arc::clone(&finished));
        let review = check(&mut restorer, &fixture.archive).review.unwrap();
        let done = restorer.collect(&ObservationRequest::Operate(Operation::ApplyRestore(
            review,
        )));
        assert_eq!(done.operations.result, None);
        assert_eq!(finished.lock().unwrap().as_deref(), Some("Our Library"));
        assert!(
            elzevir_store::inspect_offline_administrator(&directory.join("elzevir.db")).unwrap()
        );
        assert!(
            std::fs::read_to_string(&config)
                .unwrap()
                .contains("Our Library"),
            "a backup of the database alone leaves the settings"
        );
        let copies = crate::previous_copies::list(&directory, false).unwrap();
        assert_eq!(
            std::fs::read(copies[0].path.join("original-elzevir.db")).unwrap(),
            b"damaged by the disk"
        );
    }

    #[test]
    fn a_damaged_file_a_changed_file_or_an_occupied_folder_creates_nothing() {
        let fixture = fixture(BackupScope::Full);
        let (mut restorer, directory, finished) = restorer(&fixture);
        let bytes = std::fs::read(&fixture.archive).unwrap();
        let damaged = fixture.root.path().join("damaged.elzevir.zst");
        std::fs::write(&damaged, &bytes[..128]).unwrap();
        let checked = check(&mut restorer, &damaged);
        assert!(checked.review.is_none() && checked.result.is_some());
        assert!(!directory.parent().unwrap().exists());

        let review = check(&mut restorer, &fixture.archive).review.unwrap();
        std::fs::write(&fixture.archive, &bytes[..128]).unwrap();
        let apply = ObservationRequest::Operate(Operation::ApplyRestore(review));
        assert!(restorer.collect(&apply).operations.result.is_some());
        // The review was for one attempt only.
        assert_eq!(
            restorer.collect(&apply).operations.result,
            Some("restore-stale")
        );
        assert!(!directory.parent().unwrap().exists());

        std::fs::write(&fixture.archive, &bytes).unwrap();
        let review = check(&mut restorer, &fixture.archive).review.unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("notes.txt"), "of the person").unwrap();
        let apply = ObservationRequest::Operate(Operation::ApplyRestore(review));
        assert_eq!(
            restorer.collect(&apply).operations.result,
            Some("restore-new-failed")
        );
        assert_eq!(entries(&directory), ["notes.txt"]);
        assert_eq!(entries(directory.parent().unwrap()), ["elzevir"]);
        assert!(finished.lock().unwrap().is_none());
    }
}
