// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands of the desk without a server (`docs/specs/circulation/offline.md`,
//! section 7). They run away from the thread that draws the window, because the system may
//! ask the person to unlock the keychain.
#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments such as `State` and `AppHandle` over by value"
)]

use std::path::PathBuf;
use std::sync::Mutex;

use jiff::Zoned;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::journal::act::Typed;
use crate::journal::keychain::Keychain;
use crate::journal::{Journal, JournalError, Operation, Recorded, set_aside};
use crate::{Shell, lock};

/// The journal of this computer, opened when the desk first needs it.
#[derive(Default)]
pub(crate) struct Desk(Mutex<Option<Journal>>);

/// The journal, as the screen shows it.
#[derive(Serialize)]
pub(crate) struct JournalView {
    operations: Vec<Operation>,
    /// Records of the file that do not open.
    unread: u32,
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
        Self {
            operations: journal.operations().to_vec(),
            unread: journal.unread(),
            number,
            already,
        }
    }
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
        folder: &std::path::Path,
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

/// Opens the journal, or begins it. Fails before the first act when the system has no
/// keychain, and never in the middle of the service.
#[tauri::command(async)]
pub(crate) fn journal_open(app: AppHandle, shell: State<'_, Shell>) -> Result<JournalView, String> {
    let folder = folder(&app, &shell)?;
    shell
        .desk
        .with(&folder, |journal| Ok(JournalView::of(journal, None)))
        .map_err(|error| shell.messages.journal_error(&error))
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
            set_aside(&folder, &Keychain, Zoned::now().datetime())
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
