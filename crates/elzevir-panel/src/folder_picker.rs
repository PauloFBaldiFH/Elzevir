// SPDX-License-Identifier: GPL-3.0-or-later
//! Operator-side directory browsing. Directory enumeration runs outside the input loop.
use crate::{Messages, dashboard::text};
use ratatui::{Frame, crossterm::event::KeyCode, widgets::Clear};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Directory,
    Recovery(Review),
    Archive,
    Key,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Review {
    Draft,
    Listed,
    Overflow,
}
struct EntryLabel {
    shown: String,
    height: u16,
}

impl EntryLabel {
    fn expanded(name: &str, width: u16) -> Self {
        use ratatui::{style::Style, text::Span};
        let width = usize::from(width);
        let mut shown = String::new();
        let mut height = 1;
        let mut used = 0;
        let span = Span::raw(text(name));
        let symbols: Vec<_> = span
            .styled_graphemes(Style::default())
            .map(|g| (g.symbol, Span::raw(g.symbol).width()))
            .collect();
        for word in symbols.split_inclusive(|&(symbol, _)| symbol == " ") {
            // Limit unused space so even a long unbroken name fits a compact list.
            let word_width: usize = word.iter().map(|(_, cells)| cells).sum();
            let wrap_word = used >= width - width / 5 && used + word_width > width;
            for (i, &(symbol, cells)) in word.iter().enumerate() {
                if used > 0 && ((i == 0 && wrap_word) || used + cells > width) {
                    shown.push_str("\n    ");
                    height += 1;
                    used = 0;
                }
                shown.push_str(symbol);
                used += cells;
            }
        }
        Self { shown, height }
    }
}

/// Compare the entire listing, including entries that have scrolled out of view.
/// Marker space is fixed so moving the selection cannot change the line breaks.
fn entry_labels(entries: &[String], width: u16) -> Vec<EntryLabel> {
    let mut counts = std::collections::BTreeMap::new();
    let labels: Vec<_> = entries
        .iter()
        .map(|name| crate::restore_paths::label(name, width))
        .collect();
    for label in &labels {
        *counts.entry(label).or_insert(0) += 1;
    }
    entries
        .iter()
        .zip(&labels)
        .map(|(name, label)| {
            if counts.get(label).is_some_and(|&count| count > 1) {
                EntryLabel::expanded(name, width)
            } else {
                EntryLabel {
                    shown: label.clone(),
                    height: 1,
                }
            }
        })
        .collect()
}

pub(super) struct Picker {
    path: String,
    managed: PathBuf,
    kind: Kind,
    owned: Vec<String>,
    catalog: bool,
    /// A new installation has no backup folder and no cloud connection to offer.
    library: bool,
    all: bool,
    entries: Vec<String>,
    labels: Vec<EntryLabel>,
    label_width: u16,
    pending: Option<Receiver<std::io::Result<Vec<String>>>>,
    selected: usize,
    focus: usize,
    notice: &'static str,
}

impl Picker {
    pub(super) fn new(managed: PathBuf) -> Self {
        Self::start(managed, Kind::Directory, Vec::new(), None)
    }

    pub(super) fn recovery(managed: PathBuf, draft: &str) -> Self {
        let initial =
            (!draft.is_empty()).then(|| PathBuf::from(crate::restore_paths::clipboard_path(draft)));
        Self::start(managed, Kind::Recovery(Review::Draft), Vec::new(), initial)
    }

    /// The same picker where no library exists yet.
    pub(super) fn before_library(mut self) -> Self {
        self.library = false;
        self
    }

    fn recovering(&self) -> bool {
        matches!(self.kind, Kind::Recovery(_))
    }

    fn picks_files(&self) -> bool {
        matches!(self.kind, Kind::Archive | Kind::Key)
    }

    fn can_open(&self) -> bool {
        self.pending.is_none()
            && (!self.recovering() || !self.path.is_empty())
            && self.kind != Kind::Recovery(Review::Overflow)
    }

    fn can_use(&self) -> bool {
        !self.recovering() || self.kind == Kind::Recovery(Review::Listed)
    }

    pub(super) fn files(
        managed: PathBuf,
        archive: bool,
        ids: &[String],
        selected_file: Option<&str>,
    ) -> Self {
        Self::start(
            managed,
            if archive { Kind::Archive } else { Kind::Key },
            ids.iter()
                .rev()
                .flat_map(|id| {
                    [
                        crate::BackupFormat::Zstandard.filename(id),
                        crate::BackupFormat::Age.filename(id),
                    ]
                })
                .collect(),
            selected_file
                .map(std::path::Path::new)
                .filter(|path| path.is_absolute())
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_owned),
        )
    }
    fn start(managed: PathBuf, kind: Kind, owned: Vec<String>, initial: Option<PathBuf>) -> Self {
        let mut picker = Self {
            path: String::new(),
            managed: managed.clone(),
            kind,
            catalog: kind == Kind::Archive && !owned.is_empty() && initial.is_none(),
            library: true,
            owned,
            all: false,
            entries: Vec::new(),
            labels: Vec::new(),
            label_width: 0,
            pending: None,
            selected: 0,
            focus: 0,
            notice: "",
        };
        if let Some(initial) = initial {
            picker.open(initial);
        } else if kind == Kind::Key {
            picker.open(managed.parent().unwrap_or(&managed).to_owned());
        } else {
            picker.open(managed);
        }
        picker
    }

    fn open(&mut self, path: PathBuf) {
        if self.recovering() {
            self.edit_recovery_path();
            if !path.to_str().is_some_and(crate::restore_paths::single) {
                self.path.clear();
                self.notice = "restore-single";
                return;
            }
            if !path.is_absolute() {
                self.path = path.to_string_lossy().into_owned();
                self.notice = "folder-error";
                return;
            }
        }
        let Some(value) = path.to_str() else {
            self.notice = "folder-error";
            return;
        };
        value.clone_into(&mut self.path);
        self.entries.clear();
        self.selected = 0;
        self.focus = 0;
        self.notice = "folder-loading";
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let files = self.picks_files();
        let allow_all = self.all || self.kind != Kind::Archive;
        let catalog = self.catalog;
        let owned = catalog.then(|| self.owned.clone());
        std::thread::spawn(move || {
            let result = (|| {
                if let Some(names) = owned {
                    return Ok(names
                        .into_iter()
                        .filter(|name| {
                            std::fs::symlink_metadata(path.join(name)).is_ok_and(|m| m.is_file())
                        })
                        .collect());
                }
                let mut names = Vec::new();
                for entry in std::fs::read_dir(path)?.take(4096) {
                    let entry = entry?;
                    let kind = entry.file_type()?;
                    if let Ok(mut name) = entry.file_name().into_string() {
                        if kind.is_dir() {
                            if files {
                                name.push('/');
                            }
                            names.push(name);
                        } else if files
                            && kind.is_file()
                            && (allow_all
                                || [".age", ".zst"]
                                    .iter()
                                    .any(|suffix| name.to_ascii_lowercase().ends_with(suffix)))
                        {
                            names.push(name);
                        }
                    }
                }
                names.sort();
                Ok(names)
            })();
            drop(tx.send(result));
        });
    }

    pub(super) fn poll(&mut self) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(entries)) => {
                    if self.recovering() {
                        self.kind = Kind::Recovery(Review::Listed);
                    }
                    self.entries = entries;
                    self.labels.clear();
                    self.notice = "";
                }
                Err(mpsc::TryRecvError::Empty) => return,
                _ if self.recovering() => {
                    self.notice = "storage-folder-unavailable";
                    self.focus = 1;
                }
                _ => self.notice = "folder-error",
            }
            self.pending = None;
        }
    }

    fn edit_recovery_path(&mut self) {
        // Drop the receiver too. A late reply must never approve a different path.
        self.pending = None;
        self.entries.clear();
        self.selected = 0;
        self.focus = 1;
        self.kind = Kind::Recovery(Review::Draft);
        self.notice = "storage-open-folder";
    }

    pub(super) fn paste(&mut self, value: &str) {
        if self.focus != 1 {
            return;
        }
        if self.recovering() {
            self.edit_recovery_path();
            let path = crate::restore_paths::clipboard_path(value);
            if crate::restore_paths::single(path) {
                path.clone_into(&mut self.path);
            } else {
                self.path.clear();
                self.notice = "restore-single";
            }
        } else if !value.chars().any(char::is_control) && value.len() <= 4096 {
            crate::restore_paths::clipboard_path(value).clone_into(&mut self.path);
            self.entries.clear();
            self.pending = None;
            self.catalog = false;
        }
    }

    fn recovery_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Backspace => {
                self.edit_recovery_path();
                self.path.pop();
            }
            KeyCode::Char(c)
                if !c.is_control() && self.kind != Kind::Recovery(Review::Overflow) =>
            {
                self.edit_recovery_path();
                let limit = if self.path.starts_with('"') { 514 } else { 512 };
                if self.path.chars().count() < limit {
                    self.path.push(c);
                } else {
                    self.kind = Kind::Recovery(Review::Overflow);
                    self.notice = "restore-single";
                }
            }
            KeyCode::Enter | KeyCode::Right if self.can_open() => {
                let path = crate::restore_paths::clipboard_path(&self.path);
                self.open(PathBuf::from(path));
            }
            _ => {}
        }
    }

    pub(super) fn key(&mut self, key: KeyCode) -> Option<String> {
        match key {
            KeyCode::Tab => self.focus = (self.focus + 1) % 3,
            KeyCode::BackTab => self.focus = (self.focus + 2) % 3,
            KeyCode::F(3) if self.pending.is_none() => {
                if let Some(home) = std::env::home_dir() {
                    self.catalog = false;
                    self.open(home);
                }
            }
            KeyCode::F(4) if self.pending.is_none() => {
                self.catalog = self.kind == Kind::Archive && !self.owned.is_empty();
                self.open(self.managed.clone());
            }
            KeyCode::F(5) if self.kind == Kind::Archive && self.pending.is_none() => {
                self.all = !self.all;
                self.catalog = false;
                self.open(PathBuf::from(&self.path));
            }
            KeyCode::Down if self.focus == 0 => {
                self.selected = (self.selected + 1).min(self.entries.len().saturating_sub(1));
            }
            KeyCode::Up if self.focus == 0 => self.selected = self.selected.saturating_sub(1),
            KeyCode::Enter if self.focus == 0 => {
                if let Some(name) = self.entries.get(self.selected) {
                    let path = PathBuf::from(&self.path).join(name);
                    if self.picks_files() && !name.ends_with('/') {
                        return path.to_str().map(str::to_owned);
                    }
                    self.open(path);
                }
            }
            KeyCode::Backspace if self.focus == 0 && self.pending.is_none() => {
                if let Some(parent) = std::path::Path::new(&self.path).parent() {
                    self.catalog = false;
                    self.open(parent.to_owned());
                }
            }
            _ if self.focus == 1 && self.recovering() => self.recovery_input(key),
            KeyCode::Char(c) if self.focus == 1 && !c.is_control() && self.path.len() < 4096 => {
                self.entries.clear();
                self.pending = None;
                self.catalog = false;
                self.path.push(c);
                self.notice = "";
            }
            KeyCode::Backspace if self.focus == 1 => {
                self.entries.clear();
                self.pending = None;
                self.catalog = false;
                self.path.pop();
                self.notice = "";
            }
            KeyCode::Enter | KeyCode::Right if self.focus == 1 && self.pending.is_none() => {
                self.catalog = false;
                self.open(PathBuf::from(&self.path));
            }
            KeyCode::Enter if self.focus == 2 && self.can_use() => {
                let path = PathBuf::from(&self.path);
                if path.is_absolute() {
                    // Only exports allow a missing folder at confirmation.
                    return Some(self.path.clone());
                }
                self.notice = "folder-error";
            }
            _ => {}
        }
        None
    }

    pub(super) fn activate(&mut self, action: crate::ui::Action) -> Option<KeyCode> {
        use crate::ui::Action;
        match action {
            Action::PickerEntry(i) if self.entries.get(i).is_some() => {
                self.selected = i;
                self.focus = 0;
                Some(KeyCode::Enter)
            }
            Action::Field(1) => {
                self.focus = 1;
                None
            }
            Action::Field(2) if self.can_use() => {
                self.focus = 2;
                Some(KeyCode::Enter)
            }
            Action::Key(k) => {
                if matches!(k, KeyCode::Backspace | KeyCode::Up | KeyCode::Down) {
                    self.focus = 0;
                }
                if k == KeyCode::Right {
                    self.focus = 1;
                }
                Some(k)
            }
            _ => None,
        }
    }

    fn places(&self, ui: &mut crate::backup_center::Controls<'_, '_>, area: ratatui::layout::Rect) {
        use crate::ui::{Action, Variant};
        let key = |k| Action::Key(k);
        let mut places = vec![
            (
                "restore-up",
                key(KeyCode::Backspace),
                Variant::Secondary,
                true,
            ),
            ("restore-home", key(KeyCode::F(3)), Variant::Secondary, true),
        ];
        if self.library {
            places.push((
                "restore-library",
                key(KeyCode::F(4)),
                Variant::Secondary,
                true,
            ));
        }
        if self.library && self.kind == Kind::Archive {
            places.push((
                "restore-cloud",
                key(KeyCode::F(6)),
                Variant::Secondary,
                true,
            ));
        }
        ui.buttons(area, &places);
    }
    fn path_bar(
        &self,
        ui: &mut crate::backup_center::Controls<'_, '_>,
        area: ratatui::layout::Rect,
    ) {
        use crate::ui::{Action, Variant, theme};
        let [path, go] = ratatui::layout::Layout::horizontal([
            ratatui::layout::Constraint::Fill(1),
            ratatui::layout::Constraint::Length(12),
        ])
        .spacing(1)
        .areas(area);
        ui.buttons(
            go,
            &[(
                "mb-go",
                Action::Key(KeyCode::Right),
                Variant::Secondary,
                self.can_open(),
            )],
        );
        ui.scene.add(path, Action::Field(1));
        let prefix = if self.focus == 1 { "> " } else { " " };
        let width = path
            .width
            .saturating_sub(if self.focus == 1 { 2 } else { 1 });
        let shown = crate::restore_paths::label(&self.path, width);
        ui.f.render_widget(
            ratatui::widgets::Paragraph::new(format!("{prefix}{shown}"))
                .style(ratatui::style::Style::new().fg(theme::TEXT)),
            path,
        );
    }
    fn details(
        &self,
        ui: &mut crate::backup_center::Controls<'_, '_>,
        area: ratatui::layout::Rect,
    ) {
        use crate::backup_center::{block, inner, row};
        use ratatui::{
            text::Line,
            widgets::{Paragraph, Wrap},
        };
        block(ui.f, area, ui.m.get("restore-details"));
        let mut lines = vec![
            Line::from(
                self.entries
                    .get(self.selected)
                    .map_or_else(|| ui.m.get("restore-select"), |s| text(s)),
            ),
            Line::default(),
        ];
        let help = if self.recovering() {
            "storage-recovery-help"
        } else if self.kind == Kind::Key {
            "restore-key-detail"
        } else if self.kind == Kind::Directory {
            "folder-use"
        } else {
            "restore-archive-detail"
        };
        lines.push(Line::from(ui.m.get(help)));
        ui.f.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: false }),
            row(inner(area), 1, area.height.saturating_sub(1)),
        );
    }

    fn rows(
        &mut self,
        ui: &mut crate::backup_center::Controls<'_, '_>,
        area: ratatui::layout::Rect,
    ) {
        use crate::backup_center::row;
        use crate::ui::{Action, Button, Variant};
        let r = if area.width >= 108 {
            let [files, details] = ratatui::layout::Layout::horizontal([
                ratatui::layout::Constraint::Percentage(63),
                ratatui::layout::Constraint::Fill(1),
            ])
            .spacing(2)
            .areas(area);
            self.details(ui, details);
            files
        } else {
            area
        };
        if r.is_empty() {
            return;
        }
        // Reserve two cells each for selection and button focus or press.
        let width = r.width.saturating_sub(4);
        if self.label_width != width || self.labels.len() != self.entries.len() {
            self.labels = entry_labels(&self.entries, width);
            self.label_width = width;
        }
        let mut remaining = r.height;
        let mut first = self.selected;
        for (index, label) in self.labels.iter().enumerate().take(self.selected + 1).rev() {
            if label.height > remaining {
                break;
            }
            remaining -= label.height;
            first = index;
        }
        let mut y = 0;
        for (i, label) in self.labels.iter().enumerate().skip(first) {
            if label.height > r.height.saturating_sub(y) && i != self.selected {
                break;
            }
            let selected = i == self.selected && self.focus == 0;
            let marker = if selected {
                "> "
            } else if label.height > 1 {
                "  "
            } else {
                ""
            };
            Button::new(
                format!("{marker}{}", label.shown),
                Action::PickerEntry(i),
                if selected {
                    Variant::Primary
                } else {
                    Variant::Secondary
                },
            )
            .draw(ui.f, row(r, y, label.height), ui.scene);
            y += label.height;
        }
    }
    pub(super) fn draw(
        &mut self,
        frame: &mut Frame,
        m: &Messages,
        ascii: bool,
        scene: &mut crate::ui::Scene,
    ) {
        use crate::backup_center::{Controls, inner, line, row};
        use crate::ui::{Action, Variant, theme};
        let area = frame.area();
        frame.render_widget(Clear, area);
        let title = if self.recovering() {
            "storage-picker-title"
        } else if self.kind == Kind::Directory {
            "folder-title"
        } else {
            "restore-file-title"
        };
        let border = crate::view::block(m.get(title), ascii)
            .title_style(ratatui::style::Style::new().fg(theme::TEXT));
        let r = inner(border.inner(area));
        frame.render_widget(border, area);
        let mut ui = Controls { f: frame, scene, m };
        self.places(&mut ui, row(r, 0, 1));
        self.path_bar(&mut ui, row(r, 2, 1));
        let status = if !self.notice.is_empty() {
            self.notice
        } else if self.recovering() {
            "storage-recovery-help"
        } else if self.kind == Kind::Archive && self.entries.is_empty() {
            "restore-empty-folder"
        } else if self.catalog {
            "restore-managed"
        } else if self.kind == Kind::Archive && !self.all {
            "restore-filter-age"
        } else {
            "restore-host"
        };
        line(ui.f, row(r, 3, 1), m.get(status), theme::MUTED, false);
        self.rows(&mut ui, row(r, 4, r.height.saturating_sub(6)));
        line(
            ui.f,
            row(r, r.height.saturating_sub(2), 1),
            m.get("restore-navigation"),
            theme::MUTED,
            false,
        );
        let mut actions = vec![
            (
                "restore-location",
                Action::Field(1),
                Variant::Secondary,
                true,
            ),
            (
                if self.recovering() {
                    "storage-use-folder"
                } else if self.kind == Kind::Directory {
                    "folder-use"
                } else {
                    "restore-file-use"
                },
                Action::Field(2),
                if self.focus == 2 {
                    Variant::Primary
                } else {
                    Variant::Secondary
                },
                self.can_use(),
            ),
        ];
        if self.kind == Kind::Archive {
            actions.push((
                "restore-filter",
                Action::Key(KeyCode::F(5)),
                Variant::Secondary,
                true,
            ));
        }
        actions.push((
            "desk-cancel",
            Action::Key(KeyCode::Esc),
            Variant::Quiet,
            true,
        ));
        ui.buttons(row(r, r.height.saturating_sub(1), 1), &actions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render_entries(
        picker: &mut Picker,
        width: u16,
        height: u16,
    ) -> (Vec<String>, crate::ui::Scene) {
        use ratatui::{Terminal, backend::TestBackend};
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut scene = crate::ui::Scene::default();
        let messages = Messages::new("pt-BR").unwrap();
        let frame = terminal
            .draw(|f| picker.draw(f, &messages, true, &mut scene))
            .unwrap();
        let rows = frame
            .buffer
            .content
            .chunks(usize::from(width))
            .map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
            .collect();
        (rows, scene)
    }

    #[test]
    fn expanded_names_prefer_a_nearby_space_and_keep_repeated_spaces() {
        let label = EntryLabel::expanded("Acervo  regional", 10);
        assert_eq!(label.shown, "Acervo  \n    regional");
        assert_eq!(label.height, 2);
    }

    #[test]
    fn expanded_names_keep_unicode_graphemes_and_suppress_terminal_controls() {
        let name = "abc東京e\u{301}\u{202e}\n.zst";
        let label = EntryLabel::expanded(name, 6);
        assert_eq!(label.shown.lines().count(), usize::from(label.height));
        assert!(label.shown.contains("e\u{301}"));
        assert_eq!(
            label.shown.split_whitespace().collect::<String>(),
            "abc東京e\u{301}.zst"
        );
        for line in label.shown.lines() {
            assert!(ratatui::text::Line::from(line).width() <= 10);
        }
    }

    #[test]
    fn matching_abbreviations_reveal_the_difference_and_click_as_one_entry() {
        use ratatui::layout::Position;
        let dir = tempfile::tempdir().unwrap();
        let name = |part: &str| {
            format!(
                "Coleção municipal - arquivo de {part} - {}.elzevir.zst",
                "acervo-".repeat(10)
            )
        };
        let north = name("NORTE");
        let south = name("SUL");
        for file in [&north, &south] {
            std::fs::write(dir.path().join(file), []).unwrap();
        }
        let mut picker = Picker::files(dir.path().to_owned(), true, &[], None);
        picker.entries = picker.pending.take().unwrap().recv().unwrap().unwrap();
        for width in [80, 120, 240, 80] {
            let (rows, mut scene) = render_entries(&mut picker, width, 18);
            let at = |part| rows.iter().position(|s| s.contains(part)).unwrap();
            assert!(at("NORTE") < at("SUL"));
            if width == 80 {
                let y = u16::try_from(at("SUL")).unwrap();
                scene.press(Position::new(10, y));
                let target = scene.release(Position::new(10, y + 1)).unwrap();
                assert_eq!(target, crate::ui::Action::PickerEntry(1));
                assert_eq!(picker.activate(target), Some(KeyCode::Enter));
            } else if width == 240 {
                assert_eq!(at("NORTE") + 1, at("SUL"));
            }
        }
        assert_eq!(
            picker.key(KeyCode::Enter).map(PathBuf::from),
            Some(dir.path().join(south))
        );
    }

    #[test]
    fn collisions_outside_the_viewport_stay_distinct_when_scrolling() {
        let root = tempfile::tempdir().unwrap();
        let mut picker = Picker::files(root.path().to_owned(), true, &[], None);
        picker.entries = picker.pending.take().unwrap().recv().unwrap().unwrap();
        let file = |n| {
            format!(
                "Biblioteca Central - Lote {n:02} - {}.elzevir.zst",
                "cópias-".repeat(10)
            )
        };
        picker.entries = (0..20).map(file).collect();
        for n in 0..20 {
            let (rows, _) = render_entries(&mut picker, 80, 18);
            assert!(
                rows.iter()
                    .any(|line| line.contains(&format!("> Biblioteca Central - Lote {n:02}")))
            );
            assert!(rows.iter().any(|line| line.contains("Esc volta")));
            picker.key(KeyCode::Down);
        }
        picker.key(KeyCode::Up);
        let (rows, _) = render_entries(&mut picker, 80, 18);
        assert!(
            rows.iter()
                .any(|line| line.contains("> Biblioteca Central - Lote 18"))
        );
        assert_eq!(
            picker.key(KeyCode::Enter).map(PathBuf::from),
            Some(root.path().join(file(18)))
        );
    }

    #[test]
    fn long_backup_names_remain_distinct_and_select_the_exact_path() {
        use ratatui::{Terminal, backend::TestBackend};
        let root = tempfile::tempdir().unwrap();
        let prefix = "Biblioteca São José ".repeat(5);
        let first = format!("{prefix}01.elzevir.zst");
        let second = format!("{prefix}02.elzevir.zst");
        for file in [&first, &second] {
            std::fs::write(root.path().join(file), []).unwrap();
        }
        let mut picker = Picker::files(root.path().to_owned(), true, &[], None);
        picker.entries = picker.pending.take().unwrap().recv().unwrap().unwrap();
        picker.key(KeyCode::Down);
        for (width, height, lang) in [(80, 18, "en"), (80, 24, "pt-BR"), (120, 36, "pt-BR")] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let messages = Messages::new(lang).unwrap();
            let frame = terminal
                .draw(|f| picker.draw(f, &messages, true, &mut crate::ui::Scene::default()))
                .unwrap();
            let rows: Vec<String> = frame
                .buffer
                .content
                .chunks(usize::from(width))
                .map(|row| row.iter().map(ratatui::buffer::Cell::symbol).collect())
                .collect();
            let navigation = messages.get("restore-navigation");
            assert!(rows.iter().any(|row| row.contains(&navigation)));
            assert!(rows.iter().any(|row| row.contains("01.elzevir.zst")));
            assert!(
                rows.iter()
                    .any(|row| row.contains("> Biblioteca") && row.contains("02.elzevir.zst"))
            );
        }
        assert_eq!(
            picker.key(KeyCode::Enter).map(PathBuf::from),
            Some(root.path().join(second))
        );
    }

    #[test]
    fn editing_a_path_discards_the_previous_directory_listing() {
        let root = tempfile::tempdir().unwrap();
        let mut picker = Picker::files(root.path().to_owned(), false, &[], None);
        picker.key(KeyCode::Tab);
        picker.paste("/edited");
        assert!(picker.pending.is_none());
        picker.poll();
        assert!(picker.entries.is_empty());
        assert_eq!(picker.path, "/edited");
    }

    #[test]
    fn registered_and_loose_files_are_separate_and_extension_filter_is_optional() {
        let dir = tempfile::tempdir().unwrap();
        let id = "a".repeat(32);
        let registered = format!("elzevir-{id}.age");
        for name in [&registered, "loose.age", "older.archive"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut picker = Picker::files(dir.path().to_owned(), true, &[id], None);
        let collect = |p: &mut Picker| {
            p.entries = p.pending.take().unwrap().recv().unwrap().unwrap();
        };
        collect(&mut picker);
        assert_eq!(picker.entries.as_slice(), std::slice::from_ref(&registered));
        assert_eq!(
            picker.key(KeyCode::Enter).map(PathBuf::from),
            Some(dir.path().join(registered))
        );
        picker.key(KeyCode::F(5));
        collect(&mut picker);
        assert!(picker.entries.iter().any(|s| s == "older.archive"));
        picker.key(KeyCode::F(5));
        collect(&mut picker);
        assert!(!picker.entries.iter().any(|s| s == "older.archive"));
        assert!(picker.entries.iter().any(|s| s == "loose.age"));
    }

    #[test]
    fn reinstalls_list_unregistered_archives_and_can_choose_a_separate_key() {
        let root = tempfile::tempdir().unwrap();
        let backups = root.path().join("backups");
        let external = root.path().join("Cópias externas");
        std::fs::create_dir(&backups).unwrap();
        std::fs::create_dir(&external).unwrap();
        std::fs::write(backups.join("Acervo.AGE"), []).unwrap();
        std::fs::write(backups.join("notes.txt"), []).unwrap();
        let mut picker = Picker::files(backups.clone(), true, &[], None);
        picker.entries = picker.pending.take().unwrap().recv().unwrap().unwrap();
        assert_eq!(picker.entries, ["Acervo.AGE"]);
        assert_eq!(
            picker.key(KeyCode::Enter).map(PathBuf::from),
            Some(backups.join("Acervo.AGE"))
        );

        let key = external.join("exported.key");
        std::fs::write(&key, []).unwrap();
        let mut picker = Picker::files(backups.clone(), false, &[], key.to_str());
        picker.entries = picker.pending.take().unwrap().recv().unwrap().unwrap();
        assert_eq!(picker.key(KeyCode::Enter).map(PathBuf::from), Some(key));
        picker.key(KeyCode::F(4));
        assert_eq!(PathBuf::from(&picker.path), backups);
    }

    #[test]
    fn folders_and_text_have_distinct_navigation_and_backspace() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut picker = Picker::new(root.clone());
        picker.entries = picker.pending.take().unwrap().recv().unwrap().unwrap();
        picker.selected = picker
            .entries
            .iter()
            .position(|name| name == "src")
            .unwrap();
        assert!(picker.key(KeyCode::Enter).is_none());
        assert_eq!(PathBuf::from(&picker.path), root.join("src"));
        picker.entries = picker.pending.take().unwrap().recv().unwrap().unwrap();
        picker.key(KeyCode::Backspace);
        assert_eq!(PathBuf::from(&picker.path), root);
        picker.key(KeyCode::Tab);
        picker.key(KeyCode::Char('x'));
        picker.key(KeyCode::Backspace);
        assert_eq!(PathBuf::from(&picker.path), root);
        picker.key(KeyCode::Tab);
        assert_eq!(picker.key(KeyCode::Enter).map(PathBuf::from), Some(root));
    }
}
