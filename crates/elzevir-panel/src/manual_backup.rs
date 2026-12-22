// SPDX-License-Identifier: GPL-3.0-or-later
//! Operator-host destination picker for creating and exporting backups.
use crate::{
    BackupArtifact, BackupFormat, Messages, Mode, Operation, Panel, Section,
    access_actions::Actions,
    backup_center::{Controls, block, bytes, columns, inner, line, row},
    dashboard::text,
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

fn read_folder(path: &Path, managed: &Path, child: Option<&str>) -> ReadResult {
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
        Ok(files) => {
            for (i, item) in files.take(513).enumerate() {
                let entry = item.map_err(|_| "folder-error")?;
                if i == 512 {
                    limited = true;
                    break;
                }
                let kind = entry.file_type().map_err(|_| "folder-error")?;
                if !(kind.is_dir() || kind.is_file()) {
                    continue;
                }
                let meta = entry.metadata().map_err(|_| "folder-error")?;
                entries.push(Entry {
                    name: entry.file_name(),
                    directory: kind.is_dir(),
                    size: meta.len(),
                    date: meta
                        .modified()
                        .ok()
                        .and_then(|t| jiff::Timestamp::try_from(t).ok())
                        .map(|t| t.strftime("%F %R UTC").to_string()),
                });
            }
        }
        Err(e)
            if folder == managed && e.kind() == std::io::ErrorKind::NotFound && child.is_none() => {
        }
        Err(_) => return Err("folder-error"),
    }
    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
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
    })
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
enum CompactView {
    Files,
    Places,
    Info,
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

pub(crate) struct Manual {
    managed: PathBuf,
    places: Vec<(&'static str, PathBuf)>,
    history: Vec<PathBuf>,
    listing: Option<Listing>,
    request: Option<Receiver<ReadResult>>,
    back_after_read: bool,
    path: String,
    name: String,
    edit: Option<Edit>,
    typing: Typing,
    selected: Option<usize>,
    offset: usize,
    notice: Option<&'static str>,
    read_error: Option<&'static str>,
    compact: CompactView,
    remote: bool,
}
impl Manual {
    pub(crate) fn active(panel: &Panel) -> bool {
        panel.section == Section::Backup
            && panel.form.as_ref().is_some_and(|f| {
                matches!(
                    f.operation,
                    Operation::BackupNow { .. } | Operation::ExportArtifact { .. }
                )
            })
    }
    pub(crate) fn start(panel: &Panel) -> Option<Self> {
        let Mode::Live(state) = &panel.mode else {
            return None;
        };
        let managed = state.snapshot.as_ref()?.operations.backup_folder.clone()?;
        let mut places = vec![("mb-managed", managed.clone())];
        if let Some(home) = std::env::home_dir() {
            places.push(("mb-home", home.clone()));
            places.push(("mb-docs", home.join("Documents")));
            places.push(("mb-downloads", home.join("Downloads")));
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
        for path in ["/media", "/mnt"] {
            if Path::new(path).is_dir() {
                places.push(("mb-drive", path.into()));
            }
        }
        let mut picker = Self {
            managed: managed.clone(),
            places,
            history: Vec::new(),
            listing: None,
            request: None,
            back_after_read: false,
            path: String::new(),
            name: String::new(),
            edit: None,
            typing: Typing::Append,
            selected: None,
            offset: 0,
            notice: None,
            read_error: None,
            compact: CompactView::Files,
            remote: ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"]
                .iter()
                .any(|k| std::env::var_os(k).is_some()),
        };
        picker.load(managed, None, false);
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
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        std::thread::spawn(move || {
            let answer = read_folder(&path, &managed, child.as_deref());
            drop(tx.send(answer));
        });
    }
    pub(crate) fn poll(&mut self) {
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
            self.listing = Some(next);
            self.selected = None;
            self.offset = 0;
            self.name.clear();
            self.compact = CompactView::Files;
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

    fn ready(&self, panel: &Panel) -> bool {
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
            panel.form = None;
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
                self.compact = CompactView::Files;
                self.edit = Some(Edit::Path);
                if self.typing != Typing::Overflow {
                    self.typing = Typing::Replace;
                }
            }
            Control::FolderName => {
                if self.destination().is_none() {
                    return;
                }
                self.compact = CompactView::Files;
                self.edit = Some(Edit::Name);
                self.name.clear();
                self.typing = Typing::Append;
            }
            Control::Info => {
                self.compact = if self.compact == CompactView::Info {
                    CompactView::Files
                } else {
                    CompactView::Info
                }
            }
            Control::Places => {
                self.compact = if self.compact == CompactView::Places {
                    CompactView::Files
                } else {
                    CompactView::Places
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
            Control::Entry(i) => {
                if let Some(entry) = self.listing.as_ref().and_then(|l| l.entries.get(i)) {
                    if entry.directory {
                        self.load(here.join(&entry.name), None, false);
                    } else {
                        self.selected = Some(i);
                    }
                }
            }
            Control::Open => self.notice = Some(actions.open(Some(here.as_os_str()))),
            Control::Scope | Control::Profile => {
                if let Some(f) = &mut panel.form {
                    let (idx, choices): (usize, &[&str]) = if cmd == Control::Scope {
                        (0, &["full", "database"])
                    } else {
                        (1, &["fast", "balanced", "compact"])
                    };
                    if let Some(value) = f.values.get_mut(idx) {
                        let i = choices.iter().position(|x| *x == value).unwrap_or(0);
                        if let Some(next) = choices.get(i + 1).or(choices.first()) {
                            (*next).clone_into(value);
                        }
                    }
                }
            }
            Control::Submit if self.ready(panel) => {
                if let Some(f) = &mut panel.form
                    && let Some(v) = f.values.last_mut()
                {
                    if here == self.managed {
                        v.clear();
                    } else {
                        self.path.clone_into(v);
                    }
                    panel.submit_form();
                }
            }
            Control::Submit | Control::Cancel | Control::Scroll(_) => {}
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
            Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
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
                    scene.focus_next(k.code == KeyCode::Tab);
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
                KeyCode::Char(c) => {
                    self.edit_text(&c.to_string());
                    None
                }
                KeyCode::Up | KeyCode::Down => {
                    Some(Action::File(Control::Scroll(k.code == KeyCode::Down)))
                }
                _ => None,
            },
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
                self.offset = self.offset.min(usize::from(scene.scroll_limit));
                self.offset = if down {
                    self.offset
                        .saturating_add(1)
                        .min(usize::from(scene.scroll_limit))
                } else {
                    self.offset.saturating_sub(1)
                };
            } else {
                self.activate(c, panel, actions);
            }
        }
    }
}

fn file(cmd: Control) -> Action {
    Action::File(cmd)
}
impl Manual {
    pub(crate) fn draw(&self, f: &mut Frame, panel: &Panel, m: &Messages, scene: &mut Scene) {
        scene.clear();
        let r = inner(f.area());
        ui::fill(f, f.area(), theme::muted());
        let wide = r.width >= 110;
        let large = wide && r.height >= 36;
        let review = archive(panel);
        let title = if matches!(review, Archive::New) {
            "mb-title"
        } else {
            "bc-copy-selected"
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
            m.get(if self.remote { "mb-ssh" } else { "mb-local" }),
            theme::MUTED,
            false,
        );
        let tail = if large { 8 } else { 5 };
        let work = row(r, 4, r.height.saturating_sub(4 + tail));
        let mut ui = Controls { f, scene, m };
        if wide {
            let [places, list, context] = Layout::horizontal([
                Constraint::Percentage(17),
                Constraint::Percentage(53),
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
            ui.buttons(
                local,
                &[
                    (
                        "mb-places",
                        file(Control::Places),
                        Variant::Secondary,
                        self.edit.is_none(),
                    ),
                    (
                        "mb-format",
                        file(Control::Info),
                        Variant::Secondary,
                        self.edit.is_none(),
                    ),
                ],
            );
            match self.compact {
                CompactView::Info => self.context(&mut ui, list, panel, review),
                CompactView::Places => self.places(&mut ui, list),
                CompactView::Files => self.directory(&mut ui, list),
            }
        }
        self.footer(&mut ui, row(r, r.height - tail, tail), panel, review, large);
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
        let export = !matches!(review, Archive::New);
        let state = panel.form.as_ref();
        if !export {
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
                    if export { "bc-copy-out" } else { "desk-create" },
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
        let detail = match review {
            Archive::New => self
                .selected
                .and_then(|i| self.listing.as_ref()?.entries.get(i))
                .map_or_else(
                    || m.get("mb-file-name"),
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
        } else if bottom.width < 110
            && self.compact != CompactView::Files
            && self.destination().is_some()
        {
            line(
                ui.f,
                row(bottom, 2, 1),
                crate::restore_paths::label(&self.path, bottom.width),
                theme::TEXT,
                true,
            );
        }
    }
    fn places(&self, ui: &mut Controls<'_, '_>, r: Rect) {
        block(ui.f, r, ui.m.get("mb-places"));
        let t = inner(r);
        for (i, ((key, path), y)) in self.places.iter().zip(1u16..r.height).enumerate() {
            let title = if *key == "mb-drive" {
                text(&path.to_string_lossy())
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
    }
    fn context(&self, ui: &mut Controls<'_, '_>, r: Rect, panel: &Panel, review: Archive<'_>) {
        let m = ui.m;
        block(ui.f, r, m.get("mb-format"));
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
        if matches!(review, Archive::New) {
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
                (
                    "mb-new",
                    file(Control::FolderName),
                    Variant::Secondary,
                    self.destination().is_some(),
                ),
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
                    Paragraph::new(m.get("mb-check-path"))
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
        let page = usize::from(at.saturating_sub(first));
        ui.scene.scroll_limit =
            u16::try_from(entries.len().saturating_sub(page)).unwrap_or(u16::MAX);
        let start = self.offset.min(usize::from(ui.scene.scroll_limit));
        if entries.is_empty() && page > 0 {
            line(
                ui.f,
                row(t, first, 1),
                m.get(if ready {
                    "mb-no-files"
                } else {
                    "folder-loading"
                }),
                theme::MUTED,
                false,
            );
        }
        for (y, (i, e)) in (first..at).zip(entries.iter().enumerate().skip(start)) {
            let slot = row(t, y, 1);
            let cols = columns.areas::<3>(slot);
            let hot = ready && ui.scene.add(slot, file(Control::Entry(i)));
            if hot || ui.scene.focus() == Some(file(Control::Entry(i))) || self.selected == Some(i)
            {
                ui::fill(ui.f, slot, ui.scene.highlighted_row());
            }
            line(
                ui.f,
                cols[0],
                format!(
                    "{} {}",
                    if e.directory { ">" } else { " " },
                    text(&e.name.to_string_lossy())
                ),
                if e.directory {
                    theme::ACCENT
                } else {
                    theme::TEXT
                },
                e.directory,
            );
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
                    start + page < entries.len(),
                ),
            ],
        );
        if page < entries.len() && t.height > 9 {
            Self::scrollbar(ui, row(r, first, at - first), page, start, entries.len());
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

    #[test]
    fn explorer_creates_only_an_explicit_child_and_reads_existing_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let managed = tmp.path().join("backups");
        assert!(read_folder(&managed, &managed, None).is_ok());
        assert!(!managed.exists());
        for name in [
            "..",
            ".",
            "../external",
            "one/two",
            "C:another",
            "line\nbreak",
        ] {
            assert!(read_folder(tmp.path(), &managed, Some(name)).is_err());
        }
        let folder = read_folder(tmp.path(), &managed, Some("Revisão")).unwrap();
        assert_eq!(folder.folder, tmp.path().join("Revisão"));
        assert!(read_folder(tmp.path(), &managed, Some("Revisão")).is_err());
        assert!(read_folder(&tmp.path().join("missing"), &managed, None).is_err());
    }
}

#[cfg(test)]
mod destination_tests {
    use super::*;
    use crate::{BackupArtifact, BackupFormat, Form, Institution, Snapshot};
    use ratatui::{Terminal, backend::TestBackend, layout::Position, text::Line};

    fn fixture() -> (Panel, Manual) {
        let mut panel = Panel::live(Institution::default());
        panel.section = Section::Backup;
        panel.form = Some(Form::new(crate::backup_operation('n')));
        if let Mode::Live(state) = &mut panel.mode {
            let mut sample = Snapshot::default();
            sample.storage.database_bytes = Some(1024);
            state.snapshot = Some(sample);
        }
        let picker = Manual {
            managed: "managed".into(),
            places: vec![],
            history: vec![],
            listing: Some(Listing {
                folder: "Acervo".into(),
                free: Some(8192),
                limited: false,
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
            offset: 0,
            notice: None,
            read_error: None,
            compact: CompactView::Files,
            remote: true,
        };
        (panel, picker)
    }

    fn render(panel: &Panel, picker: &Manual, m: &Messages, w: u16, h: u16) -> (String, Scene) {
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
        picker.compact = CompactView::Info;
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
        picker.compact = CompactView::Info;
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

    fn send(panel: &mut Panel, picker: &mut Manual, event: &Event) {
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
        picker.compact = CompactView::Places;
        picker.activate(Control::FolderName, &mut panel, &mut Actions::default());
        picker.edit_text("New archive");
        let (screen, mut scene) = render(&panel, &picker, &m, 80, 18);
        assert!(screen.contains("New archive"), "{screen}");
        for button in ["mb-places", "mb-format"] {
            assert_eq!(click(&mut scene, &screen, &m.get(button)), None);
        }
        assert!(!picker.ready(&panel));
    }
}
