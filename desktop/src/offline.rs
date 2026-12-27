// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands of the desk without a server (`docs/specs/circulation/offline.md`,
//! section 7). They run away from the thread that draws the window, because the system may
//! ask the person to unlock the keychain.
#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments such as `State` and `AppHandle` over by value"
)]

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jiff::Zoned;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::journal::act::Typed;
use crate::journal::keychain::Keychain;
use crate::journal::koc::koc;
use crate::journal::{Journal, JournalError, Operation, Recorded, has_records, set_aside};
use crate::{Event, Shell, lock};

/// The journal of this computer, opened when the desk first needs it.
#[derive(Default)]
pub(crate) struct Desk(Mutex<Option<Journal>>);

/// The journal, as the screen shows it.
#[derive(Serialize)]
pub(crate) struct JournalView {
    operations: Vec<Operation>,
    /// Records of the file that do not open.
    unread: u32,
    /// Whether everything recorded went into a file for the server.
    handed: bool,
    /// Whether something did, and can be erased once the server has it.
    erasable: bool,
    /// The record of the act just asked for.
    number: Option<u32>,
    /// Whether that act was already there.
    already: bool,
}

impl JournalView {
    fn of(journal: &Journal, recorded: Option<Recorded>) -> Self {
        let (number, already) = match recorded {
            Some(Recorded::Now(number)) => (Some(number), false),
            Some(Recorded::Already(number)) => (Some(number), true),
            None => (None, false),
        };
        let handed = |done: &Operation| journal.handed().is_some_and(|upto| done.number <= upto);
        let operations = journal.operations();
        Self {
            handed: !operations.is_empty() && operations.iter().all(handed),
            erasable: operations.iter().any(handed),
            operations: operations.to_vec(),
            unread: journal.unread(),
            number,
            already,
        }
    }
}

/// Why the journal did not open.
#[derive(Serialize)]
pub(crate) struct Closed {
    text: String,
    /// Whether another can be begun in its place, with this one put beside.
    unreadable: bool,
}

/// Where the journal is: beside the other data of the window, which no backup of the
/// library and no profile that follows the person to another computer takes.
fn folder(app: &AppHandle, shell: &Shell) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|error| shell.messages.window_error(&error))
}

impl Desk {
    fn with<T>(
        &self,
        folder: &Path,
        what: impl FnOnce(&mut Journal) -> Result<T, JournalError>,
    ) -> Result<T, JournalError> {
        let mut slot = lock(&self.0);
        let journal = match &mut *slot {
            Some(journal) => journal,
            empty => empty.insert(Journal::open(folder, &Keychain)?),
        };
        what(journal)
    }
}

/// Whether this computer holds operations, without unlocking the keychain to know.
pub(crate) fn kept(app: &AppHandle) -> bool {
    let folder = app.path().app_local_data_dir();
    folder.is_ok_and(|folder| has_records(&folder))
}

/// Opens the journal, or begins it. Fails before the first act when the system has no
/// keychain, and never in the middle of the service.
#[tauri::command(async)]
pub(crate) fn journal_open(app: AppHandle, shell: State<'_, Shell>) -> Result<JournalView, Closed> {
    let closed = |unreadable| move |text| Closed { text, unreadable };
    let folder = folder(&app, &shell).map_err(closed(false))?;
    shell
        .desk
        .with(&folder, |journal| Ok(JournalView::of(journal, None)))
        .map_err(|error| {
            let unreadable = matches!(error, JournalError::Unreadable);
            closed(unreadable)(shell.messages.journal_error(&error))
        })
}

/// Records what the desk did, now by the clock of this computer.
#[tauri::command(async)]
pub(crate) fn journal_record(
    app: AppHandle,
    shell: State<'_, Shell>,
    typed: Typed,
) -> Result<JournalView, String> {
    let act = typed.read().map_err(|fault| shell.messages.fault(fault))?;
    let folder = folder(&app, &shell)?;
    shell
        .desk
        .with(&folder, |journal| {
            let recorded = journal.record(Zoned::now().datetime(), act)?;
            Ok(JournalView::of(journal, Some(recorded)))
        })
        .map_err(|error| shell.messages.journal_error(&error))
}

/// Takes back the act of the record `number`.
#[tauri::command(async)]
pub(crate) fn journal_undo(
    app: AppHandle,
    shell: State<'_, Shell>,
    number: u32,
) -> Result<JournalView, String> {
    let folder = folder(&app, &shell)?;
    shell
        .desk
        .with(&folder, |journal| {
            journal.undo(number)?;
            Ok(JournalView::of(journal, None))
        })
        .map_err(|error| shell.messages.journal_error(&error))
}

/// Puts a journal that cannot be read beside and begins another. Nothing is erased.
#[tauri::command(async)]
pub(crate) fn journal_set_aside(
    app: AppHandle,
    shell: State<'_, Shell>,
) -> Result<JournalView, String> {
    let folder = folder(&app, &shell)?;
    let aside = {
        // An open journal can be read, so there is nothing to put beside.
        let slot = lock(&shell.desk.0);
        if slot.is_some() {
            Ok(None)
        } else {
            set_aside(&folder, &Keychain)
        }
    };
    aside
        .and_then(|_| {
            shell
                .desk
                .with(&folder, |journal| Ok(JournalView::of(journal, None)))
        })
        .map_err(|error| shell.messages.journal_error(&error))
}

/// Writes `text` into a new file of `folder`, and never over another.
fn save(folder: &Path, name: &str, text: &str) -> std::io::Result<PathBuf> {
    let path = folder.join(name);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // It has card numbers in clear: only this person reads it.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(path)
}

/// Saves everything recorded as a `.koc` in the download folder, for a person to send. The
/// journal keeps it until [`journal_erase`].
#[tauri::command(async)]
pub(crate) fn journal_save(app: AppHandle, shell: State<'_, Shell>) -> Result<JournalView, String> {
    let folder = folder(&app, &shell)?;
    let downloads = app
        .path()
        .download_dir()
        // A Linux without the folders of the desktop has no download folder.
        .or_else(|_| app.path().home_dir())
        .map_err(|error| shell.messages.window_error(&error))?;
    let (path, view) = shell
        .desk
        .with(&folder, |journal| {
            let now = Zoned::now().datetime();
            let name = format!("elzevir-offline-{}.koc", now.strftime("%Y%m%d-%H%M%S"));
            std::fs::create_dir_all(&downloads)?;
            let path = save(&downloads, &name, &koc(journal.operations()))?;
            journal.hand()?;
            Ok((path, JournalView::of(journal, None)))
        })
        .map_err(|error| shell.messages.journal_error(&error))?;
    let saved = shell.downloads().keep(path);
    if let Some(saved) = saved {
        shell.tell(Event::Saved {
            id: saved.id,
            text: shell.messages.saved(&saved.name),
        });
    }
    Ok(view)
}

/// Erases what went into a file, after the person says that the server has it.
#[tauri::command(async)]
pub(crate) fn journal_erase(
    app: AppHandle,
    shell: State<'_, Shell>,
) -> Result<JournalView, String> {
    let folder = folder(&app, &shell)?;
    // Taken out of its place, because erasing closes it; the next use opens what is left.
    let open = lock(&shell.desk.0).take();
    let erased = match open {
        Some(journal) => journal.erase_handed(&folder, &Keychain),
        None => Journal::open(&folder, &Keychain)
            .and_then(|journal| journal.erase_handed(&folder, &Keychain)),
    };
    erased
        .and_then(|()| {
            shell
                .desk
                .with(&folder, |journal| Ok(JournalView::of(journal, None)))
        })
        .map_err(|error| shell.messages.journal_error(&error))
}
