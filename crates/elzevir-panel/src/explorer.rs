// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place where the operator chooses a folder or a file of the computer that runs the
//! panel: a backup's destination, a file to restore, a folder to recover into. Folders are
//! read outside the input loop.
use crate::{
    BackupArtifact, BackupFormat, Messages, Mode, Operation, Panel, Section,
    access_actions::Actions,
    backup_center::{Controls, block, bytes, columns, inner, line, row},
    dashboard::text,
    entry_labels::{EntryLabel, entry_labels},
    ui::{self, Action, Scene, Variant, theme},
};
use ratatui::{
    Frame,
    crossterm::event::{Event, KeyCode, KeyEventKind, MouseButton, MouseEventKind},
    layout::{Constraint, Layout, Rect},
    style::Style,
    widgets::{Paragraph, Wrap},
};
use std::{
    ffi::OsString,
    path::{Component, Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

/// What the operator is choosing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// The folder of a new backup, with its options.
    Backup,
    /// The folder that receives a copy of an existing backup.
    Copy,
    /// The folder that a recovery or an export writes to.
    Folder,
    /// The backup file to restore.
    Archive,
    /// The key of an encrypted archive.
    Key,
}

impl Purpose {
    const fn file(self) -> bool {
        matches!(self, Self::Archive | Self::Key)
    }
    /// Whether the choice fills a form field instead of submitting the form.
    const fn field(self) -> bool {
        matches!(self, Self::Folder | Self::Archive | Self::Key)
    }
}

/// How a choice for a form field ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Cancelled,
    Chosen(String),
    /// The operator prefers to look for the backup in the cloud.
    Cloud,
}

/// More entries than this are left out, and the screen says so.
const LIMIT: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Back,
    Up,
    Refresh,
    Info,
    Places,
    Place(usize),
    FolderName,
    Path,
    Go,
    Make,
    Entry(usize),
    Scroll(bool),
    Open,
    Scope,
    Profile,
    /// Alternate between backups and every file.
    Filter,
    Cloud,
    Submit,
    Cancel,
}

struct Entry {
    name: OsString,
    directory: bool,
    size: u64,
    date: Option<String>,
}
struct Listing {
    folder: PathBuf,
    entries: Vec<Entry>,
    free: Option<u64>,
    limited: bool,
    /// The file named by the path that was opened.
    named: Option<OsString>,
}
type ReadResult = Result<Listing, &'static str>;

fn safe_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    !name.is_empty()
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
        && matches!(parts.next(), Some(Component::Normal(_)))
        && parts.next().is_none()
}

/// Which files a listing shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Files {
    All,
    Backups,
}

fn is_backup(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    [".zst", ".age"].iter().any(|suffix| name.ends_with(suffix))
}

/// A folder or a regular file. A link counts only when it leads to a folder.
fn read_entry(item: &std::fs::DirEntry) -> Option<Entry> {
    let kind = item.file_type().ok()?;
    let meta = if kind.is_symlink() {
        std::fs::metadata(item.path())
            .ok()
            .filter(std::fs::Metadata::is_dir)?
    } else if kind.is_dir() || kind.is_file() {
        item.metadata().ok()?
    } else {
        return None;
    };
    Some(Entry {
        name: item.file_name(),
        directory: meta.is_dir(),
        size: meta.len(),
        date: meta
            .modified()
            .ok()
            .and_then(|t| jiff::Timestamp::try_from(t).ok())
            .map(|t| t.strftime("%F %R UTC").to_string()),
    })
}

fn read_folder(path: &Path, managed: &Path, child: Option<&str>, files: Files) -> ReadResult {
    let mut folder = path.to_owned();
    if !folder.is_absolute() {
        return Err("mb-invalid");
    }
    if let Some(name) = child {
        if !safe_name(name) {
            return Err("mb-invalid-name");
        }
        folder = folder.join(name);
        std::fs::create_dir(&folder).map_err(|_| "mb-mkdir-failed")?;
    }
    let mut entries = Vec::new();
    let mut limited = false;
    match std::fs::read_dir(&folder) {
        Ok(items) => {
            for item in items {
                // One protected entry must not hide the rest of the folder.
                let Some(entry) = item.ok().and_then(|item| read_entry(&item)) else {
                    continue;
                };
                if files == Files::Backups && !entry.directory && !is_backup(&entry.name) {
                    continue;
                }
                if entries.len() == LIMIT {
                    limited = true;
                    break;
                }
                entries.push(entry);
            }
        }
        Err(e)
            if folder == managed && e.kind() == std::io::ErrorKind::NotFound && child.is_none() => {
        }
        Err(_) => return Err("folder-error"),
    }
    entries.sort_by(|a, b| {
        // The operator restores the latest backup more often than any other.
        let newest = if files == Files::Backups && !a.directory && !b.directory {
            b.date.cmp(&a.date)
        } else {
            std::cmp::Ordering::Equal
        };
        b.directory
            .cmp(&a.directory)
            .then(newest)
            .then_with(|| a.name.cmp(&b.name))
    });
    // The managed destination can be absent until the first backup is published.
    let measure = if folder == managed && !folder.exists() {
        folder.parent().unwrap_or(&folder)
    } else {
        &folder
    };
    let free = fs4::available_space(measure).ok();
    Ok(Listing {
        folder,
        entries,
        free,
        limited,
        named: None,
    })
}

/// Opens a folder, or the folder of the file that `path` names.
fn read_path(path: &Path, managed: &Path, purpose: Purpose, files: Files) -> ReadResult {
    if purpose.file()
        && path.is_absolute()
        && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
        && let (Some(parent), Some(name)) = (path.parent(), path.file_name())
    {
        // A file chosen by name appears even when the filter would leave it out.
        let files = if is_backup(name) { files } else { Files::All };
        let mut listing = read_folder(parent, managed, None, files)?;
        listing.named = Some(name.to_owned());
        return Ok(listing);
    }
    read_folder(path, managed, None, files)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    Path,
    Name,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Typing {
    Replace,
    Append,
    Overflow,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Files,
    Places,
    Info,
}

type Places = Vec<(&'static str, PathBuf)>;

/// Where people keep files on this computer, and its disks. An absent disk of the network can
/// take seconds to answer, so this runs outside the input loop.
fn places(managed: &Path, home: Option<PathBuf>) -> Places {
    let mut places = Vec::new();
    if let Some(home) = home {
        places.push(("mb-home", home.clone()));
        for (key, names) in [
            ("mb-docs", ["Documents", "Documentos"]),
            ("mb-downloads", ["Downloads", "Transferências"]),
        ] {
            let folder = names.map(|name| home.join(name));
            if let Some(folder) = folder.into_iter().find(|path| path.is_dir()) {
                places.push((key, folder));
            }
        }
        #[cfg(unix)]
        if let Some(user) = home.file_name() {
            for base in ["/media", "/run/media"] {
                places.extend(volumes(&Path::new(base).join(user)));
            }
        }
    }
    if let Some(root) = managed.ancestors().last() {
        places.push(("mb-root", root.to_owned()));
    }
    #[cfg(windows)]
    for letter in b'C'..=b'Z' {
        let root = PathBuf::from(format!("{}:\\", char::from(letter)));
        if root.is_dir() && !places.iter().any(|(_, p)| *p == root) {
            places.push(("mb-drive", root));
        }
    }
    #[cfg(unix)]
    if Path::new("/mnt").is_dir() {
        places.push(("mb-drive", "/mnt".into()));
    }
    places
}

/// The flash drives and disks that the desktop mounted for the person.
#[cfg(unix)]
fn volumes(folder: &Path) -> Places {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .take(8)
        .collect();
    found.sort();
    found.into_iter().map(|path| ("mb-drive", path)).collect()
}

#[derive(Clone, Copy)]
enum Archive<'a> {
    New,
    Export(&'a BackupArtifact, u64),
    Unavailable,
}

fn archive(panel: &Panel) -> Archive<'_> {
    let Some(Operation::ExportArtifact { id, .. }) = panel.form.as_ref().map(|f| &f.operation)
    else {
        return Archive::New;
    };
    // The catalog can change while the operator browses. Never follow a new first row.
    let artifact = crate::backup_center::sample(panel)
        .and_then(|s| s.operations.artifacts.iter().find(|item| item.id == *id));
    if let Some(item) = artifact
        && let Some(size) = item.bytes
    {
        Archive::Export(item, size)
    } else {
        Archive::Unavailable
    }
}

/// First entry shown. Drawing keeps the selection in view after a key moves it.
#[derive(Default)]
struct Scroll {
    offset: std::cell::Cell<usize>,
    follow: bool,
}

pub(crate) struct Explorer {
    purpose: Purpose,
    /// The library exists, so its backup folder and its cloud can be offered.
    library: bool,
    shown: Files,
    outcome: Option<Outcome>,
    managed: PathBuf,
    places: Places,
    finding: Option<Receiver<Places>>,
    history: Vec<PathBuf>,
    listing: Option<Listing>,
    request: Option<Receiver<ReadResult>>,
    back_after_read: bool,
    path: String,
    name: String,
    edit: Option<Edit>,
    typing: Typing,
    selected: Option<usize>,
    scroll: Scroll,
    notice: Option<&'static str>,
    read_error: Option<&'static str>,
    compact: View,
    remote: bool,
}
impl Explorer {
    pub(crate) fn active(panel: &Panel) -> bool {
        panel.section == Section::Backup
            && panel.form.as_ref().is_some_and(|f| {
                matches!(
                    f.operation,
                    Operation::BackupNow { .. } | Operation::ExportArtifact { .. }
                )
            })
    }
    /// The explorer of a new backup or of a copy, which is the form itself.
    pub(crate) fn start(panel: &Panel) -> Option<Self> {
        let purpose = match panel.form.as_ref().map(|f| &f.operation) {
            Some(Operation::ExportArtifact { .. }) => Purpose::Copy,
            _ => Purpose::Backup,
        };
        Self::open(panel, purpose, None)
    }

    /// The explorer that fills one field of a form, opened on the draft when there is one.
    pub(crate) fn choose(panel: &Panel, purpose: Purpose, draft: Option<&str>) -> Option<Self> {
        Self::open(panel, purpose, draft)
    }

    /// Whether the explorer fills a field, so that leaving it returns to the form.
    pub(crate) fn fills_field(&self) -> bool {
        self.purpose.field()
    }

    pub(crate) fn take_outcome(&mut self) -> Option<Outcome> {
        self.outcome.take()
    }

    fn open(panel: &Panel, purpose: Purpose, draft: Option<&str>) -> Option<Self> {
        let Mode::Live(state) = &panel.mode else {
            return None;
        };
        let managed = state.snapshot.as_ref()?.operations.backup_folder.clone()?;
        let library = panel.inspection.is_none();
        let mut picker = Self {
            purpose,
            library,
            shown: if purpose == Purpose::Archive {
                Files::Backups
            } else {
                Files::All
            },
            outcome: None,
            managed: managed.clone(),
            places: if library {
                vec![("mb-managed", managed.clone())]
            } else {
                Vec::new()
            },
            finding: None,
            history: Vec::new(),
            listing: None,
            request: None,
            back_after_read: false,
            path: String::new(),
            name: String::new(),
            edit: None,
            typing: Typing::Append,
            selected: None,
            scroll: Scroll::default(),
            notice: None,
            read_error: None,
            compact: View::Files,
            remote: ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"]
                .iter()
                .any(|k| std::env::var_os(k).is_some()),
        };
        let draft = draft
            .map(crate::restore_paths::clipboard_path)
            .map(Path::new)
            .filter(|path| path.is_absolute());
        let (tx, rx) = mpsc::channel();
        picker.finding = Some(rx);
        let folder = managed.clone();
        std::thread::spawn(move || drop(tx.send(places(&folder, std::env::home_dir()))));
        if let Some(path) = draft.and_then(Path::to_str) {
            path.clone_into(&mut picker.path);
        }
        picker.load(draft.map_or(managed, Path::to_owned), None, false);
        Some(picker)
    }
    fn load(&mut self, path: PathBuf, child: Option<String>, back: bool) {
        if self.request.is_some() {
            return;
        }
        self.notice = None;
        self.read_error = None;
        self.back_after_read = back;
        let managed = self.managed.clone();
        let (purpose, files) = (self.purpose, self.shown);
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        std::thread::spawn(move || {
            let answer = match child {
                Some(name) => read_folder(&path, &managed, Some(&name), files),
                None => read_path(&path, &managed, purpose, files),
            };
            drop(tx.send(answer));
        });
    }
    /// Whether the places of this computer are still being found, in a thread of their own.
    #[cfg(test)]
    pub(crate) fn is_finding_places(&self) -> bool {
        self.finding.is_some()
    }
    pub(crate) fn poll(&mut self) {
        if let Some(found) = self.finding.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.places.extend(found);
            self.finding = None;
        }
        let Some(rx) = &self.request else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("folder-error"),
        };
        self.request = None;
        self.finish_read(result);
    }

    fn finish_read(&mut self, result: ReadResult) {
        self.read_error = result.as_ref().err().copied();
        if let Ok(next) = result {
            self.edit = None;
            if self.back_after_read {
                self.history.pop();
            } else if let Some(old) = &self.listing
                && old.folder != next.folder
            {
                if self.history.len() >= 64 {
                    self.history.remove(0);
                }
                self.history.push(old.folder.clone());
            }
            self.path = next.folder.to_string_lossy().into_owned();
            self.notice = next.limited.then_some("mb-limit");
            let named = next.named.as_ref();
            self.selected = named.and_then(|name| {
                next.entries
                    .iter()
                    .position(|entry| !entry.directory && entry.name == *name)
            });
            self.scroll.follow = self.selected.is_some();
            self.listing = Some(next);
            self.scroll.offset.set(0);
            self.name.clear();
            self.compact = View::Files;
        }
    }
    fn destination(&self) -> Option<&Listing> {
        self.listing.as_ref().filter(|listing| {
            self.request.is_none()
                && self.edit.is_none()
                && self.read_error.is_none()
                && listing.folder.to_str() == Some(self.path.as_str())
        })
    }

    /// The file the operator selected, when a file is what the form needs.
    fn file(&self) -> Option<PathBuf> {
        let listing = self.destination()?;
        let entry = listing.entries.get(self.selected?)?;
        (!entry.directory).then(|| listing.folder.join(&entry.name))
    }

    /// The path that fills the form's field.
    fn choice(&self) -> Option<String> {
        if self.purpose.file() {
            self.file()?.to_str().map(str::to_owned)
        } else {
            self.destination().map(|_| self.path.clone())
        }
    }

    fn ready(&self, panel: &Panel) -> bool {
        if self.purpose.field() {
            return self.choice().is_some();
        }
        !panel.diagnostics.pending
            && self.destination().is_some_and(|listing| {
                listing.free != Some(0)
                    && match archive(panel) {
                        Archive::New => true,
                        Archive::Export(..) => listing.folder != self.managed,
                        Archive::Unavailable => false,
                    }
            })
    }
    fn activate(&mut self, cmd: Control, panel: &mut Panel, actions: &mut Actions) {
        if cmd == Control::Cancel {
            if self.purpose.field() {
                self.outcome = Some(Outcome::Cancelled);
            } else {
                panel.form = None;
            }
            return;
        }
        if self.request.is_some() {
            return;
        }
        let here = self
            .listing
            .as_ref()
            .map_or_else(|| self.managed.clone(), |l| l.folder.clone());
        match cmd {
            Control::Path => {
                self.compact = View::Files;
                self.edit = Some(Edit::Path);
                if self.typing != Typing::Overflow {
                    self.typing = Typing::Replace;
                }
            }
            Control::FolderName => {
                if self.destination().is_none() {
                    return;
                }
                self.compact = View::Files;
                self.edit = Some(Edit::Name);
                self.name.clear();
                self.typing = Typing::Append;
            }
            Control::Info => {
                self.compact = if self.compact == View::Info {
                    View::Files
                } else {
                    View::Info
                }
            }
            Control::Places => {
                self.compact = if self.compact == View::Places {
                    View::Files
                } else {
                    View::Places
                }
            }
            Control::Go | Control::Make => self.apply_field(cmd, here),
            Control::Up => {
                if let Some(parent) = here.parent() {
                    self.load(parent.to_owned(), None, false);
                }
            }
            Control::Back => {
                if let Some(path) = self.history.last() {
                    self.load(path.clone(), None, true);
                }
            }
            Control::Refresh => self.load(here, None, false),
            Control::Place(i) => {
                if let Some((_, p)) = self.places.get(i) {
                    self.load(p.clone(), None, false);
                }
            }
            Control::Entry(i) => self.open_entry(i, &here),
            Control::Open => self.notice = Some(actions.open(Some(here.as_os_str()))),
            Control::Scope | Control::Profile => {
                if let Some(form) = &mut panel.form {
                    next_option(form, cmd);
                }
            }
            Control::Filter if self.purpose == Purpose::Archive => {
                self.shown = match self.shown {
                    Files::All => Files::Backups,
                    Files::Backups => Files::All,
                };
                self.load(here, None, false);
            }
            Control::Cloud if self.library => self.outcome = Some(Outcome::Cloud),
            Control::Submit if self.purpose.field() => {
                self.outcome = self.choice().map(Outcome::Chosen);
            }
            Control::Submit if self.ready(panel) => self.submit(panel, &here),
            Control::Submit
            | Control::Cancel
            | Control::Filter
            | Control::Cloud
            | Control::Scroll(_) => {}
        }
    }
    /// Takes the folder shown and goes on: to the question of the password, or to the work.
    fn submit(&self, panel: &mut Panel, here: &Path) {
        if let Some(form) = &mut panel.form
            && let Some(folder) = form.values.last_mut()
        {
            if here == self.managed {
                folder.clear();
            } else {
                self.path.clone_into(folder);
            }
            if !Self::asks_password(panel) {
                panel.submit_form();
            }
        }
    }

    /// Whether the folder of a copy leads to the question of its password. A backup of the
    /// older format is already closed by the key of the library.
    fn asks_password(panel: &mut Panel) -> bool {
        if !matches!(archive(panel), Archive::Export(item, _) if item.format == BackupFormat::Zstandard)
        {
            return false;
        }
        let Some(form) = panel.form.take() else {
            return false;
        };
        panel.form = match form.operation {
            Operation::ExportArtifact { id, .. } => Some(crate::Form::new(Operation::ExportCopy {
                id,
                folder: form.values.last().cloned().unwrap_or_default(),
                password: zeroize::Zeroizing::default(),
            })),
            _ => return false,
        };
        true
    }

    /// Opens the folder, or takes the file.
    fn open_entry(&mut self, i: usize, here: &Path) {
        let Some(entry) = self.listing.as_ref().and_then(|l| l.entries.get(i)) else {
            return;
        };
        if entry.directory {
            self.load(here.join(&entry.name), None, false);
            return;
        }
        self.selected = Some(i);
        self.scroll.follow = true;
        if self.purpose.file() {
            self.outcome = self.choice().map(Outcome::Chosen);
        }
    }

    fn apply_field(&mut self, cmd: Control, here: PathBuf) {
        if self.typing == Typing::Overflow {
            return;
        }
        match (cmd, self.edit) {
            (Control::Go, None | Some(Edit::Path)) if !self.path.is_empty() => {
                // Some terminals send Explorer's quoted path as individual key events.
                let path = crate::restore_paths::clipboard_path(&self.path);
                if self.edit.is_some() && !crate::restore_paths::single(path) {
                    self.notice = Some("mb-input-limit");
                } else {
                    self.load(PathBuf::from(path), None, false);
                }
            }
            (Control::Make, Some(Edit::Name)) if !self.name.is_empty() => {
                if safe_name(&self.name) && here.to_str() == Some(self.path.as_str()) {
                    self.load(here, Some(self.name.clone()), false);
                } else {
                    self.notice = Some("mb-invalid-name");
                }
            }
            _ => self.notice = Some("mb-input-limit"),
        }
    }

    fn paste(&mut self, value: &str) {
        // A pasted or dropped path needs no field opened first.
        if self.edit.is_none() {
            self.compact = View::Files;
            self.edit = Some(Edit::Path);
        }
        let value = if self.edit == Some(Edit::Path) {
            crate::restore_paths::clipboard_path(value)
        } else {
            value
        };
        self.typing = Typing::Replace;
        self.edit_text(value);
    }

    fn edit_text(&mut self, value: &str) {
        let Some(which) = self.edit else { return };
        let field = if which == Edit::Path {
            &mut self.path
        } else {
            &mut self.name
        };
        match self.typing {
            Typing::Overflow => return,
            Typing::Replace => {
                field.clear();
                self.typing = Typing::Append;
            }
            Typing::Append => {}
        }
        let limit = if which == Edit::Path && field.starts_with('"') {
            514 // Allow for the two surrounding quotes when typing.
        } else {
            512
        };
        if !crate::restore_paths::single(value) {
            self.notice = Some("mb-input-limit");
        } else if field.chars().count() + value.chars().count() > limit {
            // Later keystrokes must not become a different name after overflow.
            self.typing = Typing::Overflow;
            self.notice = Some("mb-input-limit");
        } else {
            field.push_str(value);
            self.notice = None;
        }
    }

    fn cancel_edit(&mut self) {
        self.edit = None;
        self.typing = Typing::Append;
        self.path = self
            .listing
            .as_ref()
            .map_or_else(String::new, |l| l.folder.to_string_lossy().into_owned());
        self.notice = self
            .listing
            .as_ref()
            .filter(|l| l.limited)
            .map(|_| "mb-limit");
        self.read_error = None;
    }

    /// Moves the selection the way a file manager does.
    fn select(&mut self, code: KeyCode) {
        let count = self.listing.as_ref().map_or(0, |l| l.entries.len());
        let Some(last) = count.checked_sub(1) else {
            return;
        };
        let step = 10;
        self.selected = Some(match (code, self.selected) {
            (KeyCode::Home, _) | (KeyCode::Down | KeyCode::PageDown, None) => 0,
            (KeyCode::End, _) | (_, None) => last,
            (KeyCode::Up, Some(i)) => i.saturating_sub(1),
            (KeyCode::PageUp, Some(i)) => i.saturating_sub(step),
            (KeyCode::PageDown, Some(i)) => (i + step).min(last),
            (_, Some(i)) => (i + 1).min(last),
        });
        self.scroll.follow = true;
        self.compact = View::Files;
    }

    /// Goes to the next entry that starts with the typed letter.
    fn jump(&mut self, letter: char) {
        let Some(listing) = &self.listing else { return };
        let starts = |entry: &Entry| {
            entry
                .name
                .to_string_lossy()
                .chars()
                .next()
                .is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
        };
        let after = self.selected.map_or(0, |i| i + 1);
        let found = listing
            .entries
            .iter()
            .enumerate()
            .skip(after)
            .chain(listing.entries.iter().enumerate())
            .find(|(_, entry)| starts(entry))
            .map(|(i, _)| i);
        if found.is_some() {
            self.selected = found;
            self.scroll.follow = true;
        }
    }

    fn key(&mut self, code: KeyCode, scene: &mut Scene) -> Option<Action> {
        match code {
            KeyCode::Esc if self.request.is_some() => Some(file(Control::Cancel)),
            _ if self.request.is_some() => None,
            KeyCode::Esc => {
                if self.edit.is_some() {
                    self.cancel_edit();
                    scene.reset_input();
                    None
                } else {
                    Some(Action::File(Control::Cancel))
                }
            }
            KeyCode::Tab | KeyCode::BackTab => {
                scene.focus_next(code == KeyCode::Tab);
                None
            }
            KeyCode::Enter if self.edit.is_some() && scene.focus().is_none() => {
                Some(Action::File(if self.edit == Some(Edit::Name) {
                    Control::Make
                } else {
                    Control::Go
                }))
            }
            KeyCode::Enter | KeyCode::Char(' ') if scene.focus().is_some() => scene.focus(),
            KeyCode::Backspace if self.edit.is_some() => {
                let f = if self.edit == Some(Edit::Path) {
                    &mut self.path
                } else {
                    &mut self.name
                };
                self.notice = None;
                if self.typing == Typing::Replace {
                    f.clear();
                } else {
                    f.pop();
                }
                self.typing = Typing::Append;
                None
            }
            KeyCode::Backspace => Some(file(Control::Up)),
            KeyCode::Enter => self.selected.map(|i| file(Control::Entry(i))),
            KeyCode::Char(c) if self.edit.is_none() => {
                scene.reset_input();
                self.jump(c);
                None
            }
            KeyCode::Char(c) => {
                self.edit_text(&c.to_string());
                None
            }
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Home
            | KeyCode::End
                if self.edit.is_none() =>
            {
                scene.reset_input();
                self.select(code);
                None
            }
            _ => None,
        }
    }

    pub(crate) fn input(
        &mut self,
        event: &Event,
        scene: &mut Scene,
        panel: &mut Panel,
        actions: &mut Actions,
    ) {
        let action = match event {
            Event::Mouse(mouse) => {
                let point = (mouse.column, mouse.row).into();
                scene.pointer = Some(point);
                match mouse.kind {
                    MouseEventKind::Down(MouseButton::Left) => {
                        scene.press(point);
                        None
                    }
                    MouseEventKind::Up(MouseButton::Left) => scene.release(point),
                    MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => Some(Action::File(
                        Control::Scroll(mouse.kind == MouseEventKind::ScrollDown),
                    )),
                    _ => None,
                }
            }
            Event::Resize(..) | Event::FocusLost => {
                scene.reset_input();
                None
            }
            Event::Paste(text) if self.request.is_none() => {
                scene.reset_input();
                self.paste(text);
                None
            }
            Event::Key(k) if k.kind == KeyEventKind::Press => self.key(k.code, scene),
            _ => None,
        };
        if let Some(Action::File(c)) = action {
            if matches!(c, Control::FolderName | Control::Path) {
                scene.reset_input();
            }
            if let Control::Scroll(down) = c {
                if self.edit.is_some() {
                    return;
                }
                let limit = usize::from(scene.scroll_limit);
                let offset = self.scroll.offset.get().min(limit);
                self.scroll.follow = false;
                self.scroll.offset.set(if down {
                    (offset + 1).min(limit)
                } else {
                    offset.saturating_sub(1)
                });
            } else {
                self.activate(c, panel, actions);
            }
        }
    }
}

/// Moves the scope or the compression of the new backup to its next value.
fn next_option(form: &mut crate::Form, cmd: Control) {
    let (index, choices): (usize, &[&str]) = if cmd == Control::Scope {
        (0, &["full", "database"])
    } else {
        (1, &["fast", "balanced", "compact"])
    };
    if let Some(value) = form.values.get_mut(index) {
        let i = choices.iter().position(|x| *x == value).unwrap_or(0);
        if let Some(next) = choices.get(i + 1).or(choices.first()) {
            (*next).clone_into(value);
        }
    }
}

/// The first entry that still shows everything after it.
fn last_start(labels: &[EntryLabel], page: u16) -> usize {
    let count = labels.len();
    first_showing(labels, count.saturating_sub(1), page)
}

/// The first entry that can head a page where `index` is still whole.
fn first_showing(labels: &[EntryLabel], index: usize, page: u16) -> usize {
    let mut room = page;
    let mut first = index;
    for (i, label) in labels.iter().enumerate().take(index + 1).rev() {
        let Some(left) = room.checked_sub(label.height) else {
            break;
        };
        room = left;
        first = i;
    }
    first
}

fn file(cmd: Control) -> Action {
    Action::File(cmd)
}
impl Explorer {
    pub(crate) fn draw(&self, f: &mut Frame, panel: &Panel, m: &Messages, scene: &mut Scene) {
        scene.clear();
        let r = inner(f.area());
        ui::fill(f, f.area(), theme::muted());
        let wide = r.width >= 110;
        let large = wide && r.height >= 36;
        let review = archive(panel);
        let title = match self.purpose {
            Purpose::Backup => "mb-title",
            Purpose::Copy => "bc-copy-selected",
            Purpose::Folder => "mb-title-folder",
            Purpose::Archive => "mb-title-archive",
            Purpose::Key => "mb-title-key",
        };
        line(
            f,
            r,
            format!(
                "ELZEVIR   /   {}   /   {}",
                m.get("desk-backups"),
                m.get(title)
            ),
            theme::WARNING,
            true,
        );
        line(
            f,
            row(r, 2, 1),
            m.get(if self.remote {
                "mb-ssh"
            } else if self.purpose.field() {
                "mb-here"
            } else {
                "mb-local"
            }),
            theme::MUTED,
            false,
        );
        let tail = if large { 8 } else { 5 };
        let work = row(r, 4, r.height.saturating_sub(4 + tail));
        let mut ui = Controls { f, scene, m };
        if wide {
            let [places, list, context] = Layout::horizontal([
                Constraint::Percentage(17),
                // From here on, the whole name of a backup fits beside its size and date.
                Constraint::Percentage(if r.width >= 150 { 58 } else { 53 }),
                Constraint::Fill(1),
            ])
            .spacing(1)
            .areas(work);
            self.places(&mut ui, places);
            self.directory(&mut ui, list);
            self.context(&mut ui, context, panel, review);
        } else {
            let [local, list] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)])
                .spacing(1)
                .areas(work);
            let idle = self.edit.is_none();
            let info = (self.about(), file(Control::Info), Variant::Secondary, idle);
            let places = ("mb-places", file(Control::Places), Variant::Secondary, idle);
            if self.offers_cloud() {
                let cloud = (
                    "restore-cloud",
                    file(Control::Cloud),
                    Variant::Secondary,
                    idle,
                );
                ui.buttons(local, &[places, info, cloud]);
            } else {
                ui.buttons(local, &[places, info]);
            }
            match self.compact {
                View::Info => self.context(&mut ui, list, panel, review),
                View::Places => self.places(&mut ui, list),
                View::Files => self.directory(&mut ui, list),
            }
        }
        self.footer(&mut ui, row(r, r.height - tail, tail), panel, review, large);
    }
    /// The heading of the side column.
    const fn about(&self) -> &'static str {
        match self.purpose {
            Purpose::Backup | Purpose::Copy => "mb-format",
            Purpose::Folder => "mb-about",
            Purpose::Archive | Purpose::Key => "restore-details",
        }
    }

    fn offers_cloud(&self) -> bool {
        self.library && self.purpose == Purpose::Archive
    }

    fn footer(
        &self,
        ui: &mut Controls<'_, '_>,
        bottom: Rect,
        panel: &Panel,
        review: Archive<'_>,
        large: bool,
    ) {
        let m = ui.m;
        let tail = bottom.height;
        let state = panel.form.as_ref();
        if self.purpose == Purpose::Backup {
            let scope = if state
                .and_then(|f| f.values.first())
                .is_some_and(|v| v == "database")
            {
                "backup-db"
            } else {
                "backup-full"
            };
            let profile = match state.and_then(|f| f.values.get(1)).map(String::as_str) {
                Some("fast") => "backup-fast",
                Some("compact") => "backup-compact",
                _ => "backup-balanced",
            };
            let slots = columns(row(bottom, 0, 1), 2);
            for ((label, value, cmd), slot) in [
                ("backup-scope", scope, Control::Scope),
                ("mb-profile", profile, Control::Profile),
            ]
            .into_iter()
            .zip(slots)
            {
                ui::Button::new(
                    format!("{} · {}", m.get(label), m.get(value)),
                    file(cmd),
                    Variant::Secondary,
                )
                .draw(ui.f, slot, ui.scene);
            }
        }
        self.review_lines(ui, bottom, review);
        let bh = if large { 3 } else { 2 };
        ui.buttons(
            row(bottom, tail - bh, bh),
            &[
                (
                    "desk-cancel",
                    file(Control::Cancel),
                    Variant::Secondary,
                    true,
                ),
                (
                    match self.purpose {
                        Purpose::Backup => "desk-create",
                        Purpose::Copy => "bc-copy-out",
                        Purpose::Folder => "storage-use-folder",
                        Purpose::Archive | Purpose::Key => "mb-use-file",
                    },
                    file(Control::Submit),
                    Variant::Primary,
                    self.ready(panel),
                ),
            ],
        );
    }
    fn review_lines(&self, ui: &mut Controls<'_, '_>, bottom: Rect, review: Archive<'_>) {
        let m = ui.m;
        let feedback = self
            .notice
            .or(self.read_error)
            .or(self.request.as_ref().map(|_| "folder-loading"));
        let selected = self
            .selected
            .and_then(|i| self.listing.as_ref()?.entries.get(i));
        let detail = match review {
            Archive::New => selected.filter(|e| !e.directory).map_or_else(
                || {
                    m.get(match self.purpose {
                        Purpose::Archive => "restore-select",
                        Purpose::Key => "restore-key-detail",
                        Purpose::Folder => "storage-recovery-help",
                        Purpose::Backup | Purpose::Copy => "mb-file-name",
                    })
                },
                |e| format!("{} · {}", text(&e.name.to_string_lossy()), bytes(e.size)),
            ),
            Archive::Export(item, _) => item.format.filename(&text(&item.id)),
            Archive::Unavailable => m.get("bc-missing"),
        };
        line(
            ui.f,
            row(bottom, 1, 1),
            feedback.map_or(detail, |key| m.get(key)),
            if self.notice.is_some()
                || self.read_error.is_some()
                || matches!(review, Archive::Unavailable)
            {
                theme::WARNING
            } else {
                theme::MUTED
            },
            false,
        );
        if self.edit.is_some() && self.request.is_none() {
            line(
                ui.f,
                row(bottom, 2, 1),
                m.get("mb-edit-help"),
                theme::TEXT,
                false,
            );
        } else if bottom.width < 110 && self.compact != View::Files && self.destination().is_some()
        {
            line(
                ui.f,
                row(bottom, 2, 1),
                crate::restore_paths::label(&self.path, bottom.width),
                theme::TEXT,
                true,
            );
        } else {
            line(
                ui.f,
                row(bottom, 2, 1),
                m.get("mb-keys"),
                theme::MUTED,
                false,
            );
        }
    }
    fn places(&self, ui: &mut Controls<'_, '_>, r: Rect) {
        block(ui.f, r, ui.m.get("mb-places"));
        let t = inner(r);
        for (i, ((key, path), y)) in self.places.iter().zip(1u16..r.height).enumerate() {
            let title = if *key == "mb-drive" {
                // A flash drive is known by its name. A disk of Windows has only its letter.
                let name = path.file_name().unwrap_or(path.as_os_str());
                text(&name.to_string_lossy())
            } else {
                ui.m.get(key)
            };
            ui::Button::new(
                title,
                file(Control::Place(i)),
                if self.listing.as_ref().is_some_and(|l| l.folder == *path) {
                    Variant::Secondary
                } else {
                    Variant::Quiet
                },
            )
            .available(if self.edit.is_none() {
                ui::Availability::Enabled
            } else {
                ui::Availability::Disabled
            })
            .draw(ui.f, row(t, y, 1), ui.scene);
        }
        let after = u16::try_from(self.places.len()).unwrap_or(u16::MAX);
        if self.offers_cloud() && after.saturating_add(2) < r.height {
            ui::Button::new(
                ui.m.get("restore-cloud"),
                file(Control::Cloud),
                Variant::Quiet,
            )
            .available(if self.edit.is_none() {
                ui::Availability::Enabled
            } else {
                ui::Availability::Disabled
            })
            .draw(ui.f, row(t, after + 1, 1), ui.scene);
        }
    }
    fn context(&self, ui: &mut Controls<'_, '_>, r: Rect, panel: &Panel, review: Archive<'_>) {
        let m = ui.m;
        block(ui.f, r, m.get(self.about()));
        let t = inner(r);
        let measure = |key, size: Option<u64>| {
            let value = size.map_or_else(|| m.get("panel-unknown"), bytes);
            let label = m.values(key, &[("value", value.clone())]);
            if ratatui::text::Line::from(label.as_str()).width() > usize::from(t.width) {
                m.values(key, &[("value", format!("\n{value}"))])
            } else {
                label
            }
        };
        let space = measure("home-space", self.destination().and_then(|l| l.free));
        let mut lines = match review {
            Archive::Unavailable => vec![m.get("bc-missing"), space],
            Archive::Export(item, size) => {
                let (format, key) = match item.format {
                    BackupFormat::Age => ("mb-legacy", "bc-key-note"),
                    BackupFormat::Zstandard => ("mb-native", "bc-keyless"),
                };
                vec![
                    m.get(format),
                    m.get(key),
                    space,
                    measure("bc-size", Some(size)),
                ]
            }
            Archive::New if self.purpose == Purpose::Folder => {
                vec![m.get("storage-recovery-help"), space]
            }
            Archive::New if self.purpose == Purpose::Key => vec![m.get("restore-key-detail")],
            Archive::New if self.purpose == Purpose::Archive => {
                let entry = self
                    .selected
                    .and_then(|i| self.listing.as_ref()?.entries.get(i))
                    .filter(|entry| !entry.directory);
                let mut lines = vec![entry.map_or_else(
                    || m.get("restore-select"),
                    |entry| text(&entry.name.to_string_lossy()),
                )];
                if let Some(entry) = entry {
                    let made = entry.date.as_deref().map(|at| m.time(at));
                    lines.push(format!(
                        "{} · {}",
                        bytes(entry.size),
                        made.unwrap_or_default()
                    ));
                }
                lines.push(m.get("restore-archive-detail"));
                lines
            }
            Archive::New => {
                let estimate = crate::backup_center::sample(panel).and_then(|s| {
                    s.storage.database_bytes.map(|db| {
                        db.saturating_add(s.storage.wal_bytes.unwrap_or(0))
                            .saturating_mul(3)
                    })
                });
                vec![
                    m.get("mb-native"),
                    m.get("bc-keyless"),
                    space,
                    measure("backup-estimate", estimate),
                ]
            }
        };
        let height = t.height.saturating_sub(1);
        let paragraph = |lines: &[String]| {
            Paragraph::new(lines.join(if height < 18 { "\n" } else { "\n\n" }))
                .style(theme::surface())
                .wrap(Wrap { trim: true })
        };
        if self.purpose == Purpose::Backup {
            for key in ["mb-contents", "mb-index"] {
                lines.push(m.get(key));
                if paragraph(&lines).line_count(t.width) > usize::from(height) {
                    lines.pop();
                    break;
                }
            }
        }
        ui.f.render_widget(paragraph(&lines), row(t, 1, height));
    }
    fn directory(&self, ui: &mut Controls<'_, '_>, r: Rect) {
        let m = ui.m;
        let ready = self.request.is_none() && self.edit.is_none();
        block(ui.f, r, m.get("mb-explorer"));
        let t = inner(r);
        ui.buttons(
            row(t, 1, 1),
            &[
                (
                    "mb-back",
                    file(Control::Back),
                    Variant::Secondary,
                    !self.history.is_empty() && ready,
                ),
                ("mb-parent", file(Control::Up), Variant::Secondary, ready),
                if self.purpose.file() {
                    (
                        if self.shown == Files::All {
                            "mb-only-backups"
                        } else {
                            "mb-all-files"
                        },
                        file(Control::Filter),
                        Variant::Secondary,
                        ready && self.purpose == Purpose::Archive,
                    )
                } else {
                    (
                        "mb-new",
                        file(Control::FolderName),
                        Variant::Secondary,
                        self.destination().is_some(),
                    )
                },
                (
                    "desk-open",
                    file(Control::Open),
                    Variant::Secondary,
                    ready && ui.scene.desktop,
                ),
            ],
        );
        // At 80×18 only seven rows remain. Spend the two spacer rows on entries.
        let gap = u16::from(t.height >= 10);
        let pathrow = row(t, 2 + gap, 1);
        self.path_field(ui, pathrow);
        let header = 3 + 2 * gap;
        if self.edit.is_some() {
            ui.scene.scroll_limit = 0;
        }
        match self.edit {
            None => self.files(ui, r, header),
            Some(Edit::Path) => {
                ui.f.render_widget(
                    Paragraph::new(m.get(if self.purpose.file() {
                        "mb-check-file"
                    } else {
                        "mb-check-path"
                    }))
                    .style(theme::surface())
                    .wrap(Wrap { trim: true }),
                    row(t, header, 3),
                );
            }
            Some(Edit::Name) => {
                line(
                    ui.f,
                    row(t, header, 1),
                    m.get("mb-create-in"),
                    theme::MUTED,
                    true,
                );
                line(
                    ui.f,
                    row(t, header + 1, 1),
                    crate::restore_paths::label(&self.path, t.width),
                    theme::TEXT,
                    true,
                );
            }
        }
    }
    fn path_field(&self, ui: &mut Controls<'_, '_>, pathrow: Rect) {
        let m = ui.m;
        let name = self.edit == Some(Edit::Name);
        let [input, go] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(12)])
            .spacing(1)
            .areas(pathrow);
        let value = if name { &self.name } else { &self.path };
        let field = if name {
            Control::FolderName
        } else {
            Control::Path
        };
        if self.request.is_none() {
            ui.scene.add(input, file(field));
        }
        let shown = if name {
            format!("{} {}", m.get("mb-name"), text(&self.name))
        } else if self.edit == Some(Edit::Path) {
            crate::dashboard::safe_text(&self.path, 514)
        } else {
            let path = if self.path.is_empty() {
                self.managed.to_string_lossy()
            } else {
                self.path.as_str().into()
            };
            crate::restore_paths::label(&path, input.width)
        };
        let width = ratatui::text::Line::from(shown.as_str()).width();
        ui.f.render_widget(
            Paragraph::new(shown)
                .style(if self.edit.is_some() {
                    ui.scene.highlighted_row()
                } else {
                    Style::new().fg(theme::TEXT).bg(theme::BACKGROUND)
                })
                .scroll((
                    0,
                    u16::try_from(width)
                        .unwrap_or(u16::MAX)
                        .saturating_sub(input.width),
                )),
            input,
        );
        ui.buttons(
            go,
            &[(
                if name { "mb-make" } else { "mb-go" },
                file(if name { Control::Make } else { Control::Go }),
                Variant::Secondary,
                self.request.is_none() && !value.is_empty() && self.typing != Typing::Overflow,
            )],
        );
    }

    fn file_header(ui: &mut Controls<'_, '_>, slot: Rect) -> Layout {
        let columns = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(14),
            Constraint::Length(16),
        ])
        .spacing(1);
        let labels = ["mb-column-name", "mb-column-type", "mb-column-modified"];
        for (area, key) in columns.areas::<3>(slot).into_iter().zip(labels) {
            line(ui.f, area, ui.m.get(key), theme::MUTED, true);
        }
        columns
    }

    fn entry(
        &self,
        ui: &mut Controls<'_, '_>,
        slot: Rect,
        columns: &Layout,
        (i, e, label): (usize, &Entry, &EntryLabel),
    ) {
        let m = ui.m;
        let cols = columns.areas::<3>(slot);
        let hot = self.request.is_none() && ui.scene.add(slot, file(Control::Entry(i)));
        if hot || ui.scene.focus() == Some(file(Control::Entry(i))) || self.selected == Some(i) {
            ui::fill(ui.f, slot, ui.scene.highlighted_row());
        }
        let tint = if e.directory {
            theme::ACCENT
        } else {
            theme::TEXT
        };
        let marker = if e.directory { ">" } else { " " };
        for (n, part) in (0..slot.height).zip(label.shown.lines()) {
            let lead = if n == 0 { marker } else { " " };
            line(
                ui.f,
                row(cols[0], n, 1),
                format!("{lead} {part}"),
                tint,
                e.directory,
            );
        }
        line(
            ui.f,
            cols[1],
            if e.directory {
                m.get("mb-folder")
            } else {
                bytes(e.size)
            },
            theme::MUTED,
            false,
        );
        line(
            ui.f,
            cols[2],
            e.date.as_deref().map(|at| m.time(at)).unwrap_or_default(),
            theme::MUTED,
            false,
        );
    }

    fn files(&self, ui: &mut Controls<'_, '_>, r: Rect, header: u16) {
        let t = inner(r);
        let m = ui.m;
        let ready = self.request.is_none();
        let columns = Self::file_header(ui, row(t, header, 1));
        let first = header + 1;
        let at = t.height.saturating_sub(1);
        let entries = self
            .listing
            .as_ref()
            .map_or(&[][..], |l| l.entries.as_slice());
        let page = at.saturating_sub(first);
        let [name, ..] = columns.areas::<3>(row(t, first, 1));
        let labels = entry_labels(
            &entries
                .iter()
                .map(|e| e.name.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            name.width.saturating_sub(2),
        );
        let last = last_start(&labels, page);
        ui.scene.scroll_limit = u16::try_from(last).unwrap_or(u16::MAX);
        let mut start = self.scroll.offset.get().min(last);
        if self.scroll.follow
            && let Some(selected) = self.selected
        {
            start = start
                .min(selected)
                .max(first_showing(&labels, selected, page));
            self.scroll.offset.set(start);
        }
        if entries.is_empty() && page > 0 {
            line(
                ui.f,
                row(t, first, 1),
                m.get(if !ready {
                    "folder-loading"
                } else if self.purpose == Purpose::Archive {
                    "restore-empty-folder"
                } else {
                    "mb-no-files"
                }),
                theme::MUTED,
                false,
            );
        }
        let mut y = first;
        let mut end = start;
        for (i, (e, label)) in entries.iter().zip(&labels).enumerate().skip(start) {
            let height = label.height.min(page);
            if y + height > at {
                break;
            }
            self.entry(ui, row(t, y, height), &columns, (i, e, label));
            y += height;
            end = i + 1;
        }
        ui.buttons(
            row(t, at, 1),
            &[
                (
                    "desk-up",
                    file(Control::Scroll(false)),
                    Variant::Quiet,
                    start > 0,
                ),
                ("mb-refresh", file(Control::Refresh), Variant::Quiet, ready),
                (
                    "desk-down",
                    file(Control::Scroll(true)),
                    Variant::Quiet,
                    end < entries.len(),
                ),
            ],
        );
        if last > 0 && t.height > 9 {
            Self::scrollbar(ui, row(r, first, page), end - start, start, entries.len());
        }
    }

    fn scrollbar(ui: &mut Controls<'_, '_>, r: Rect, page: usize, start: usize, total: usize) {
        let track = Rect::new(r.right() - 1, r.y, 1, r.height);
        ui::fill(ui.f, track, theme::surface().bg(theme::BACKGROUND));
        let thumb = (page * page / total).max(1);
        let pos = (start * (page - thumb))
            .checked_div(total - page)
            .unwrap_or(0);
        ui::fill(
            ui.f,
            row(
                track,
                u16::try_from(pos).unwrap_or(0),
                u16::try_from(thumb).unwrap_or(1),
            ),
            Style::new().bg(theme::STEEL),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn places_list_existing_folders_and_each_mounted_drive() {
        let tmp = tempfile::tempdir().unwrap();
        for folder in ["home/Documentos", "media/PENDRIVE", "media/Backup 2"] {
            std::fs::create_dir_all(tmp.path().join(folder)).unwrap();
        }
        std::fs::write(tmp.path().join("media/file"), []).unwrap();
        let home = tmp.path().join("home");
        let found = places(tmp.path(), Some(home.clone()));
        assert!(found.contains(&("mb-docs", home.join("Documentos"))));
        assert!(!found.iter().any(|(key, _)| *key == "mb-downloads"));
        let media = tmp.path().join("media");
        assert_eq!(
            volumes(&media),
            [
                ("mb-drive", media.join("Backup 2")),
                ("mb-drive", media.join("PENDRIVE"))
            ]
        );
        assert!(volumes(&tmp.path().join("absent")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_opens_and_a_broken_link_does_not_hide_the_rest() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("real")).unwrap();
        std::fs::write(tmp.path().join("copy.zst"), b"x").unwrap();
        for (target, name) in [("real", "link"), ("absent", "broken"), ("copy.zst", "file")] {
            std::os::unix::fs::symlink(tmp.path().join(target), tmp.path().join(name)).unwrap();
        }
        let listing = read_folder(tmp.path(), tmp.path(), None, Files::All).unwrap();
        let names: Vec<_> = listing.entries.iter().map(|e| e.name.to_str()).collect();
        assert_eq!(names, [Some("link"), Some("real"), Some("copy.zst")]);
    }

    #[test]
    fn explorer_creates_only_an_explicit_child_and_reads_existing_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let managed = tmp.path().join("backups");
        assert!(read_folder(&managed, &managed, None, Files::All).is_ok());
        assert!(!managed.exists());
        for name in [
            "..",
            ".",
            "../external",
            "one/two",
            "C:another",
            "line\nbreak",
        ] {
            assert!(read_folder(tmp.path(), &managed, Some(name), Files::All).is_err());
        }
        let folder = read_folder(tmp.path(), &managed, Some("Revisão"), Files::All).unwrap();
        assert_eq!(folder.folder, tmp.path().join("Revisão"));
        assert!(read_folder(tmp.path(), &managed, Some("Revisão"), Files::All).is_err());
        assert!(read_folder(&tmp.path().join("missing"), &managed, None, Files::All).is_err());
    }
}

#[cfg(test)]
mod destination_tests {
    use super::*;
    use crate::{BackupArtifact, BackupFormat, Form, Institution, Snapshot};
    use ratatui::{Terminal, backend::TestBackend, layout::Position, text::Line};

    fn fixture() -> (Panel, Explorer) {
        let mut panel = Panel::live(Institution::default());
        panel.section = Section::Backup;
        panel.form = Some(Form::new(crate::backup_operation('n')));
        if let Mode::Live(state) = &mut panel.mode {
            let mut sample = Snapshot::default();
            sample.storage.database_bytes = Some(1024);
            state.snapshot = Some(sample);
        }
        let picker = Explorer {
            purpose: Purpose::Backup,
            library: true,
            shown: Files::All,
            outcome: None,
            managed: "managed".into(),
            places: vec![],
            finding: None,
            history: vec![],
            listing: Some(Listing {
                folder: "Acervo".into(),
                free: Some(8192),
                limited: false,
                named: None,
                entries: ["Ficção", "Pesquisa", "Revistas"]
                    .into_iter()
                    .map(|name| Entry {
                        name: name.into(),
                        directory: true,
                        size: 0,
                        date: None,
                    })
                    .collect(),
            }),
            request: None,
            back_after_read: false,
            path: "Acervo".into(),
            name: String::new(),
            edit: None,
            typing: Typing::Append,
            selected: None,
            scroll: Scroll::default(),
            notice: None,
            read_error: None,
            compact: View::Files,
            remote: true,
        };
        (panel, picker)
    }

    fn render(panel: &Panel, picker: &Explorer, m: &Messages, w: u16, h: u16) -> (String, Scene) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut scene = Scene::default();
        terminal
            .draw(|f| picker.draw(f, panel, m, &mut scene))
            .unwrap();
        let text = terminal
            .backend()
            .buffer()
            .content
            .chunks(usize::from(w))
            .map(|row| {
                row.iter()
                    .map(ratatui::buffer::Cell::symbol)
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        (text, scene)
    }

    fn click(scene: &mut Scene, screen: &str, label: &str) -> Option<Action> {
        let (y, prefix) = screen
            .lines()
            .enumerate()
            .find_map(|(y, line)| line.split_once(label).map(|(prefix, _)| (y, prefix)))
            .unwrap();
        let point = Position::new(
            u16::try_from(Line::from(prefix).width()).unwrap(),
            u16::try_from(y).unwrap(),
        );
        scene.press(point);
        scene.release(point)
    }

    #[test]
    fn scroll_controls_never_cover_or_activate_a_directory() {
        let (panel, picker) = fixture();
        for language in ["pt-BR", "en"] {
            let m = Messages::new(language).unwrap();
            for (w, h) in [(80, 18), (80, 19), (80, 24), (112, 18), (160, 45)] {
                let (screen, mut scene) = render(&panel, &picker, &m, w, h);
                assert_eq!(
                    click(&mut scene, &screen, &m.get("desk-up")),
                    None,
                    "{screen}"
                );
                assert_eq!(
                    click(&mut scene, &screen, "Ficção"),
                    Some(file(Control::Entry(0)))
                );
                assert_eq!(
                    click(&mut scene, &screen, &m.get("mb-refresh")),
                    Some(file(Control::Refresh))
                );
                assert!(
                    !screen
                        .lines()
                        .any(|s| s.contains("Ficção") && s.contains(&m.get("desk-up")))
                );
            }
        }
    }

    #[test]
    fn explorer_headings_align_with_entries_in_both_layouts() {
        let (panel, mut picker) = fixture();
        let date = "2026-12-19 12:00 UTC";
        picker.listing.as_mut().unwrap().entries[0].date = Some(date.into());
        for (language, kind, modified) in [
            ("pt-BR", "Tipo / tamanho", "Modificado"),
            ("en", "Type / size", "Modified"),
        ] {
            let m = Messages::new(language).unwrap();
            for w in [112, 80, 109, 110, 160] {
                let (screen, _) = render(&panel, &picker, &m, w, 18);
                let entry = screen.lines().find(|s| s.contains("Ficção")).unwrap();
                let heading = screen
                    .lines()
                    .find(|s| s.contains(modified))
                    .expect(&screen);
                let column =
                    |row: &str, label: &str| Line::from(row.split_once(label).unwrap().0).width();
                assert_eq!(column(heading, kind), column(entry, &m.get("mb-folder")));
                assert_eq!(column(heading, modified), column(entry, &m.time(date)));
            }
        }
    }

    #[test]
    fn new_backup_shows_keyless_guidance_and_both_space_values() {
        let (panel, mut picker) = fixture();
        picker.compact = View::Info;
        for language in ["pt-BR", "en"] {
            let m = Messages::new(language).unwrap();
            for (w, h) in [(80, 18), (80, 24), (112, 18), (160, 45)] {
                let (screen, _) = render(&panel, &picker, &m, w, h);
                for expected in [
                    "Acervo",
                    "Zstandard",
                    "8 KiB",
                    "3 KiB",
                    &m.get("bc-keyless"),
                ] {
                    assert!(screen.contains(expected), "{expected}\n{screen}");
                }
                assert!(!screen.contains(&m.get("bc-key-note")));
            }
        }
    }

    #[test]
    fn export_reviews_the_selected_file_even_after_the_catalog_changes() {
        let (mut panel, mut picker) = fixture();
        let id = format!("{:032x}", 1);
        panel.form = Some(Form::new(Operation::ExportArtifact {
            id: id.clone(),
            folder: String::new(),
        }));
        picker.purpose = Purpose::Copy;
        picker.compact = View::Info;
        for format in [BackupFormat::Age, BackupFormat::Zstandard] {
            if let Mode::Live(state) = &mut panel.mode {
                state.snapshot.as_mut().unwrap().operations.artifacts = vec![
                    BackupArtifact {
                        id: format!("{:032x}", 2),
                        bytes: Some(4096),
                        ..BackupArtifact::default()
                    },
                    BackupArtifact {
                        id: id.clone(),
                        format,
                        bytes: Some(2048),
                        ..BackupArtifact::default()
                    },
                ];
            }
            for language in ["pt-BR", "en"] {
                let m = Messages::new(language).unwrap();
                let (screen, _) = render(&panel, &picker, &m, 80, 18);
                assert!(screen.contains(&format.filename(&id)), "{screen}");
                assert!(
                    screen.contains("2 KiB")
                        && !screen.contains("3 KiB")
                        && !screen.contains("4 KiB")
                );
                let legacy = format == BackupFormat::Age;
                assert_eq!(screen.contains("Zstandard"), !legacy);
                assert_eq!(screen.contains(&m.get("bc-keyless")), !legacy);
                assert_eq!(screen.contains(&m.get("bc-key-note")), legacy);
                assert!(picker.ready(&panel));
            }
        }
        if let Mode::Live(state) = &mut panel.mode {
            state.age_seconds = 6;
        }
        assert!(!picker.ready(&panel));
        if let Mode::Live(state) = &mut panel.mode {
            state.age_seconds = 0;
            state
                .snapshot
                .as_mut()
                .unwrap()
                .operations
                .artifacts
                .last_mut()
                .unwrap()
                .bytes = None;
        }
        assert!(!picker.ready(&panel));
        if let Mode::Live(state) = &mut panel.mode {
            state.snapshot.as_mut().unwrap().operations.artifacts.pop();
        }
        picker.activate(Control::Submit, &mut panel, &mut Actions::default());
        assert!(panel.diagnostics.requested.is_none() && panel.form.is_some());
        let m = Messages::new("en").unwrap();
        let (screen, _) = render(&panel, &picker, &m, 80, 18);
        assert!(screen.contains(&m.get("bc-missing")));
        assert!(!screen.contains("Zstandard"));
    }

    #[test]
    fn a_copy_says_what_it_holds_and_asks_for_an_optional_password() {
        let id = format!("{:032x}", 1);
        let chosen = |format| {
            let (mut panel, mut picker) = fixture();
            panel.form = Some(Form::new(Operation::ExportArtifact {
                id: id.clone(),
                folder: String::new(),
            }));
            picker.purpose = Purpose::Copy;
            if let Mode::Live(state) = &mut panel.mode {
                state.snapshot.as_mut().unwrap().operations.artifacts = vec![BackupArtifact {
                    id: id.clone(),
                    format,
                    bytes: Some(2048),
                    ..BackupArtifact::default()
                }];
            }
            picker.activate(Control::Submit, &mut panel, &mut Actions::default());
            panel
        };
        // The older format is already closed by the key of the library.
        let old = chosen(BackupFormat::Age);
        assert!(old.form.is_none() && old.diagnostics.requested.is_some());

        for (typed, notice) in [
            (["", ""], None),
            (["fictional phrase", "fictional phrase"], None),
            (["short", "short"], Some("copy-password-short")),
            (["", "fictional phrase"], Some("copy-password-short")),
            (
                ["fictional phrase", "another phrase"],
                Some("copy-password-differs"),
            ),
        ] {
            let mut panel = chosen(BackupFormat::Zstandard);
            assert!(!Explorer::active(&panel) && panel.diagnostics.requested.is_none());
            let form = panel.form.as_mut().unwrap();
            assert_eq!(form.labels, ["copy-password", "copy-password-again"]);
            form.values = typed.map(str::to_owned).to_vec();
            for language in ["pt-BR", "en"] {
                let m = Messages::new(language).unwrap();
                let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
                terminal
                    .draw(|frame| crate::view::draw(frame, &panel, &m, true))
                    .unwrap();
                let screen = terminal.backend().to_string();
                let effect = m.get("bc-copy-protect");
                let effect = effect.split_once(" — ").unwrap().1.to_owned();
                for text in [
                    effect,
                    m.get("copy-password-help"),
                    m.get("copy-password-lost"),
                ] {
                    assert!(screen.contains(&text), "{text}\n{screen}");
                }
                assert!(
                    !screen.contains("phrase") && !screen.contains("short"),
                    "{screen}"
                );
            }
            panel.submit_form();
            assert_eq!(panel.form.as_ref().and_then(|form| form.notice), notice);
            let sent = panel.diagnostics.requested.is_some();
            assert_eq!(sent, notice.is_none());
            assert!(!format!("{:?}", panel.diagnostics.requested).contains("phrase"));
            if sent {
                assert!(matches!(
                    &panel.diagnostics.requested,
                    Some(crate::ObservationRequest::Operate(Operation::ExportCopy {
                        id: sent, password, ..
                    })) if *sent == id && password.as_str() == typed[0]
                ));
            }
        }
    }

    fn send(panel: &mut Panel, picker: &mut Explorer, event: &Event) {
        picker.input(event, &mut Scene::default(), panel, &mut Actions::default());
    }

    #[test]
    fn an_unconfirmed_path_cannot_create_a_child_in_the_previous_folder() {
        let (mut panel, mut picker) = fixture();
        let m = Messages::new("en").unwrap();
        picker.activate(Control::Path, &mut panel, &mut Actions::default());
        picker.edit_text("Elsewhere");
        for w in [80, 112, 160] {
            let (screen, mut scene) = render(&panel, &picker, &m, w, 18);
            assert_eq!(click(&mut scene, &screen, &m.get("mb-new")), None);
            assert!(!screen.contains("Ficção"));
        }
        picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
        assert!(picker.edit == Some(Edit::Path));
        assert!(!picker.ready(&panel));
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Esc.into()));
        assert_eq!(picker.path, "Acervo");
        assert!(picker.ready(&panel));
        picker.read_error = Some("folder-error");
        picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
        assert!(picker.edit.is_none());
    }

    #[test]
    fn a_quoted_absolute_folder_replaces_the_path_and_preserves_unicode() {
        let (mut panel, mut picker) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("Cópias de março 東京");
        picker.activate(Control::Path, &mut panel, &mut Actions::default());
        picker.edit_text("previous draft");
        send(
            &mut panel,
            &mut picker,
            &Event::Paste(format!("\"{}\"", folder.display())),
        );
        assert_eq!(Path::new(&picker.path), folder);
        assert!(!picker.ready(&panel));
        assert!(picker.request.is_none());
    }

    #[test]
    fn rejected_pastes_cannot_apply_a_stale_path_or_create_a_stale_name() {
        for edit in [Control::Path, Control::FolderName] {
            for value in [String::new(), "one\ntwo".to_owned(), "é".repeat(513)] {
                let (mut panel, mut picker) = fixture();
                picker.activate(edit, &mut panel, &mut Actions::default());
                picker.edit_text("previous draft");
                send(&mut panel, &mut picker, &Event::Paste(value));
                send(&mut panel, &mut picker, &Event::Key(KeyCode::Enter.into()));
                assert!(picker.request.is_none() && !picker.ready(&panel));
                let m = Messages::new("en").unwrap();
                let (screen, _) = render(&panel, &picker, &m, 80, 18);
                assert!(
                    !screen.contains("previous draft") && screen.contains("512"),
                    "{screen}"
                );
                if edit == Control::Path {
                    assert!(!screen.contains("managed"));
                }
                send(&mut panel, &mut picker, &Event::Paste("corrected".into()));
                assert!(picker.notice.is_none());
            }
        }
    }

    #[test]
    fn new_folder_edit_keeps_the_parent_visible_and_preserves_the_name_on_click() {
        let (mut panel, mut picker) = fixture();
        picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
        picker.edit_text("Draft");
        picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
        for lang in ["en", "pt-BR"] {
            let m = Messages::new(lang).unwrap();
            let (screen, _) = render(&panel, &picker, &m, 80, 18);
            assert!(
                screen.contains("Acervo") && screen.contains("Draft"),
                "{screen}"
            );
        }
    }

    #[test]
    fn a_terminal_sending_individual_keys_can_open_a_quoted_path_and_create_inside_it() {
        let (mut panel, mut picker) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("Cópias de março");
        std::fs::create_dir(&target).unwrap();
        let mut actions = Actions::default();
        picker.activate(Control::Path, &mut panel, &mut actions);
        for c in format!("\"{}\"", target.display()).chars() {
            send(
                &mut panel,
                &mut picker,
                &Event::Key(KeyCode::Char(c).into()),
            );
        }
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Enter.into()));
        let folder = picker.request.take().unwrap().recv().unwrap().unwrap();
        assert_eq!(folder.folder, target);
        picker.finish_read(Ok(folder));
        picker.activate(Control::FolderName, &mut panel, &mut actions);
        picker.edit_text("Revisão");
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Enter.into()));
        let created = picker.request.take().unwrap().recv().unwrap().unwrap();
        assert_eq!(created.folder, target.join("Revisão"));
        assert!(created.folder.is_dir() && panel.diagnostics.requested.is_none());
    }

    #[test]
    fn excess_keystrokes_cannot_turn_the_suffix_into_a_new_folder() {
        let (mut panel, mut picker) = fixture();
        picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
        picker.edit_text(&"é".repeat(512));
        for c in "xyz".chars() {
            send(
                &mut panel,
                &mut picker,
                &Event::Key(KeyCode::Char(c).into()),
            );
        }
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Enter.into()));
        assert!(picker.request.is_none());
        assert_eq!(picker.name, "é".repeat(512));
        send(
            &mut panel,
            &mut picker,
            &Event::Key(KeyCode::Backspace.into()),
        );
        assert_eq!(picker.name, "é".repeat(511));
        assert!(picker.notice.is_none());
        send(&mut panel, &mut picker, &Event::Paste("Revisão".into()));
        assert_eq!(picker.name, "Revisão");
    }

    #[test]
    fn switching_compact_views_cannot_hide_an_active_folder_editor() {
        let (mut panel, mut picker) = fixture();
        let m = Messages::new("en").unwrap();
        picker.compact = View::Places;
        picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
        picker.edit_text("New archive");
        let (screen, mut scene) = render(&panel, &picker, &m, 80, 18);
        assert!(screen.contains("New archive"), "{screen}");
        for button in ["mb-places", "mb-format"] {
            assert_eq!(click(&mut scene, &screen, &m.get(button)), None);
        }
        assert!(!picker.ready(&panel));
    }

    fn long_names(count: usize) -> Vec<Entry> {
        (0..count)
            .map(|n| Entry {
                name: format!(
                    "Biblioteca Lote-{n:02} {}.elzevir.zst",
                    "cópias-".repeat(10)
                )
                .into(),
                directory: false,
                size: 1,
                date: None,
            })
            .collect()
    }

    #[test]
    fn names_that_shorten_alike_stay_distinct_and_click_as_one_entry() {
        let (panel, mut picker) = fixture();
        picker.listing.as_mut().unwrap().entries = long_names(2);
        let m = Messages::new("pt-BR").unwrap();
        for (w, h) in [(80, 24), (120, 36)] {
            let (screen, mut scene) = render(&panel, &picker, &m, w, h);
            assert_eq!(
                click(&mut scene, &screen, "Lote-00"),
                Some(file(Control::Entry(0))),
                "{screen}"
            );
            let (y, _) = screen
                .lines()
                .enumerate()
                .find(|(_, line)| line.contains("Lote-01"))
                .unwrap();
            // The second line of a long name belongs to the same entry.
            let below = Position::new(
                if w >= 110 { 30 } else { 10 },
                u16::try_from(y).unwrap() + 1,
            );
            scene.press(below);
            assert_eq!(
                scene.release(below),
                Some(file(Control::Entry(1))),
                "{screen}"
            );
        }
    }

    #[test]
    fn the_keys_move_the_selection_and_keep_it_in_view() {
        let (mut panel, mut picker) = fixture();
        let m = Messages::new("pt-BR").unwrap();
        let folder: PathBuf = std::env::temp_dir();
        picker.purpose = Purpose::Archive;
        picker.path = folder.to_str().unwrap().into();
        let listing = picker.listing.as_mut().unwrap();
        listing.folder.clone_from(&folder);
        listing.entries = long_names(20);
        for n in 0..20 {
            send(&mut panel, &mut picker, &Event::Key(KeyCode::Down.into()));
            let (screen, _) = render(&panel, &picker, &m, 80, 18);
            assert!(screen.contains(&format!("Lote-{n:02}")), "{screen}");
        }
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Up.into()));
        assert_eq!(picker.selected, Some(18));
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Home.into()));
        let (screen, _) = render(&panel, &picker, &m, 80, 18);
        assert_eq!(picker.selected, Some(0));
        assert!(screen.contains("Lote-00"), "{screen}");
        // A letter goes to the next name that starts with it, and round again.
        send(
            &mut panel,
            &mut picker,
            &Event::Key(KeyCode::Char('b').into()),
        );
        assert_eq!(picker.selected, Some(1));
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Enter.into()));
        let chosen = folder.join(&picker.listing.as_ref().unwrap().entries[1].name);
        assert_eq!(
            picker.take_outcome(),
            chosen.to_str().map(|path| Outcome::Chosen(path.to_owned()))
        );
    }

    #[test]
    fn a_path_being_edited_discards_the_listing_as_a_choice() {
        let (mut panel, mut picker) = fixture();
        picker.purpose = Purpose::Folder;
        assert!(picker.ready(&panel));
        send(&mut panel, &mut picker, &Event::Paste("/edited".into()));
        assert_eq!(picker.path, "/edited");
        assert!(!picker.ready(&panel));
        picker.activate(Control::Submit, &mut panel, &mut Actions::default());
        assert_eq!(picker.take_outcome(), None);
        send(&mut panel, &mut picker, &Event::Key(KeyCode::Esc.into()));
        assert_eq!(picker.take_outcome(), None);
        assert_eq!(picker.path, "Acervo");
    }
}
