// SPDX-License-Identifier: GPL-3.0-or-later
//! Why the server last did not start, kept beside the library for whoever started it as a
//! service and sees no console (docs/specs/operations/service.md, item 10).

use std::io::Read as _;
use std::path::{Path, PathBuf};

const NAME: &str = "start-failure.txt";
const MAX: u64 = 2048;

fn path(directory: &Path) -> PathBuf {
    directory.join(NAME)
}

/// Keeps `reason`, unless `directory` holds no library.
pub(crate) fn keep(directory: &Path, reason: &str) {
    if directory.join("elzevir.lock").is_file() {
        let kept: String = reason.chars().take(1000).collect();
        // The reason is also on the console and in the manager's own log.
        crate::private_record::publish(directory, &path(directory), kept.as_bytes()).ok();
    }
}

/// Forgets the reason: the server answers, or is about to be started again.
pub(crate) fn forget(directory: &Path) {
    // Absent nearly always; one that cannot be removed is replaced by the next failure.
    std::fs::remove_file(path(directory)).ok();
}

/// Why the server last did not start, if it did not.
pub(crate) fn reason(directory: &Path) -> Option<String> {
    let path = path(directory);
    crate::backup_archive::regular(&path)
        .ok()
        .filter(|&bytes| bytes <= MAX * 2)?;
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX * 2).read_to_string(&mut text))
        .ok()?;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_kept_only_beside_a_library_and_is_forgotten() {
        let root = tempfile::tempdir().unwrap();
        keep(root.path(), "port taken");
        assert_eq!(reason(root.path()), None);
        std::fs::write(root.path().join("elzevir.lock"), "").unwrap();
        keep(root.path(), "port\n taken");
        assert_eq!(reason(root.path()).as_deref(), Some("port taken"));
        keep(root.path(), &"é".repeat(5000));
        assert_eq!(reason(root.path()).unwrap().chars().count(), 1000);
        forget(root.path());
        assert_eq!(reason(root.path()), None);
    }
}
