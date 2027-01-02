// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit backup recovery at the command-line boundary.

use crate::backup_archive as archive;
use crate::protected_copy::{self, Unlock};
use crate::restore_access::Keeper;
use age::secrecy::ExposeSecret as _;
use std::{
    io::Read,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

#[derive(clap::Args)]
pub(crate) struct BackupArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Create an unencrypted Zstandard backup using the running server when available.
    Now(Target),
    /// Save a stopped institution to an unencrypted .zst file (database only by default).
    SnapshotZst {
        /// Include server settings and repository files. Remote credentials are omitted.
        #[arg(long)]
        full: bool,
        /// Server settings for a full backup (defaults to `DATA_DIR/server.toml` if present).
        #[arg(long, requires = "full")]
        config: Option<PathBuf>,
        #[arg(long)]
        data_dir: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Check archive hashes and SQLite integrity.
    Verify {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        recovery_key: Option<PathBuf>,
        /// Read the password of a protected copy from the standard input.
        #[arg(long)]
        password_stdin: bool,
    },
    /// Export the recovery key for legacy .age backups to a new private file.
    Key {
        #[arg(long)]
        data_dir: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Restore a stopped institution, preserving a safety copy and rebuilding search.
    Restore {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        recovery_key: Option<PathBuf>,
        /// Read the password of a protected copy from the standard input.
        #[arg(long)]
        password_stdin: bool,
        #[arg(long)]
        data_dir: PathBuf,
        /// Existing server configuration to replace; otherwise `DATA_DIR/server.toml`.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Required acknowledgement of replacement of the stopped institution.
        #[arg(long)]
        confirm_restore: bool,
    },
    /// Undo a restore interrupted by a process or machine crash.
    RecoverRestore {
        #[arg(long)]
        data_dir: PathBuf,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        confirm_restore: bool,
    },
    /// List the previous copies that restores kept beside this institution.
    PreviousCopies {
        #[arg(long)]
        data_dir: PathBuf,
    },
    /// Remove previous copies of the institution, recording each removal.
    RemovePreviousCopy(RemovalArgs),
    /// Put a previous copy back in place of the stopped institution.
    RestorePreviousCopy(PutBackArgs),
    /// Remove the folders that interrupted restores left beside the institution.
    RemoveLeftovers(LeftoverArgs),
    /// Copy a completed backup to a new destination. It holds the data of every patron.
    Export {
        #[arg(long)]
        data_dir: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long)]
        output: PathBuf,
        /// Ask for a password without which nobody opens the copy.
        #[arg(long)]
        password: bool,
        /// Read that password from the standard input.
        #[arg(long, conflicts_with = "password")]
        password_stdin: bool,
    },
}

#[derive(clap::Args)]
struct RemovalArgs {
    #[arg(long)]
    data_dir: PathBuf,
    /// The copy to remove, as `previous-copies` lists it.
    #[arg(long, required_unless_present = "expired", conflicts_with = "expired")]
    id: Option<String>,
    /// Remove every copy past the retention instead.
    #[arg(long)]
    expired: bool,
    /// Required acknowledgement that the copy cannot be brought back.
    #[arg(long = "confirm-removal")]
    confirm: bool,
}

#[derive(clap::Args)]
struct PutBackArgs {
    #[arg(long)]
    data_dir: PathBuf,
    /// The copy to put back, as `previous-copies` lists it.
    #[arg(long)]
    id: String,
    /// Check the copy and say what would change, changing nothing.
    #[arg(long, conflicts_with = "confirm")]
    dry_run: bool,
    /// Required acknowledgement that the current state is replaced (it is saved first).
    #[arg(long = "confirm-restore")]
    confirm: bool,
}

#[derive(clap::Args)]
struct LeftoverArgs {
    #[arg(long)]
    data_dir: PathBuf,
    /// The server configuration, when it is not `server.toml` in the data folder.
    #[arg(long)]
    config: Option<PathBuf>,
    /// List what would be removed and what would be kept, removing nothing.
    #[arg(long, conflicts_with = "confirm")]
    dry_run: bool,
    /// Required acknowledgement that the folders cannot be brought back.
    #[arg(long = "confirm-removal")]
    confirm: bool,
    /// Also remove folders that hold `original-*` files.
    #[arg(long)]
    including_originals: bool,
    /// An unscoped `.tmp` staging folder to remove, by the name the list gives.
    #[arg(long)]
    also: Vec<String>,
}

#[derive(clap::Args)]
struct Target {
    #[arg(long, required_unless_present = "data_dir")]
    config: Option<PathBuf>,
    #[arg(long)]
    data_dir: Option<PathBuf>,
}

pub(crate) fn lock(directory: &Path) -> Result<crate::InstitutionLock, String> {
    archive::regular(&directory.join("elzevir.db"))?;
    lock_existing(directory)
}

/// [`lock`] for a restore, which may be what brings a missing database back.
fn lock_for_restore(directory: &Path) -> Result<crate::InstitutionLock, String> {
    match std::fs::symlink_metadata(directory.join("elzevir.db")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => lock_existing(directory),
        _ => lock(directory),
    }
}

pub(crate) fn lock_existing(directory: &Path) -> Result<crate::InstitutionLock, String> {
    let path = directory.join("elzevir.lock");
    archive::regular(&path)?;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|_| "institution lock unavailable")?;
    file.try_lock()
        .map_err(|_| "stop the institution before this operation")?;
    Ok(crate::InstitutionLock(file))
}

pub(crate) fn artifact(directory: &Path, id: &str) -> Result<PathBuf, String> {
    managed_path(&directory.join("backups"), id)
}

pub(crate) fn managed_path(folder: &Path, id: &str) -> Result<PathBuf, String> {
    use elzevir_panel::BackupFormat;
    if !crate::cloud::valid_id(id) {
        return Err("invalid backup identity".into());
    }
    let old = folder.join(BackupFormat::Age.filename(id));
    let current = folder.join(BackupFormat::Zstandard.filename(id));
    let present = |path: &Path| match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("cannot inspect backup path"),
    };
    match (present(&old)?, present(&current)?) {
        (true, true) => Err("ambiguous backup identity".into()),
        (true, false) => Ok(old),
        _ => Ok(current),
    }
}

pub(crate) fn make_directory(directory: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => Ok(()),
        Ok(_) => Err("operation directory must not be a file or link".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            #[cfg(unix)]
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(not(unix))]
            let builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder
                .create(directory)
                .map_err(|_| "cannot prepare operation directory".to_owned())
        }
        Err(_) => Err("operation directory unavailable".to_owned()),
    }
}

pub(crate) fn snapshot_zst(
    data_dir: &Path,
    output: Option<PathBuf>,
    full: bool,
    config: Option<PathBuf>,
) -> Result<(), String> {
    println!("{}", write_snapshot_zst(data_dir, output, full, config)?);
    Ok(())
}

/// [`snapshot_zst`] without printing: the answer is returned for a caller that has its own.
pub(crate) fn write_snapshot_zst(
    data_dir: &Path,
    output: Option<PathBuf>,
    full: bool,
    config: Option<PathBuf>,
) -> Result<serde_json::Value, String> {
    let _lock = lock(data_dir)?;
    let output = if let Some(path) = output {
        path
    } else {
        crate::as_owner::work(data_dir)?;
        let folder = data_dir.join("backups");
        make_directory(&folder)?;
        folder.join(format!("elzevir-{}.elzevir.zst", archive::identifier()?))
    };
    if output.extension().is_none_or(|ext| ext != "zst") {
        return Err("choose an output filename ending in .zst".into());
    }
    let control: crate::cancellation::Control = std::sync::Arc::new(|| false);
    let (scope, settings) = if full {
        let default_path = data_dir.join("server.toml");
        let config = match config {
            Some(path) => Some(path),
            None if default_path
                .try_exists()
                .map_err(|_| "cannot inspect server settings")? =>
            {
                Some(default_path)
            }
            None => None,
        };
        let settings =
            crate::server_config::ServeArgs::for_status(config, Some(data_dir.to_owned()))
                .resolve()
                .map_err(|error| error.to_string())?;
        (
            elzevir_panel::BackupScope::Full,
            crate::server_config::snapshot(&settings)
                .map_err(|_| "cannot snapshot configuration")?,
        )
    } else {
        (elzevir_panel::BackupScope::Database, String::new())
    };
    let manifest = archive::create_selected(
        data_dir,
        &settings,
        &output,
        None,
        &control,
        elzevir_panel::BackupOptions {
            scope,
            ..Default::default()
        },
        |_| Ok(()),
    )?;
    Ok(serde_json::json!({"id":manifest.id,"path":output,"state":"completed"}))
}

pub(crate) fn run(args: BackupArgs) -> Result<(), String> {
    match args.action {
        Action::SnapshotZst {
            data_dir,
            output,
            full,
            config,
        } => snapshot_zst(&data_dir, output, full, config)?,
        Action::Now(target) => now(target)?,
        Action::RecoverRestore {
            data_dir,
            config,
            confirm_restore,
        } => {
            if !confirm_restore {
                return Err("recovery requires --confirm-restore".to_owned());
            }
            crate::restore_access::keeper_of_earlier(&data_dir, None)?;
            crate::restore_journal::recover(&data_dir, config.as_deref())?;
        }
        Action::Verify {
            input,
            recovery_key,
            password_stdin,
        } => {
            let key = recovery_key.unwrap_or_default();
            let manifest = archive::verify(&input, opener(&input, key, password_stdin)?)?;
            println!(
                "{}",
                serde_json::to_string(&manifest).map_err(|_| "cannot encode manifest")?
            );
        }
        Action::Key { data_dir, output } => {
            let identity = archive::key(&data_dir.join("backup.key"), false)?;
            archive::write_new(&output, identity.to_string().expose_secret().as_bytes())?;
        }
        Action::Export {
            data_dir,
            id,
            output,
            password,
            password_stdin,
        } => {
            let password = match (password, password_stdin) {
                (_, true) => Some(protected_copy::read()?),
                (true, _) => Some(protected_copy::choose()?),
                _ => None,
            };
            export_managed(&data_dir, &id, &output, password.as_ref())?;
        }
        Action::Restore {
            input,
            recovery_key,
            password_stdin,
            data_dir,
            config,
            confirm_restore,
        } => {
            if !confirm_restore {
                return Err(
                    "restore requires --confirm-restore and a stopped institution".to_owned(),
                );
            }
            has_a_library(&data_dir, config.as_deref())?;
            let key = self::recovery_key(recovery_key.as_deref(), &input, &data_dir);
            let kept = restore(
                &input,
                opener(&input, key, password_stdin)?,
                &data_dir,
                config.as_deref(),
            )?;
            println!(
                "{}",
                restore_answer(&data_dir, &kept, jiff::Timestamp::now())
            );
        }
        Action::PreviousCopies { data_dir } => {
            println!("{}", previous_copies(&data_dir, jiff::Timestamp::now())?);
        }
        Action::RemovePreviousCopy(args) => println!("{}", remove_previous_cli(&args)?),
        Action::RestorePreviousCopy(args) => println!("{}", restore_previous(&args)?),
        Action::RemoveLeftovers(args) => println!("{}", remove_leftovers(&args)?),
    }
    Ok(())
}

/// Makes a backup now: by the server when it runs, or else here.
/// The backup of an institution whose server is stopped, with its identifier.
pub(crate) fn of_stopped(
    settings: &crate::server_config::Settings,
) -> Result<(String, PathBuf), String> {
    let directory = &settings.data_dir;
    let _lock = lock(directory)?;
    crate::as_owner::work(directory)?;
    make_directory(&directory.join("backups"))?;
    let output = artifact(directory, &archive::identifier()?)?;
    let config =
        crate::server_config::snapshot(settings).map_err(|_| "cannot snapshot configuration")?;
    let manifest = archive::create(directory, &config, &output, None)?;
    // Listed like a backup of the running server, so the panel and the retention see it.
    crate::local_artifacts::record(directory, &manifest.id)?;
    Ok((manifest.id, output))
}

fn now(target: Target) -> Result<(), String> {
    let settings = crate::server_config::ServeArgs::for_status(target.config, target.data_dir)
        .resolve()
        .map_err(|error| error.to_string())?;
    let directory = &settings.data_dir;
    if crate::status::inspect(directory).state == "stopped" {
        let (id, output) = of_stopped(&settings)?;
        println!(
            "{}",
            serde_json::json!({"id":id,"path":output,"state":"completed"})
        );
    } else {
        let info = crate::runtime_info::read(&directory.join(crate::runtime_info::NAME))?;
        let job = crate::admin::start_backup(&info)?;
        println!(
            "{}",
            serde_json::to_string(&job).map_err(|_| "cannot encode backup job")?
        );
    }
    Ok(())
}

fn remove_previous_cli(args: &RemovalArgs) -> Result<serde_json::Value, String> {
    crate::restore_access::keeper_of_earlier(&args.data_dir, args.id.as_deref())?;
    let now = jiff::Timestamp::now();
    let id = args.id.as_deref();
    let removed = remove_previous(&args.data_dir, id, args.expired, args.confirm, now)?;
    Ok(serde_json::json!({ "removed": removed }))
}

fn restore_previous(args: &PutBackArgs) -> Result<serde_json::Value, String> {
    use crate::previous_copies::PutBack;
    let mode = match (args.dry_run, args.confirm) {
        (true, _) => PutBack::DryRun,
        (false, true) => PutBack::Confirmed,
        (false, false) => {
            return Err(
                "putting a previous copy back replaces the current state (saved first); \
                 repeat with --confirm-restore, or see what would change with --dry-run"
                    .to_owned(),
            );
        }
    };
    crate::restore_access::keeper_of_earlier(&args.data_dir, Some(&args.id))?;
    crate::previous_copies::put_back(&args.data_dir, &args.id, mode, |output, config| {
        write_snapshot_zst(
            &args.data_dir,
            Some(output.to_path_buf()),
            config.is_file(),
            config.is_file().then(|| config.to_path_buf()),
        )
        .map(drop)
    })
}

fn remove_leftovers(args: &LeftoverArgs) -> Result<serde_json::Value, String> {
    if !args.dry_run && !args.confirm {
        return Err(
            "removing leftover folders cannot be undone; see what would go with --dry-run, \
             then repeat with --confirm-removal"
                .to_owned(),
        );
    }
    crate::restore_access::keeper_of_earlier(&args.data_dir, None)?;
    let config = args
        .config
        .clone()
        .unwrap_or_else(|| args.data_dir.join("server.toml"));
    crate::restore_leftovers::remove(
        &args.data_dir,
        &config,
        &crate::restore_leftovers::Removal {
            dry_run: args.dry_run,
            including_originals: args.including_originals,
            also: args.also.clone(),
        },
    )
}

/// The previous copies of the institution, as the CLI lists them.
fn previous_copies(directory: &Path, now: jiff::Timestamp) -> Result<serde_json::Value, String> {
    let days = crate::operations_config::load(directory)?.previous_copy_days;
    let copies: Vec<_> = crate::previous_copies::list(directory, true)?
        .iter()
        .map(|copy| copy.json(now, days))
        .collect();
    let leftovers: Vec<_> =
        crate::restore_leftovers::find(directory, &directory.join("server.toml"))?
            .iter()
            .map(crate::restore_leftovers::Leftover::json)
            .collect();
    Ok(serde_json::json!({
        "retention_days": days,
        "previous_copies": copies,
        "leftovers": leftovers,
    }))
}

/// What opens `input`: its password when it is a protected copy, or else the key.
fn opener(input: &Path, key: PathBuf, from_stdin: bool) -> Result<Unlock, String> {
    if !protected_copy::is_protected(input) {
        return Ok(Unlock::Key(key));
    }
    let password = if from_stdin {
        protected_copy::read()?
    } else {
        protected_copy::ask()?
    };
    Ok(Unlock::Password(password))
}

/// The key that opens `input`: the one given or, for a backup of the older encrypted
/// format, the one the library keeps in its own folder.
fn recovery_key(given: Option<&Path>, input: &Path, directory: &Path) -> PathBuf {
    let own = directory.join("backup.key");
    match given {
        Some(key) => key.to_owned(),
        None if elzevir_panel::BackupFormat::from_path(input)
            == elzevir_panel::BackupFormat::Age
            && own.is_file() =>
        {
            own
        }
        None => PathBuf::new(),
    }
}

/// The CLI's answer to a completed restore. The restore is complete: a failure to
/// describe the copy or apply the retention is reported beside it, never as a failure.
fn restore_answer(directory: &Path, kept: &Kept, now: jiff::Timestamp) -> serde_json::Value {
    let mut answer = serde_json::Map::new();
    answer.insert("state".into(), "completed".into());
    answer.insert(
        "next".into(),
        "Start the institution and check its local catalog.".into(),
    );
    answer.insert(
        "replaced_database_written_after_the_backup".into(),
        kept.written_after_backup.into(),
    );
    if !kept.replaced_readable {
        answer.insert("replaced_database_readable".into(), false.into());
    }
    match restored(directory, &kept.id, now) {
        Ok(report) => {
            answer.insert("previous_copy".into(), report.copy);
            match report.removed {
                Ok(removed) => answer.insert("removed_past_retention".into(), removed.into()),
                Err(error) => answer.insert("retention_error".into(), error.into()),
            };
        }
        Err(error) => {
            answer.insert("previous_copy_error".into(), error.into());
        }
    }
    answer.into()
}

/// What a completed restore says about the copy it kept and the retention it applied.
pub(crate) struct Restored {
    /// The copy this restore kept, as `previous-copies` lists it.
    pub copy: serde_json::Value,
    /// The older copies removed because their retention had ended, or why the retention
    /// could not be applied; the restore itself stands either way.
    pub removed: Result<Vec<String>, String>,
}

/// Applies the retention to the older previous copies, keeping `kept`, and describes
/// `kept`. The institution is still stopped and the restore is complete.
pub(crate) fn restored(
    directory: &Path,
    kept: &str,
    now: jiff::Timestamp,
) -> Result<Restored, String> {
    let days = crate::operations_config::load(directory)?.previous_copy_days;
    let removed = crate::previous_copies::apply_retention(directory, now, days, Some(kept));
    let copy = crate::previous_copies::list(directory, true)?
        .into_iter()
        .find(|copy| copy.id == kept)
        .ok_or("the restore's previous copy is missing")?;
    Ok(Restored {
        copy: copy.json(now, days),
        removed,
    })
}

/// Removes one previous copy, or every one past the retention; the removal cannot be
/// undone, so it needs `confirmed`. The institution may be stopped or running.
pub(crate) fn remove_previous(
    directory: &Path,
    id: Option<&str>,
    expired: bool,
    confirmed: bool,
    now: jiff::Timestamp,
) -> Result<Vec<String>, String> {
    if !confirmed {
        return Err(
            "removing a previous copy cannot be undone; repeat with --confirm-removal".to_owned(),
        );
    }
    let directory = directory
        .canonicalize()
        .map_err(|_| "institution unavailable")?;
    let days = crate::operations_config::load(&directory)?.previous_copy_days;
    if expired {
        return crate::previous_copies::apply_retention(&directory, now, days, None);
    }
    let copy = crate::previous_copies::list(&directory, true)?
        .into_iter()
        .find(|copy| Some(copy.id.as_str()) == id)
        .ok_or("no previous copy with that identity; list them with `previous-copies`")?;
    crate::previous_copies::remove(
        &directory,
        std::slice::from_ref(&copy),
        elzevir_app::previous_copy::RemovalCause::Confirmed,
    )
}

/// Refuses a restore into a folder that holds nothing of a library, with the way to bring one
/// to a new computer: the command replaces a library, and has no name or address to give to a
/// new one.
fn has_a_library(directory: &Path, config: Option<&Path>) -> Result<(), String> {
    let found = |path: &Path| std::fs::symlink_metadata(path).is_ok();
    let settings = directory.join("server.toml");
    if found(config.unwrap_or(&settings)) || found(&directory.join("elzevir.db")) {
        return Ok(());
    }
    Err(format!(
        "there is no library in {}. To bring a library to a new computer, open `elzevir panel` \
         and choose \"I have a backup\". With commands alone, create an empty library there \
         with `elzevir init` and repeat this command",
        directory.display()
    ))
}

/// Whether the database about to be replaced was written after `manifest`'s backup was
/// made, so that what changed since may remain only in the previous copy. A checkpoint
/// also writes the file, so this says "may", never "did".
fn written_after(manifest: &archive::Manifest, directory: &Path) -> bool {
    let Ok(made) = manifest.created_at.parse::<jiff::Timestamp>() else {
        // The reader refuses a manifest without a readable time, so this is not reached.
        return false;
    };
    ["elzevir.db", "elzevir.db-wal"].iter().any(|name| {
        std::fs::symlink_metadata(directory.join(name))
            .ok()
            .filter(std::fs::Metadata::is_file)
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|time| jiff::Timestamp::try_from(time).ok())
            .is_some_and(|written| written > made)
    })
}

pub(crate) fn copy_new(source: &Path, output: &Path) -> Result<(), String> {
    archive::regular(source)?;
    let input = std::fs::File::open(source).map_err(|_| "artifact unavailable")?;
    publish_copy(input, output, None)
}

/// Opens a managed artifact relative to its institution, even when the exporter is elevated.
///
/// With a password the copy is an age file that only the password opens, whose name says so.
pub(crate) fn export_managed(
    directory: &Path,
    id: &str,
    output: &Path,
    password: Option<&Zeroizing<String>>,
) -> Result<(), String> {
    use elzevir_panel::BackupFormat::{self, Age, Zstandard};
    let source = artifact(directory, id)?;
    if password.is_some() {
        if BackupFormat::from_path(&source) == Age {
            return Err("this older backup is already closed by the key of the library".into());
        }
        if BackupFormat::from_path(output) == Zstandard {
            return Err("the name of a copy with a password ends in .age".into());
        }
    } else if BackupFormat::from_path(&source) != BackupFormat::from_path(output) {
        return Err("use the same backup extension for the exported copy".into());
    }
    let scope = cap_std::fs::Dir::open_ambient_dir(directory, cap_std::ambient_authority())
        .map_err(|_| "institution unavailable")?;
    let relative = source
        .strip_prefix(directory)
        .map_err(|_| "invalid artifact path")?;
    let input = archive::scoped_file(&scope, relative)?.into_std();
    publish_copy(input, output, password)
}

fn publish_copy(
    mut input: std::fs::File,
    output: &Path,
    password: Option<&Zeroizing<String>>,
) -> Result<(), String> {
    let parent = output.parent().ok_or("destination needs a parent")?;
    let mut staged =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "cannot prepare export")?;
    match password {
        Some(password) => {
            protected_copy::write(&mut input, staged.as_file_mut(), password)?;
        }
        None => {
            std::io::copy(&mut input, staged.as_file_mut()).map_err(|_| "cannot copy artifact")?;
        }
    }
    staged
        .as_file()
        .sync_all()
        .map_err(|_| "cannot sync export")?;
    staged
        .persist_noclobber(output)
        .map_err(|_| "destination must be new")?;
    Ok(())
}

fn text(path: &Path) -> Result<String, String> {
    if archive::regular(path)? > 1_048_576 {
        return Err("configuration exceeds restore limit".to_owned());
    }
    let mut source = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(1_048_577).read_to_string(&mut source))
        .map_err(|_| "configuration unavailable")?;
    Ok(source)
}

/// Holds the original institution lock through all swaps and rollback paths.
/// The previous copy a completed restore kept.
#[derive(Debug)]
pub(crate) struct Kept {
    /// Its identity, as `previous-copies` lists it.
    pub id: String,
    /// Whether the replaced database was written after the backup was made.
    pub written_after_backup: bool,
    /// Whether this program could read the replaced database. When it could not (damaged,
    /// missing or of a newer version), the previous copy keeps its files as they were.
    pub replaced_readable: bool,
}

/// Returns the previous copy the restore kept.
pub(crate) fn restore(
    input: &Path,
    key: impl Into<Unlock>,
    directory: &Path,
    config: Option<&Path>,
) -> Result<Kept, String> {
    restore_allowed(
        crate::restore_access::keeper(directory),
        input,
        key,
        directory,
        config,
    )
}

/// Refuses before reading the archive, which can take minutes, and before any folder is made.
fn restore_allowed(
    access: Result<Keeper, String>,
    input: &Path,
    key: impl Into<Unlock>,
    directory: &Path,
    config: Option<&Path>,
) -> Result<Kept, String> {
    access?;
    restore_with(input, key, directory, config, rebuild)
}

fn restore_with(
    input: &Path,
    key: impl Into<Unlock>,
    directory: &Path,
    config: Option<&Path>,
    rebuild_action: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Kept, String> {
    let prepared = prepare(archive::extract(input, key)?, directory, true)?;
    let written_after_backup = written_after(&prepared.archive.manifest, directory);
    restore_inner(
        prepared,
        directory,
        config,
        rebuild_action,
        true,
        &mut false,
        None,
    )
    .map(|journal| Kept {
        id: journal.id().to_owned(),
        written_after_backup,
        replaced_readable: crate::restore_journal::safety_path(directory, journal.id())
            .is_ok_and(|copy| copy.join(crate::previous_copies::IMAGE).is_file()),
    })
}

/// Restores the checked archive over the stopped library in `directory`, whose database is
/// missing or unreadable, and returns the identity of the previous copy it kept.
pub(crate) fn restore_lost(
    archive: archive::Extracted,
    directory: &Path,
    config: &Path,
) -> Result<String, String> {
    restore_inner(
        prepare(archive, directory, true)?,
        directory,
        Some(config),
        rebuild,
        true,
        &mut false,
        None,
    )
    .map(|journal| journal.id().to_owned())
}

/// Fills the empty institution in `directory`, which keeps no previous copy.
pub(crate) fn restore_into(archive: archive::Extracted, directory: &Path) -> Result<(), String> {
    restore_inner(
        prepare(archive, directory, true)?,
        directory,
        None,
        rebuild,
        false,
        &mut false,
        None,
    )
    .map(drop)
}

pub(crate) fn restore_rollback(
    input: &Path,
    key: &Path,
    directory: &Path,
    config: Option<&Path>,
) -> Result<(), String> {
    restore_inner(
        prepare(archive::extract_full(input, key)?, directory, false)?,
        directory,
        config,
        rebuild,
        false,
        &mut false,
        None,
    )
    .map(drop)
}

pub(crate) struct Prepared {
    archive: archive::Extracted,
    configuration: Option<String>,
}

pub(crate) fn prepare(
    archive: archive::Extracted,
    directory: &Path,
    reset_schedules: bool,
) -> Result<Prepared, String> {
    let configuration = if archive.manifest.scope == elzevir_panel::BackupScope::Full {
        let destination = directory
            .canonicalize()
            .map_err(|_| "restore directory unavailable")?;
        let config = crate::server_config::relocate(
            &text(&archive.directory.path().join("server.toml"))?,
            &destination,
        )?;
        if archive.unencrypted && archive.directory.path().join("cloud.json").exists() {
            crate::cloud::require_reauthorization(archive.directory.path())?;
        }
        validate_auxiliary(archive.directory.path(), reset_schedules)?;
        Some(config)
    } else {
        None
    };
    Ok(Prepared {
        archive,
        configuration,
    })
}

pub(crate) fn restore_managed(
    restored: Prepared,
    directory: &Path,
    config: &Path,
) -> Result<crate::restore_journal::Journal, String> {
    let mut swapping = false;
    restore_inner(
        restored,
        directory,
        Some(config),
        rebuild,
        true,
        &mut swapping,
        None,
    )
    .map_err(|error| {
        if swapping {
            error
        } else {
            crate::managed_restore::BEFORE.to_owned()
        }
    })
}

/// Bind the reviewed manifest and its envelope to this personal configuration.
/// Callers hold the institution lock both at review and immediately before the swap.
pub(crate) fn personal_signature(
    directory: &Path,
    config: &Path,
    manifest: &archive::Manifest,
    unencrypted: bool,
) -> Result<String, String> {
    use sha2::{Digest as _, Sha256};
    if crate::restore_journal::pending(directory) {
        return Err(crate::managed_restore::PENDING.into());
    }
    let executable =
        crate::installation::program().map_err(|_| "restore executable unavailable")?;
    crate::personal_update::require_personal(&executable, directory, config)?;
    let directory = directory
        .canonicalize()
        .map_err(|_| "restore directory unavailable")?;
    let mut digest = Sha256::new();
    digest.update(crate::managed_restore::signature(manifest)?);
    digest.update([u8::from(unencrypted)]);
    digest.update(Sha256::digest(directory.as_os_str().as_encoded_bytes()));
    digest.update(Sha256::digest(config.as_os_str().as_encoded_bytes()));
    // Catch intervening database activity without reading the entire library.
    for name in ["elzevir.db", "elzevir.db-wal"] {
        match std::fs::symlink_metadata(directory.join(name)) {
            Ok(file) if file.is_file() => {
                let modified = file
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .ok_or("restore database timestamp unavailable")?;
                digest.update(file.len().to_le_bytes());
                digest.update(modified.as_nanos().to_le_bytes());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                digest.update(b"absent");
            }
            _ => return Err("restore database unavailable".into()),
        }
    }
    digest.update(Sha256::digest(text(config)?));
    Ok(format!("{:x}", digest.finalize()))
}

/// Apply the selected archive offline without issuing any service command.
pub(crate) fn restore_personal(
    directory: &Path,
    input: &Path,
    key: impl Into<Unlock>,
    config: &Path,
    reviewed: &str,
) -> Result<(), String> {
    use crate::managed_restore::{BEFORE, PENDING, RECOVERED};
    let prepared = prepare(archive::extract(input, key)?, directory, true)?;
    let mut swapping = false;
    restore_inner(
        prepared,
        directory,
        Some(config),
        rebuild,
        true,
        &mut swapping,
        Some(reviewed),
    )
    .map(|journal| crate::previous_copies::after_restore(directory, journal.id()))
    .map_err(|error| {
        if error == RECOVERED {
            error
        } else if swapping || crate::restore_journal::pending(directory) {
            PENDING.into()
        } else {
            BEFORE.into()
        }
    })
}

fn restore_config(
    directory: &Path,
    config: Option<&Path>,
    restored: &archive::Extracted,
    personal_review: Option<&str>,
) -> Result<PathBuf, String> {
    let config = config.map_or_else(|| directory.join("server.toml"), Path::to_owned);
    let config = crate::installation::absolute(&config)?;
    if let Some(reviewed) = personal_review
        && personal_signature(directory, &config, &restored.manifest, restored.unencrypted)?
            != reviewed
    {
        return Err(crate::managed_restore::BEFORE.into());
    }
    Ok(config)
}

fn restore_inner(
    prepared: Prepared,
    directory: &Path,
    config: Option<&Path>,
    rebuild_action: impl FnOnce(&Path) -> Result<(), String>,
    safety_snapshot: bool,
    swapping: &mut bool,
    personal_review: Option<&str>,
) -> Result<crate::restore_journal::Journal, String> {
    let keeper = crate::restore_access::keeper(directory)?;
    let directory = directory
        .canonicalize()
        .map_err(|_| "restore directory must already exist")?;
    let institution_lock = lock_for_restore(&directory)?;
    let Prepared {
        archive: restored,
        configuration,
    } = prepared;
    let full = configuration.is_some();
    let config = restore_config(&directory, config, &restored, personal_review)?;

    let stage_prefix = crate::restore_journal::stage_prefix(&directory)?;
    let stage = crate::private_temp::directory_named_in(
        crate::restore_journal::trusted_parent(&directory)?,
        &stage_prefix,
    )
    .map_err(|_| "cannot stage restore")?;
    crate::file_owner::private_to(stage.path(), keeper)?;
    let mut replacements = Vec::new();
    for (name, target) in [
        ("database.sqlite", "elzevir.db"),
        ("elzevir.toml", "elzevir.toml"),
        ("operations.toml", "operations.toml"),
        ("author-table.txt", "author-table.txt"),
        ("cloud.json", "cloud.json"),
        ("cloud-plans.json", "cloud-plans.json"),
        ("cloud-artifacts.json", "cloud-artifacts.json"),
    ] {
        if !full && name != "database.sqlite" {
            continue;
        }
        let source = restored.directory.path().join(name);
        if source.exists() {
            copy_new(&source, &stage.path().join(target))?;
        }
        replacements.push((stage.path().join(target), directory.join(target)));
    }

    let config_stage;
    if let Some(source) = configuration {
        config_stage = crate::private_temp::directory_named_in(
            config.parent().ok_or("configuration needs a parent")?,
            &stage_prefix,
        )
        .map_err(|_| "cannot stage restored configuration")?;
        archive::write_new(&config_stage.path().join("server.toml"), source.as_bytes())?;

        replacements.push((config_stage.path().join("server.toml"), config.clone()));
        // Secrets are treated as one directory, never merged with stale credentials.
        let secrets = restored.directory.path().join("secrets");
        if secrets.exists() {
            make_directory(&stage.path().join("secrets"))?;
            for entry in std::fs::read_dir(secrets).map_err(|_| "restored secrets unavailable")? {
                let entry = entry.map_err(|_| "restored secrets unavailable")?;
                copy_new(
                    &entry.path(),
                    &stage.path().join("secrets").join(entry.file_name()),
                )?;
            }
        }
        replacements.push((stage.path().join("secrets"), directory.join("secrets")));
        if restored.unencrypted {
            let name = "webdav-credentials";
            replacements.push((stage.path().join(name), directory.join(name)));
        }
    }
    crate::repository_fs::restore_archive(&directory, &restored, &institution_lock)?;
    let safety = crate::restore_journal::create_safety(&directory, keeper)?;
    if safety_snapshot {
        keep_image(&directory, &safety)?;
    }
    let journal = crate::restore_journal::Journal::begin_scoped(
        &directory,
        &safety,
        &config,
        full,
        restored.unencrypted,
    )?;
    *swapping = true;
    let result = publish(
        &journal,
        &directory,
        &config,
        &replacements,
        stage.path(),
        keeper,
        rebuild_action,
    );
    if result.is_err() {
        journal.rollback(&directory)?;
        if personal_review.is_some() {
            return Err(crate::managed_restore::RECOVERED.into());
        }
    } else {
        crate::restore_journal::Journal::commit(&directory)?;
    }
    result.map(|()| journal)
}

/// Keeps a consistent independent image of the database about to be replaced, even if
/// rebuilding the replacement fails.
///
/// A database that this program cannot read has no such image, and it is exactly when the
/// restore is needed. Its files go to the previous copy as they are, with the journal.
fn keep_image(directory: &Path, safety: &Path) -> Result<(), String> {
    let database = directory.join("elzevir.db");
    let image = safety.join(crate::previous_copies::IMAGE);
    match elzevir_store::snapshot_offline(&database, &image) {
        Ok(_) => Ok(()),
        Err(error) if elzevir_store::inspect_snapshot(&database).is_err() => {
            tracing::warn!(target: "elzevir::ops", event = "restore.replaced_unreadable", %error);
            Ok(())
        }
        // The database is good, so what failed is the copy: a full disk, for example.
        Err(_) => Err("cannot create restore safety image".to_owned()),
    }
}

/// Moves the staged files into place, rebuilds search, and gives every published
/// path the owner and access the service account needs.
fn publish(
    journal: &crate::restore_journal::Journal,
    directory: &Path,
    config: &Path,
    replacements: &[(PathBuf, PathBuf)],
    stage: &Path,
    keeper: Keeper,
    rebuild_action: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    use crate::file_owner::{KeptAccess, institution_owner, keep_access, published};
    // Move sidecars together with their database, before opening the replacement.
    for name in ["elzevir.db-wal", "elzevir.db-shm", "index"] {
        journal.preserve(directory, &directory.join(name))?;
    }
    for (source, target) in replacements {
        prepare_replacement(source, target, config, directory)?;
        // The server configuration lives outside the institution folder with its
        // own grant to the service account, which its replacement must keep. A personal
        // installation has no such account, so its configuration takes its folder's.
        let kept = if target == config && source.exists() && keeper == Keeper::Operator {
            keep_access(target, stage)?
        } else {
            KeptAccess::inherited()
        };
        journal.preserve(directory, target)?;
        if source.exists() {
            std::fs::rename(source, target).map_err(|_| "cannot publish restored file")?;
            published(target, kept)?;
        }
    }
    rebuild_action(directory)?;
    let index = directory.join("index");
    crate::file_owner::private_tree(&index, &institution_owner(directory))?;
    published(&index, KeptAccess::inherited())
}

fn validate_auxiliary(directory: &Path, reset_cloud_schedules: bool) -> Result<(), String> {
    let library = directory.join("library.toml");
    if library.exists() {
        let mut value: toml::Value = toml::from_str(&text(&library)?)
            .map_err(|_| "invalid restored library configuration")?;
        if value
            .get("call_number")
            .and_then(|call| call.get("author_table"))
            .is_some()
            && !directory.join("author-table.txt").exists()
        {
            return Err("backup is missing its configured author table".to_owned());
        }
        if directory.join("author-table.txt").exists() {
            let call = value
                .get_mut("call_number")
                .and_then(toml::Value::as_table_mut)
                .ok_or("missing author table configuration")?;
            call.insert(
                "author_table".to_owned(),
                toml::Value::String("author-table.txt".to_owned()),
            );
        }
        let library_text =
            toml::to_string_pretty(&value).map_err(|_| "invalid library configuration")?;
        std::fs::write(&library, library_text)
            .map_err(|_| "cannot prepare library configuration")?;
        std::fs::rename(&library, directory.join("elzevir.toml"))
            .map_err(|_| "cannot prepare library configuration")?;
        // The secrets of the notices are not in a backup: a computer without them gets the
        // library all the same, and is told which channels stop (backup.md).
        crate::say_missing_secrets(&crate::config::load(directory)?);
    }
    if directory.join("cloud-plans.json").exists() {
        if reset_cloud_schedules {
            crate::cloud_plans::restored(directory)?;
        } else {
            crate::cloud_plans::load(directory)?;
        }
    }
    Ok(())
}

fn prepare_replacement(
    source: &Path,
    target: &Path,
    configuration_target: &Path,
    directory: &Path,
) -> Result<(), String> {
    if source.exists() {
        let owner = crate::file_owner::institution_owner(directory);
        let reference = if target.exists() {
            target
        } else {
            owner.as_path()
        };
        if target == configuration_target {
            crate::file_owner::configuration(source, reference)?;
        } else {
            crate::file_owner::private_tree(source, reference)?;
        }
    }
    Ok(())
}

fn rebuild(directory: &Path) -> Result<(), String> {
    let store = elzevir_store::ElzevirStore::open(
        &directory.join("elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .map_err(|_| "cannot open restored database")?;
    let result = (|| {
        let opener = crate::indexes::Opener::of(directory, &store)?;
        let (index, parallelism) = opener.catalog()?;
        let options = elzevir_app::search::IndexOptions {
            parallelism,
            batch: crate::INDEX_BATCH,
        };
        elzevir_app::search::index_pending(&store, &store, &index, &options)
            .map_err(|_| "restored index rebuild failed")?;
        let subscriptions = opener.subscriptions()?;
        elzevir_app::subscription_search::index_subscriptions_until(
            &store,
            &store,
            &subscriptions,
            crate::INDEX_BATCH,
            || false,
        )
        .map_err(|_| "restored subscription index rebuild failed")?;
        let lone = opener.lone_works()?;
        let batch = crate::INDEX_BATCH;
        elzevir_app::lone_works::index_lone_works_until(&store, &store, &lone, batch, || false)
            .map_err(|_| "restored index of Works with no Instance rebuild failed")?;
        Ok(())
    })();
    result.and(
        store
            .shutdown()
            .map_err(|_| "restored database checkpoint failed".to_owned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restore_into_a_folder_without_a_library_says_how_to_bring_one() {
        let root = tempfile::tempdir().unwrap();
        for folder in [root.path().to_owned(), root.path().join("absent")] {
            let refused = has_a_library(&folder, None).unwrap_err();
            assert!(refused.contains("I have a backup"), "{refused}");
            assert!(refused.contains("elzevir init"), "{refused}");
        }
        // A library that lost one of the two still takes its backup.
        std::fs::write(root.path().join("server.toml"), "").unwrap();
        has_a_library(root.path(), None).unwrap();
        std::fs::rename(
            root.path().join("server.toml"),
            root.path().join("elzevir.db"),
        )
        .unwrap();
        has_a_library(root.path(), None).unwrap();
    }

    #[test]
    fn full_zst_restores_settings_and_requires_remote_reauthorization() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        for dir in [source.path(), destination.path()] {
            let data = crate::open_store(dir).unwrap();
            data.store.shutdown().unwrap();
            for name in ["secrets", "webdav-credentials"] {
                std::fs::create_dir_all(dir.join(name)).unwrap();
                std::fs::write(dir.join(name).join("credential"), "private").unwrap();
            }
        }
        let output = source.path().join("institution.elzevir.zst");
        std::fs::write(
            source.path().join("server.toml"),
            "[institution]\nname = 'Example Library'\n",
        )
        .unwrap();
        let id = "11".repeat(16);
        let catalog = serde_json::json!({"connections":[{"id": id, "config_id": id, "name":"Cloud folder", "provider":"webdav", "ready":true}]});
        std::fs::write(source.path().join("cloud.json"), catalog.to_string()).unwrap();
        snapshot_zst(source.path(), Some(output.clone()), true, None).unwrap();
        let key = source.path().join("backup.key");
        assert!(!key.exists());
        let manifest = archive::verify(&output, &key).unwrap();
        assert!(
            manifest
                .entries
                .iter()
                .all(|entry| !entry.name.contains("credential")
                    && !entry.name.starts_with("secrets/"))
        );
        restore(&output, &key, destination.path(), None).unwrap();
        let settings = std::fs::read_to_string(destination.path().join("server.toml")).unwrap();
        assert!(settings.contains("Example Library"));
        assert!(
            !crate::cloud::connection(destination.path(), &id)
                .unwrap()
                .ready
        );
        assert!(!destination.path().join("secrets").exists());
        assert!(!destination.path().join("webdav-credentials").exists());
        elzevir_store::inspect_snapshot(&destination.path().join("elzevir.db")).unwrap();
    }
    #[test]
    fn a_restore_without_the_needed_rights_changes_nothing_and_says_what_to_do() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("library");
        let image = root.path().join("copy.elzevir.zst");
        drop(crate::open_store(&directory).unwrap());
        snapshot_zst(&directory, Some(image.clone()), false, None).unwrap();
        let files = |folder: &Path| {
            let mut found: Vec<_> = std::fs::read_dir(folder)
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    (
                        entry.file_name(),
                        entry.metadata().unwrap().modified().unwrap(),
                    )
                })
                .collect();
            found.sort();
            found
        };
        let before = (files(root.path()), files(&directory));
        let refused = restore_allowed(
            Err(crate::restore_access::NEEDS_ADMINISTRATOR.to_owned()),
            &image,
            Path::new(""),
            &directory,
            None,
        );
        assert_eq!(
            refused.unwrap_err(),
            crate::restore_access::NEEDS_ADMINISTRATOR
        );
        // Neither a staging folder beside the library nor a new file inside it.
        assert_eq!((files(root.path()), files(&directory)), before);
        restore_allowed(
            Ok(Keeper::Operator),
            &image,
            Path::new(""),
            &directory,
            None,
        )
        .unwrap();
    }
    #[test]
    fn database_restore_preserves_credentials_and_excludes_concurrent_restore() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path();
        let data = crate::open_store(directory).unwrap();
        let image = directory.join("database.age");
        let key = directory.join("backup.key");
        let config = directory.join("server.toml");
        let control: crate::cancellation::Control = std::sync::Arc::new(|| false);
        archive::create_selected(
            directory,
            "",
            &image,
            Some(data.store.readers()),
            &control,
            elzevir_panel::BackupOptions {
                scope: elzevir_panel::BackupScope::Database,
                ..Default::default()
            },
            |_| Ok(()),
        )
        .unwrap();
        data.store.shutdown().unwrap();
        let crate::DataDir {
            _lock: lock_file, ..
        } = data;
        drop(lock_file);
        let secrets = directory.join("secrets");
        std::fs::create_dir_all(&secrets).unwrap();
        std::fs::write(secrets.join("credential"), "original").unwrap();
        std::fs::write(&config, "original configuration").unwrap();
        let old_key = std::fs::read(&key).unwrap();
        restore_with(&image, &key, directory, Some(&config), |target| {
            std::thread::scope(|s| {
                let competing = s.spawn(|| restore(&image, &key, target, Some(&config)));
                assert_eq!(
                    competing.join().unwrap().unwrap_err(),
                    "stop the institution before this operation"
                );
            });
            rebuild(target)
        })
        .unwrap();
        assert_eq!(std::fs::read(key).unwrap(), old_key);
        assert_eq!(
            std::fs::read_to_string(config).unwrap(),
            "original configuration"
        );
        assert_eq!(
            std::fs::read_to_string(secrets.join("credential")).unwrap(),
            "original"
        );
        assert!(!crate::restore_journal::pending(directory));
    }
    #[test]
    fn restore_preserves_lock_inode_relocates_config_and_rolls_back_a_rebuild_failure() {
        let directory = tempfile::tempdir().unwrap();
        let data = crate::open_store(directory.path()).unwrap();
        let settings =
            crate::server_config::ServeArgs::for_status(None, Some(directory.path().to_owned()))
                .resolve()
                .unwrap();
        let config = crate::server_config::snapshot(&settings).unwrap();
        let image = directory.path().join("backup.age");
        archive::create(
            directory.path(),
            &config,
            &image,
            Some(data.store.readers()),
        )
        .unwrap();
        data.store.shutdown().unwrap();
        let crate::DataDir {
            _lock: lock_file, ..
        } = data;
        drop(lock_file);
        let original = std::fs::read(directory.path().join("elzevir.db")).unwrap();
        let marker = directory.path().join("elzevir.toml");
        std::fs::write(&marker, "[library]\ntime_zone='UTC'\n").unwrap();
        assert!(
            restore_with(
                &image,
                &directory.path().join("backup.key"),
                directory.path(),
                None,
                |_| Err("forced rebuild failure".to_owned())
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read(directory.path().join("elzevir.db")).unwrap(),
            original
        );
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap(),
            "[library]\ntime_zone='UTC'\n"
        );
        // A separately opened handle must conflict with the same lock throughout restore.
        let mut checked = false;
        restore_with(
            &image,
            &directory.path().join("backup.key"),
            directory.path(),
            None,
            |target| {
                checked = true;
                assert!(lock(target).is_err());
                rebuild(target)
            },
        )
        .unwrap();
        assert!(checked);
        assert!(
            !marker.exists(),
            "an absent library configuration must remove stale configuration"
        );
        assert_eq!(
            crate::server_config::ServeArgs::for_status(
                Some(directory.path().join("server.toml")),
                None
            )
            .resolve()
            .unwrap()
            .data_dir,
            directory.path().canonicalize().unwrap()
        );
        let reopened = crate::open_store(directory.path()).unwrap();
        reopened.store.shutdown().unwrap();
    }
}

#[cfg(test)]
#[path = "backup_author_sections.rs"]
mod author_sections;

#[cfg(test)]
#[path = "restore_over_damage.rs"]
mod over_damage;
