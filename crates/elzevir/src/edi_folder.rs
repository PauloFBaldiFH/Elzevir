// SPDX-License-Identifier: GPL-3.0-or-later
//! The folder that the files of a vendor come and go by
//! (docs/specs/acquisitions/edifact.md, items 79 to 84).
//!
//! Koha: `Koha/File/Transport/Local.pm`.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How long a file has to be left alone before it is taken: it may still be being written.
const SETTLED: Duration = Duration::from_mins(1);
/// How a file ends while somebody writes it.
const UNFINISHED: [&str; 3] = ["tmp", "part", "filepart"];
/// The most names tried for a file that was taken.
const MAX_NAMES: u32 = 10_000;

/// The folder of a connection, with `in`, `done` and `out` inside.
pub(crate) struct Folder {
    at: PathBuf,
}

impl Folder {
    /// Opens the folder `name` of `root`, making what is missing. `root` itself is not made:
    /// a disk that is not there is told, and not taken for an empty one.
    pub(crate) fn open(root: &Path, name: &str) -> io::Result<Self> {
        if !root.is_dir() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        let at = root.join(name);
        for inside in ["in", "done", "out"] {
            fs::create_dir_all(at.join(inside))?;
        }
        Ok(Self { at })
    }

    /// The names of the files that wait at `now`, the oldest first, at most `most` (item 81).
    pub(crate) fn waiting(&self, now: SystemTime, most: usize) -> io::Result<Vec<String>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(self.at.join("in"))? {
            let entry = entry?;
            // Of the entry itself: a link is not a file.
            let kept = entry.metadata()?;
            let changed = kept.modified()?;
            let settled = now
                .duration_since(changed)
                .is_ok_and(|since| since >= SETTLED);
            if kept.is_file()
                && settled
                && let Ok(name) = entry.file_name().into_string()
                && is_finished(&name)
            {
                found.push((changed, name));
            }
        }
        found.sort();
        found.truncate(most);
        Ok(found.into_iter().map(|(_, name)| name).collect())
    }

    /// The file `name`; `None` when it has more than `most` bytes.
    pub(crate) fn read(&self, name: &str, most: usize) -> io::Result<Option<Vec<u8>>> {
        let file = fs::File::open(self.at.join("in").join(name))?;
        let mut bytes = Vec::new();
        file.take(u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1))
            .read_to_end(&mut bytes)?;
        Ok((bytes.len() <= most).then_some(bytes))
    }

    /// Takes the file `name` out of the way, under a name that no other has (item 82).
    pub(crate) fn taken(&self, name: &str) -> io::Result<()> {
        let done = self.at.join("done");
        let free = (0..MAX_NAMES)
            .map(|number| done.join(numbered(name, number)))
            .find(|path| !path.exists())
            .ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
        fs::rename(self.at.join("in").join(name), free)
    }

    /// Puts an order, whole or not at all, in place of one of the same name (items 83 and 84).
    pub(crate) fn put(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let out = self.at.join("out");
        let writing = out.join(format!("{name}.tmp"));
        let mut file = fs::File::create(&writing)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(writing, out.join(name))
    }
}

/// Whether nobody hides the file or says that it is still being written.
fn is_finished(name: &str) -> bool {
    let ends = Path::new(name).extension().and_then(OsStr::to_str);
    !name.starts_with('.')
        && ends.is_none_or(|ends| !UNFINISHED.iter().any(|one| ends.eq_ignore_ascii_case(one)))
}

/// `name`, or with a number before its extension when `number` is not zero.
fn numbered(name: &str, number: u32) -> String {
    if number == 0 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, ends)) => format!("{stem}-{number}.{ends}"),
        None => format!("{name}-{number}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later() -> SystemTime {
        SystemTime::now() + SETTLED * 2
    }

    fn put(folder: &Folder, name: &str) {
        fs::write(folder.at.join("in").join(name), name).unwrap();
    }

    #[test]
    fn a_root_that_is_not_there_is_told_and_not_made() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Folder::open(&dir.path().join("gone"), "liv").is_err());
        assert!(!dir.path().join("gone").exists());
    }

    #[test]
    fn what_is_hidden_unfinished_or_just_changed_waits() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::open(dir.path(), "liv").unwrap();
        for name in ["b.CEQ", "a", ".c", "d.tmp", "e.PART", "f.filepart"] {
            put(&folder, name);
        }
        fs::create_dir(folder.at.join("in/g")).unwrap();
        assert!(folder.waiting(SystemTime::now(), 9).unwrap().is_empty());
        let mut names = folder.waiting(later(), 9).unwrap();
        names.sort();
        assert_eq!(names, ["a", "b.CEQ"]);
        assert_eq!(folder.waiting(later(), 1).unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_somewhere_else_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::open(dir.path(), "liv").unwrap();
        let secret = dir.path().join("secret");
        fs::write(&secret, "x").unwrap();
        std::os::unix::fs::symlink(&secret, folder.at.join("in/a.CEQ")).unwrap();
        assert!(folder.waiting(later(), 9).unwrap().is_empty());
    }

    #[test]
    fn a_file_that_was_taken_keeps_the_one_of_the_same_name() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::open(dir.path(), "liv").unwrap();
        for _ in 0..3 {
            put(&folder, "a.CEQ");
            folder.taken("a.CEQ").unwrap();
        }
        let done = folder.at.join("done");
        for name in ["a.CEQ", "a-1.CEQ", "a-2.CEQ"] {
            assert!(done.join(name).is_file(), "{name}");
        }
    }

    #[test]
    fn a_file_over_the_size_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::open(dir.path(), "liv").unwrap();
        put(&folder, "12345");
        assert_eq!(folder.read("12345", 5).unwrap().unwrap(), b"12345");
        assert_eq!(folder.read("12345", 4).unwrap(), None);
    }

    #[test]
    fn an_order_put_again_takes_the_place_of_itself() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::open(dir.path(), "liv").unwrap();
        folder.put("ordr1-1.CEP", b"a").unwrap();
        folder.put("ordr1-1.CEP", b"a").unwrap();
        let out: Vec<_> = fs::read_dir(folder.at.join("out")).unwrap().collect();
        assert_eq!(out.len(), 1);
    }
}
