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
use tauri::{AppHandle, Manager, State, Url};

use crate::journal::act::Typed;
use crate::journal::keychain::Keychain;
use crate::journal::koc::{digest, koc};
use crate::journal::{Journal, JournalError, Operation, Recorded, has_records, set_aside};
use crate::layout::View;
use crate::sending::{self, Branch, SendError, Sender};
use crate::{Event, MAIN, Shell, WEB, lock, switch};

/// The journal of this computer, opened when the desk first needs it.
#[derive(Default)]
pub(crate) struct Desk(Mutex<Option<Journal>>);

/// The journal, as the screen shows it.
#[derive(Clone, Debug, Serialize)]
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
        let handed_upto = journal.handed().map(|handed| handed.upto);
        let handed = |done: &Operation| handed_upto >= Some(done.number);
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
            let text = koc(journal.operations());
            let path = save(&downloads, &name, &text)?;
            journal.hand(journal.last(), digest(&text))?;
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

/// Erases what went into the last file for the server, and gives what is left. With a
/// `digest`, only when that file is still the last one.
fn erase(app: &AppHandle, shell: &Shell, digest: Option<&str>) -> Result<JournalView, String> {
    let folder = folder(app, shell)?;
    let mut slot = lock(&shell.desk.0);
    let erased = (|| {
        // Taken out of its place, because erasing closes it; the next use opens what is left.
        let journal = match slot.take() {
            Some(journal) => journal,
            None => Journal::open(&folder, &Keychain)?,
        };
        let last = journal.handed().map(|handed| handed.digest.as_str());
        if digest.is_none() || digest == last {
            journal.erase_handed(&folder, &Keychain)?;
        } else {
            *slot = Some(journal);
        }
        Ok(())
    })();
    drop(slot);
    erased
        .and_then(|()| {
            shell
                .desk
                .with(&folder, |journal| Ok(JournalView::of(journal, None)))
        })
        .map_err(|error| shell.messages.journal_error(&error))
}

/// Erases what went into a file, after the person says that the server has it.
#[tauri::command(async)]
pub(crate) fn journal_erase(
    app: AppHandle,
    shell: State<'_, Shell>,
) -> Result<JournalView, String> {
    erase(&app, &shell, None)
}

/// What the desk does after asking for the journal to be sent.
#[derive(Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub(crate) enum Step {
    /// The person signs in to the staff interface first, which the window now shows.
    SignIn,
    /// The person says at which branch the desk was.
    Branch {
        /// Those where the account works.
        branches: Vec<Branch>,
    },
    /// The person confirms the file on the page that the window now shows.
    Confirm,
    /// The server already had what was sent before, which left this computer.
    Received {
        /// What is left.
        view: JournalView,
    },
}

/// The session of the staff interface in the web view of this window. The bar never gets it.
fn session(app: &AppHandle, base: &Url) -> Option<String> {
    let web = app.get_window(MAIN)?.get_webview(WEB)?;
    let cookies = web.cookies_for_url(base.clone()).ok()?;
    cookies
        .iter()
        .find(|cookie| cookie.name() == sending::SESSION)
        .map(|cookie| cookie.value().to_owned())
}

/// Shows `address` of the server to the person.
fn show(app: &AppHandle, shell: &Shell, address: Url) -> Result<(), String> {
    let shown = (|| {
        let Some(window) = app.get_window(MAIN) else {
            return Ok(());
        };
        if let Some(web) = window.get_webview(WEB) {
            web.navigate(address)?;
        }
        switch(&window, shell, View::Web)
    })();
    shown.map_err(|error| shell.messages.window_error(&error))?;
    shell.tell(Event::View { view: View::Web });
    Ok(())
}

/// Sends the journal to the server of this window, by the same form and the same preview as
/// any other file: the person confirms it there, signed in to the staff interface.
async fn send(app: &AppHandle, shell: &Shell, branch: Option<i64>) -> Result<Step, String> {
    let said = |error: SendError| shell.messages.send_error(&error);
    let server = shell.server().ok_or_else(|| said(SendError::Stopped))?;
    let base = server.staff.unwrap_or(server.catalog);
    let folder = folder(app, shell)?;
    let (text, upto, before) = shell
        .desk
        .with(&folder, |journal| {
            let before = journal.handed().map(|handed| handed.digest.clone());
            Ok((koc(journal.operations()), journal.last(), before))
        })
        .map_err(|error| shell.messages.journal_error(&error))?;
    let page = sending::page(&base).map_err(said)?;
    let Some(session) = session(app, &base) else {
        show(app, shell, page)?;
        return Ok(Step::SignIn);
    };
    let sender = Sender::new(base, session).map_err(said)?;
    let ready = match sender.ready(before.as_deref()).await {
        Err(SendError::SignIn) => {
            show(app, shell, page)?;
            return Ok(Step::SignIn);
        }
        other => other.map_err(said)?,
    };
    if ready.received {
        let view = erase(app, shell, before.as_deref())?;
        return Ok(Step::Received { view });
    }
    let branch = match (branch, ready.branches.as_slice()) {
        (Some(chosen), _) => chosen,
        (None, [only]) => only.id,
        (None, []) => return Err(said(SendError::NoBranch)),
        (None, _) => {
            return Ok(Step::Branch {
                branches: ready.branches,
            });
        }
    };
    let preview = sender
        .send(&ready.csrf, branch, text.clone())
        .await
        .map_err(said)?;
    // Written before the person can confirm, so that the confirmation is recognized even if
    // the window closes in between.
    shell
        .desk
        .with(&folder, |journal| journal.hand(upto, digest(&text)))
        .map_err(|error| shell.messages.journal_error(&error))?;
    show(app, shell, preview)?;
    Ok(Step::Confirm)
}

/// The command that sends, apart because of what its macro writes.
pub(crate) mod command {
    #![expect(
        clippy::unreachable,
        clippy::let_underscore_must_use,
        reason = "`tauri::command` expands an asynchronous command to code with both"
    )]

    use tauri::{AppHandle, State};

    use super::Step;
    use crate::Shell;

    /// Sends the journal; `branch` is where the desk was, once the person said it.
    #[tauri::command]
    pub(crate) async fn journal_send(
        app: AppHandle,
        shell: State<'_, Shell>,
        branch: Option<i64>,
    ) -> Result<Step, String> {
        super::send(&app, &shell, branch).await
    }
}

/// The web view finished loading `url`. When it is the page of a file received, the server
/// is asked whether it is the one of this journal, and only then is it erased.
pub(crate) fn loaded(app: &AppHandle, url: &Url) {
    let shell = app.state::<Shell>();
    let Some(server) = shell.server().filter(|server| server.owns(url)) else {
        return;
    };
    if !sending::is_received_file(url) {
        return;
    }
    // Only a journal that this window opened was sent from it.
    let handed = lock(&shell.desk.0)
        .as_ref()
        .and_then(|journal| journal.handed().map(|handed| handed.digest.clone()));
    let Some(digest) = handed.filter(|digest| !digest.is_empty()) else {
        return;
    };
    let base = server.staff.unwrap_or(server.catalog);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let shell = app.state::<Shell>();
        let Some(sender) = session(&app, &base).and_then(|id| Sender::new(base, id).ok()) else {
            return;
        };
        // Any failure leaves the journal, and the next sending asks again.
        if !matches!(sender.ready(Some(&digest)).await, Ok(ready) if ready.received) {
            return;
        }
        let event = match erase(&app, &shell, Some(&digest)) {
            Ok(view) => Event::Received {
                text: shell.messages.received(),
                view,
            },
            Err(text) => Event::Failed { text },
        };
        shell.tell(event);
    });
}
