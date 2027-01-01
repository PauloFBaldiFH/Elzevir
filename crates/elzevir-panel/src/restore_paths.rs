// SPDX-License-Identifier: GPL-3.0-or-later
//! Path input stays data. Filesystem probes are serialized off the rendering thread.
use std::{
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

/// Abbreviate only the display label. Keep both ends on grapheme boundaries,
/// favoring the filename or final folder component over the shared prefix.
pub(super) fn label(value: &str, width: u16) -> String {
    use ratatui::{style::Style, text::Span};
    let clean = crate::dashboard::safe_text(value, usize::MAX);
    let span = Span::raw(clean.as_str());
    let width = usize::from(width);
    if span.width() <= width {
        return clean;
    }
    if width <= 3 {
        return ".".repeat(width);
    }
    let available = width - 3;
    let mut prefix = (available / 4).min(12);
    if let Some((_, name)) = clean.rsplit_once(['/', '\\']) {
        let cells = Span::raw(name).width();
        // Never trade a managed archive ID for more of its parent directory.
        if cells <= available || crate::BackupFormat::parse_filename(name).is_some() {
            prefix = prefix.min(available.saturating_sub(cells));
        }
    }
    let symbols: Vec<_> = span
        .styled_graphemes(Style::default())
        .map(|g| g.symbol)
        .collect();
    let mut used = 0;
    let mut result = String::new();
    for &symbol in &symbols {
        let cells = Span::raw(symbol).width();
        if used + cells > prefix {
            break;
        }
        result.push_str(symbol);
        used += cells;
    }
    result.push_str("...");
    let mut start = symbols.len();
    for &symbol in symbols.iter().rev() {
        let cells = Span::raw(symbol).width();
        if used + cells > available {
            break;
        }
        start -= 1;
        used += cells;
    }
    for symbol in symbols.iter().skip(start) {
        result.push_str(symbol);
    }
    result
}

pub(super) fn single(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 512 && !value.chars().any(char::is_control)
}

/// Explorer's Copy as path surrounds an absolute path with double quotes.
pub(super) fn clipboard_path(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .filter(|inner| !inner.contains('"') && Path::new(inner).is_absolute())
        .unwrap_or(value)
}

#[derive(Default)]
pub(super) struct Checked {
    raw: String,
    candidates: Vec<String>,
    choice: Option<usize>,
    /// The file is a copy that a password opens.
    protected: bool,
}

/// How the file of a copy that a password opens begins.
const PROTECTED: &[u8] = b"age-encryption.org/v1\n-> scrypt ";

fn protected(path: &str) -> bool {
    use std::io::Read as _;
    let mut start = [0; PROTECTED.len()];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == *PROTECTED)
}

impl Checked {
    fn inspect(raw: String) -> Self {
        let mut candidates = Vec::new();
        if single(&raw) {
            let readable = |path: &str| {
                std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
                    && std::fs::File::open(Path::new(path)).is_ok()
            };
            if readable(&raw) {
                candidates.push(raw.clone());
            }
            // Terminals may append a separator after the dropped filename.
            let token = raw.trim_end_matches(' ');
            let decoded = ['\'', '"']
                .into_iter()
                .find_map(|quote| {
                    let inner = token.strip_prefix(quote)?.strip_suffix(quote)?;
                    (!inner.contains(quote)).then(|| inner.to_owned())
                })
                .unwrap_or_else(|| {
                    if cfg!(unix) {
                        token.replace("\\ ", " ")
                    } else {
                        token.to_owned()
                    }
                });
            if decoded != raw && readable(&decoded) {
                candidates.push(decoded);
            }
        }
        let choice = (candidates.len() == 1).then_some(0);
        let protected = candidates.first().is_some_and(|path| protected(path));
        Self {
            raw,
            candidates,
            choice,
            protected,
        }
    }
    pub(super) fn choose(&mut self, decoded: bool) {
        if self.candidates.len() == 2 {
            self.choice = Some(usize::from(decoded));
        }
    }
    pub(super) fn resolved(&self, current: &str) -> Option<String> {
        if self.raw != current {
            return None;
        }
        self.candidates.get(self.choice?).cloned()
    }
    /// Whether the file now typed is a copy that a password opens.
    pub(super) fn protected(&self, current: &str) -> bool {
        self.protected && self.raw == current
    }
    pub(super) fn status(&self, current: &str) -> &'static str {
        if current.is_empty() {
            "restore-empty"
        } else if current != self.raw {
            "restore-checking"
        } else if self.choice.is_some() {
            "restore-readable"
        } else if self.candidates.len() == 2 {
            "restore-ambiguous"
        } else {
            "restore-unreadable"
        }
    }
}

#[derive(Default)]
pub(super) struct Probe {
    last: Option<(Vec<String>, Instant)>,
    pending: Option<mpsc::Receiver<[Checked; 2]>>,
}

impl Probe {
    /// Whether the backup picked in the list can be checked now, without another question.
    pub(super) fn poll(&mut self, form: Option<&mut crate::Form>) -> bool {
        let Some(form) = form.filter(|f| matches!(f.operation, crate::Operation::Restore { .. }))
        else {
            self.last = None;
            return false;
        };
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(checks) => {
                    for ((current, previous), c) in
                        form.values.iter().zip(&mut form.checks).zip(checks)
                    {
                        if *current == c.raw && previous.raw != c.raw {
                            *previous = c;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            self.pending = None;
            form.follow_protection();
            if form.values.first() == Some(&form.checks[0].raw)
                && std::mem::take(&mut form.check_when_readable)
            {
                return form.confirming() && form.restore_files().is_some();
            }
        }
        if form
            .values
            .iter()
            .zip(&form.checks)
            .all(|(v, c)| *v == c.raw)
        {
            self.last = None;
            return false;
        }
        if self.last.as_ref().is_none_or(|(v, _)| v != &form.values) {
            self.last = Some((form.values.clone(), Instant::now()));
        } else if self
            .last
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(180))
        {
            let [input, key] = form.values.as_slice() else {
                return false;
            };
            let paths = [input.clone(), key.clone()];
            let (tx, rx) = mpsc::sync_channel(1);
            self.pending = Some(rx);
            std::thread::spawn(move || {
                drop(tx.send(paths.map(Checked::inspect)));
            });
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_fit_cells_without_splitting_graphemes_or_showing_controls() {
        use ratatui::text::Line;
        let path = format!("C:\\{}\\e\u{301}東京.zst", "a".repeat(600));
        assert_eq!(label("São José", 8), "São José");
        assert_eq!(label("a\u{202e}\n.zst", 8), "a.zst");
        assert!(label(&path, 24).ends_with("e\u{301}東京.zst"));
        for width in 0..=80 {
            let shown = label(&path, width);
            assert!(Line::from(shown.as_str()).width() <= usize::from(width));
            assert!(!shown.contains("...\u{301}"));
        }
    }

    #[test]
    fn a_protected_copy_asks_for_its_password_and_another_file_for_none() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path.to_str().unwrap().to_owned()
        };
        // The content says it, so a renamed copy asks too.
        let renamed = write("copy.zst", b"age-encryption.org/v1\n-> scrypt c2FsdA 17\n");
        let plain = write("plain.zst", &[0x28, 0xb5, 0x2f, 0xfd]);
        let old = write("old.age", b"age-encryption.org/v1\n-> X25519 c2FsdA\n");
        let mut form = crate::Form::new(crate::Operation::Restore {
            input: String::new(),
            key: String::new(),
        });
        let mut probe = Probe::default();
        for (path, fields, label) in [
            (&renamed, 2, "restore-password"),
            (&plain, 1, "op-key"),
            (&old, 2, "op-key"),
            (&renamed, 2, "restore-password"),
        ] {
            form.values[0].clone_from(path);
            let limit = Instant::now() + Duration::from_secs(20);
            while form.checks[0].raw != *path || form.checks[1].raw != form.values[1] {
                assert!(Instant::now() < limit);
                probe.poll(Some(&mut form));
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(
                (form.field_count(), form.labels[1]),
                (fields, label),
                "{path}"
            );
            assert_eq!(form.restore_files().is_some(), *path == plain, "{path}");
            form.values[1] = "fictional phrase".into();
            assert_eq!(
                form.restore_files().map(|(_, key)| key).as_deref(),
                match label {
                    "restore-password" => Some("fictional phrase"),
                    _ if *path == plain => Some(""),
                    _ => None,
                },
                "{path}"
            );
        }
    }

    #[test]
    fn dragging_one_file_or_multiple_items() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = dir.path().join("a b.age");
        std::fs::write(&fixture, []).unwrap();
        let path = fixture.to_str().unwrap();
        for raw in [
            path.to_owned(),
            format!("'{path}'"),
            format!("'{path}' "),
            format!("\"{path}\""),
        ] {
            assert_eq!(
                Checked::inspect(raw.clone()).resolved(&raw).as_deref(),
                Some(path)
            );
        }
        #[cfg(unix)]
        {
            let raw = path.replace(' ', "\\ ");
            assert_eq!(
                Checked::inspect(raw.clone()).resolved(&raw).as_deref(),
                Some(path)
            );
            std::fs::write(&raw, []).unwrap();
            let mut check = Checked::inspect(raw.clone());
            assert_eq!(check.resolved(&raw), None);
            check.choose(true);
            assert_eq!(check.resolved(&raw).as_deref(), Some(path));
        }
        for raw in [format!("{path}\n{path}"), format!("'{path}' '{path}'")] {
            assert_eq!(Checked::inspect(raw.clone()).resolved(&raw), None);
        }
    }
}
