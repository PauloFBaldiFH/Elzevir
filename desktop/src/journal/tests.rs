// SPDX-License-Identifier: GPL-3.0-or-later
//! The journal against power cuts, damage, a lost key, and a second window.

use std::sync::Mutex;

use jiff::civil::date;

use super::keychain::Key;
use super::*;

/// A keychain in memory.
#[derive(Default)]
struct Pocket(Mutex<Option<Key>>);

impl Keys for Pocket {
    fn read(&self) -> Result<Option<Key>, KeychainError> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn keep(&self, key: &Key) -> Result<(), KeychainError> {
        *self.0.lock().unwrap() = Some(key.clone());
        Ok(())
    }

    fn erase(&self) -> Result<(), KeychainError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

/// A system without a keychain.
struct NoKeychain;

impl Keys for NoKeychain {
    fn read(&self) -> Result<Option<Key>, KeychainError> {
        Err(KeychainError("none".into()))
    }

    fn keep(&self, _: &Key) -> Result<(), KeychainError> {
        Err(KeychainError("none".into()))
    }

    fn erase(&self) -> Result<(), KeychainError> {
        Err(KeychainError("none".into()))
    }
}

/// A folder of the test's own, erased at its end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("elzevir-journal-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        drop(fs::remove_dir_all(&path));
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join(FILE)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

fn at(second: i8) -> DateTime {
    date(2026, 12, 7).at(10, 30, second, 0)
}

fn lent(barcode: &str) -> Act {
    let (card, barcode) = ("PATRON-0042".to_owned(), barcode.to_owned());
    Act::Checkout { card, barcode }
}

fn numbers(journal: &Journal) -> Vec<u32> {
    journal
        .operations()
        .iter()
        .map(|done| done.number)
        .collect()
}

#[test]
fn what_was_recorded_is_there_after_closing_and_the_file_says_nothing() {
    let (folder, keys) = (Folder::new("kept"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    for second in 0..10 {
        let act = lent(&format!("ITEM-{second}"));
        assert!(matches!(
            journal.record(at(second), act),
            Ok(Recorded::Now(_))
        ));
    }
    journal.undo(4).unwrap();
    journal.undo(4).unwrap();
    let before = journal.operations().to_vec();
    drop(journal);

    let again = Journal::open(&folder.0, &keys).unwrap();
    assert_eq!(again.operations(), before);
    assert_eq!(again.unread(), 0);
    assert_eq!(numbers(&again), [1, 2, 3, 5, 6, 7, 8, 9, 10]);
    let text = fs::read_to_string(folder.file()).unwrap();
    for shown in ["PATRON", "ITEM", "checkout", "2026"] {
        assert!(!text.contains(shown), "{shown}");
    }
}

#[test]
fn a_double_reading_in_the_same_second_is_one_act() {
    let (folder, keys) = (Folder::new("double"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    let first = journal.record(at(1), lent("A")).unwrap();
    assert_eq!(first, Recorded::Now(1));
    let half = at(1).with().millisecond(500).build().unwrap();
    assert_eq!(
        journal.record(half, lent("A")).unwrap(),
        Recorded::Already(1)
    );
    assert_eq!(journal.record(at(1), lent("B")).unwrap(), Recorded::Now(2));
    assert_eq!(journal.record(at(2), lent("A")).unwrap(), Recorded::Now(3));
    // Undone, it can be recorded again.
    journal.undo(1).unwrap();
    assert_eq!(journal.record(at(1), lent("A")).unwrap(), Recorded::Now(5));
}

/// The power may go at any byte: no act already recorded is lost, none is invented, and
/// the journal goes on.
#[test]
fn a_file_cut_at_any_byte_keeps_every_whole_act() {
    let (folder, keys) = (Folder::new("cut"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    let mut ends = Vec::new();
    for second in 0..3 {
        journal.record(at(second), lent("A")).unwrap();
        ends.push(usize::try_from(journal.length).unwrap());
    }
    drop(journal);
    let whole = fs::read(folder.file()).unwrap();
    let key = keys.read().unwrap();
    for cut in 0..=whole.len() {
        fs::write(folder.file(), whole.get(..cut).unwrap()).unwrap();
        *keys.0.lock().unwrap() = key.clone();
        let mut journal = Journal::open(&folder.0, &keys).unwrap();
        let kept = ends.iter().filter(|end| **end <= cut).count();
        assert_eq!(journal.operations().len(), kept, "cut at {cut}");
        assert_eq!(journal.unread(), 0, "cut at {cut}");
        journal.record(at(30), lent("B")).unwrap();
        drop(journal);
        let journal = Journal::open(&folder.0, &keys).unwrap();
        assert_eq!(journal.operations().len(), kept + 1, "cut at {cut}");
        assert_eq!(journal.unread(), 0, "cut at {cut}");
    }
}

#[test]
fn a_damaged_or_missing_record_is_counted_and_the_others_are_read() {
    let (folder, keys) = (Folder::new("damaged"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    for second in 0..5 {
        journal.record(at(second), lent("A")).unwrap();
    }
    drop(journal);
    let text = fs::read_to_string(folder.file()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let written = |lines: &[&str]| {
        fs::write(folder.file(), format!("{}\n", lines.join("\n"))).unwrap();
        Journal::open(&folder.0, &keys).unwrap()
    };
    let [heading, one, two, three, four, five] = <[&str; 6]>::try_from(lines).unwrap();

    let journal = written(&[heading, one, "2\tgarbage", three, four, five]);
    assert_eq!((numbers(&journal), journal.unread()), (vec![1, 3, 4, 5], 1));
    drop(journal);
    let journal = written(&[heading, one, four, five]);
    assert_eq!((numbers(&journal), journal.unread()), (vec![1, 4, 5], 2));
    drop(journal);
    let journal = written(&[heading, one, two, two, three]);
    assert_eq!((numbers(&journal), journal.unread()), (vec![1, 2, 3], 0));
    drop(journal);
    // After damage at the end, a new act takes a number of its own.
    let mut journal = written(&[heading, one, two, "3\tgarbage"]);
    assert_eq!((numbers(&journal), journal.unread()), (vec![1, 2], 1));
    assert_eq!(journal.record(at(9), lent("B")).unwrap(), Recorded::Now(4));
    drop(journal);
    let journal = Journal::open(&folder.0, &keys).unwrap();
    assert_eq!((numbers(&journal), journal.unread()), (vec![1, 2, 4], 1));
}

#[test]
fn without_its_key_a_journal_is_put_beside_and_never_erased() {
    let (folder, keys) = (Folder::new("key"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    journal.record(at(0), lent("A")).unwrap();
    drop(journal);
    let written = fs::read(folder.file()).unwrap();
    // One that opens is not put beside.
    assert_eq!(set_aside(&folder.0, &keys).unwrap(), None);

    let lost = Pocket::default();
    let opened = Journal::open(&folder.0, &lost);
    assert!(matches!(opened, Err(JournalError::Unreadable)));
    let aside = set_aside(&folder.0, &lost).unwrap().unwrap();
    assert_eq!(fs::read(&aside).unwrap(), written);
    let journal = Journal::open(&folder.0, &lost).unwrap();
    assert!(journal.operations().is_empty());
}

#[test]
fn a_file_of_a_later_version_is_not_touched() {
    let (folder, keys) = (Folder::new("version"), Pocket::default());
    fs::create_dir_all(&folder.0).unwrap();
    let later = "elzevir-offline-journal\t2\tsomething\n1\trecord\n";
    fs::write(folder.file(), later).unwrap();
    let opened = Journal::open(&folder.0, &keys);
    assert!(matches!(opened, Err(JournalError::Unreadable)));
    assert_eq!(fs::read_to_string(folder.file()).unwrap(), later);
}

#[test]
fn without_a_keychain_nothing_is_recorded_in_clear() {
    let folder = Folder::new("no-keychain");
    let opened = Journal::open(&folder.0, &NoKeychain);
    assert!(matches!(opened, Err(JournalError::Keychain(_))));
    assert_eq!(fs::read(folder.file()).unwrap(), b"");
    // With one, the same folder serves.
    assert!(Journal::open(&folder.0, &Pocket::default()).is_ok());
}

#[test]
fn a_second_window_is_told_that_the_journal_is_open() {
    let (folder, keys) = (Folder::new("window"), Pocket::default());
    let journal = Journal::open(&folder.0, &keys).unwrap();
    let second = Journal::open(&folder.0, &keys);
    assert!(matches!(second, Err(JournalError::InUse)));
    drop(journal);
    assert!(Journal::open(&folder.0, &keys).is_ok());
}

#[cfg(unix)]
#[test]
fn only_the_person_of_this_computer_reads_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let (folder, keys) = (Folder::new("mode"), Pocket::default());
    drop(Journal::open(&folder.0, &keys).unwrap());
    let mode = fs::metadata(folder.file()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn only_what_went_into_a_file_is_erased_and_then_nothing_is_left() {
    let (folder, keys) = (Folder::new("erase"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    assert!(!has_records(&folder.0));
    journal.record(at(0), lent("A")).unwrap();
    journal.record(at(1), lent("B")).unwrap();
    assert!(has_records(&folder.0));
    // Nothing went into a file yet, so nothing is erased.
    journal.erase_handed(&folder.0, &keys).unwrap();
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    assert_eq!(journal.operations().len(), 2);

    journal.hand(journal.last(), "digest".into()).unwrap();
    journal.record(at(2), lent("C")).unwrap();
    drop(journal);
    let journal = Journal::open(&folder.0, &keys).unwrap();
    assert_eq!(journal.handed().map(|handed| handed.upto), Some(2));
    assert_eq!(
        journal.handed().map(|handed| handed.digest.as_str()),
        Some("digest")
    );
    journal.erase_handed(&folder.0, &keys).unwrap();
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    let left: Vec<_> = journal.operations().iter().map(|done| &done.act).collect();
    assert_eq!(left, [&lent("C")]);
    assert_eq!((journal.unread(), journal.handed()), (0, None));

    journal.hand(journal.last(), "digest".into()).unwrap();
    journal.erase_handed(&folder.0, &keys).unwrap();
    assert!(!folder.file().exists());
    assert!(keys.0.lock().unwrap().is_none());
    assert!(!has_records(&folder.0));
}

#[test]
fn undoing_what_went_into_a_file_asks_for_another_file() {
    let (folder, keys) = (Folder::new("undo-handed"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    journal.record(at(0), lent("A")).unwrap();
    journal.hand(journal.last(), "digest".into()).unwrap();
    journal.record(at(1), lent("B")).unwrap();
    journal.undo(3).unwrap();
    assert_eq!(journal.handed().map(|handed| handed.upto), Some(1));
    journal.undo(1).unwrap();
    assert_eq!(journal.handed(), None);
}

#[test]
fn a_damaged_record_is_kept_beside_when_the_others_are_erased() {
    let (folder, keys) = (Folder::new("erase-damaged"), Pocket::default());
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    journal.record(at(0), lent("A")).unwrap();
    drop(journal);
    let text = fs::read_to_string(folder.file()).unwrap();
    fs::write(folder.file(), format!("{text}2\tgarbage\n")).unwrap();
    let mut journal = Journal::open(&folder.0, &keys).unwrap();
    journal.hand(journal.last(), "digest".into()).unwrap();
    let damaged = fs::read(folder.file()).unwrap();
    journal.erase_handed(&folder.0, &keys).unwrap();
    assert!(!folder.file().exists());
    let beside = folder.0.join("offline-journal-damaged-1");
    assert_eq!(fs::read(beside).unwrap(), damaged);
    // Its key stays while the next journal does not begin.
    assert!(keys.0.lock().unwrap().is_some());
}
