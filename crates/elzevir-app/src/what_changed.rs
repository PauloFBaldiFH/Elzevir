// SPDX-License-Identifier: GPL-3.0-or-later
//! What an update changed for this library: the staff screens and the policy choices each
//! version had, kept by the installation, and what differs between two of them
//! (docs/specs/operations/what-changed.md).

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// How many versions the installation remembers (item 5).
pub const KEPT_VERSIONS: usize = 24;

/// What an entry of a photograph is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntryKind {
    /// A staff screen; the key is its route.
    Screen,
    /// A choice that decides something; the key is the registry's.
    Choice,
}

impl EntryKind {
    /// Every kind.
    pub const ALL: [Self; 2] = [Self::Screen, Self::Choice];

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Choice => "choice",
        }
    }

    /// The kind stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// A staff screen or a choice as a version had it. The names are kept because a later
/// version may no longer have the text of what it took out (item 2).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    /// What it is.
    pub kind: EntryKind,
    /// The screen's route or the choice's key.
    pub key: String,
    /// The factory value of a choice, as text; `None` for a screen.
    pub factory: Option<String>,
    /// Its name in English.
    pub english: String,
    /// Its name in Portuguese.
    pub portuguese: String,
}

impl Entry {
    fn same_name(&self, other: &Self) -> bool {
        self.english == other.english && self.portuguese == other.portuguese
    }
}

/// What a version had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Photograph {
    /// The version, such as `0.1.0`.
    pub version: String,
    /// Its screens and choices, in order of kind and key. The audit log keeps only the
    /// version: the list itself stays in its own table.
    #[serde(skip)]
    pub entries: Vec<Entry>,
}

/// A choice whose factory value is another now. The registry forbids it (item 9); should it
/// ever happen, whoever answers for the library reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryChange {
    /// The factory value before.
    pub before: String,
    /// The choice now.
    pub now: Entry,
}

/// What differs between two photographs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Screens and choices the older one lacks.
    pub added: Vec<Entry>,
    /// Screens and choices the newer one lacks, with the names they had.
    pub removed: Vec<Entry>,
    /// Choices of both with another factory value.
    pub factory_changed: Vec<FactoryChange>,
}

impl Changes {
    /// Whether nothing differs.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.factory_changed.is_empty()
    }
}

/// What changed from `before` to `now` (items 6 to 8). Versions skipped between the two need
/// nothing: the difference already adds up what each brought.
#[must_use]
pub fn compare(before: &[Entry], now: &[Entry]) -> Changes {
    let of = |entries: &[Entry]| -> BTreeMap<(EntryKind, String), Entry> {
        entries
            .iter()
            .map(|entry| ((entry.kind, entry.key.clone()), entry.clone()))
            .collect()
    };
    let mut old = of(before);
    let mut changes = Changes::default();
    for (key, entry) in of(now) {
        match old.remove(&key) {
            None => changes.added.push(entry),
            Some(was) => {
                if let (Some(before), true) = (was.factory, entry.factory.is_some())
                    && entry.factory.as_ref() != Some(&before)
                {
                    changes
                        .factory_changed
                        .push(FactoryChange { before, now: entry });
                }
            }
        }
    }
    // A screen that only changed its address is the same screen for who uses it.
    for was in old.into_values() {
        let moved = (was.kind == EntryKind::Screen)
            .then(|| {
                changes
                    .added
                    .iter()
                    .position(|new| new.kind == EntryKind::Screen && new.same_name(&was))
            })
            .flatten();
        match moved {
            Some(at) => {
                changes.added.remove(at);
            }
            None => changes.removed.push(was),
        }
    }
    changes
}

/// What the server records when it starts with something its newest photograph lacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordPhotograph {
    /// What the running version has.
    pub photograph: Photograph,
    /// Kept versions newer than the running one: the library went back, so they are gone
    /// (item 4).
    pub undone: BTreeSet<String>,
    /// When.
    pub at: Timestamp,
}

/// What to record now that `running` started, given the kept versions, oldest first, and the
/// newest photograph; `None` when there is nothing to record. `newer(a, b)` says whether
/// version `a` is newer than `b`.
#[must_use]
pub fn to_record(
    running: Photograph,
    kept: &[String],
    newest: Option<&Photograph>,
    newer: impl Fn(&str, &str) -> bool,
    at: Timestamp,
) -> Option<RecordPhotograph> {
    if newest == Some(&running) {
        return None;
    }
    let undone = kept
        .iter()
        .filter(|version| newer(version, &running.version))
        .cloned()
        .collect();
    Some(RecordPhotograph {
        photograph: running,
        undone,
        at,
    })
}

/// An account saw what changed up to a version, so the notice does not come back (item 12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesSeen {
    /// The account, which sends the command itself.
    pub staff: StaffId,
    /// The version that was running.
    pub version: String,
}

/// The photographs could not be read, or what an account saw could not be recorded.
#[derive(Debug, thiserror::Error)]
#[error("the photographs of the versions: {0}")]
pub struct PhotographError(pub String);

/// Port: what each version of this installation had, and what each account saw of it.
pub trait ReleaseHistory: Send + Sync {
    /// The versions this installation remembers, oldest first; the last is the one running.
    ///
    /// # Errors
    /// When the storage cannot be read.
    fn photographed_versions(&self) -> Result<Vec<String>, PhotographError>;

    /// What `version` had, when this installation remembers it.
    ///
    /// # Errors
    /// When the storage cannot be read.
    fn photograph(&self, version: &str) -> Result<Option<Photograph>, PhotographError>;

    /// The version up to which `staff` saw what changed; `None` for an account from before
    /// the first photograph that never said so.
    ///
    /// # Errors
    /// When the storage cannot be read.
    fn changes_seen(&self, staff: StaffId) -> Result<Option<String>, PhotographError>;

    /// Records what an account saw.
    ///
    /// # Errors
    /// When the storage refuses.
    fn see_changes(&self, seen: ChangesSeen) -> Result<(), PhotographError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(route: &str, name: &str) -> Entry {
        Entry {
            kind: EntryKind::Screen,
            key: route.to_owned(),
            factory: None,
            english: name.to_owned(),
            portuguese: format!("{name} (pt)"),
        }
    }

    fn choice(key: &str, factory: &str) -> Entry {
        Entry {
            kind: EntryKind::Choice,
            factory: Some(factory.to_owned()),
            ..screen(key, key)
        }
    }

    fn keys(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.key.as_str()).collect()
    }

    /// The acceptance of `W4-07`: exactly what differs, and nothing else.
    #[test]
    fn the_comparison_lists_exactly_what_differs() {
        let before = [
            screen("/a", "A"),
            screen("/gone", "Gone"),
            choice("x.y.kept", "0"),
            choice("x.y.changed", "0"),
            choice("x.y.gone", "5"),
        ];
        let now = [
            screen("/a", "A"),
            screen("/new", "New"),
            choice("x.y.kept", "0"),
            choice("x.y.changed", "1"),
            choice("x.y.new", "7"),
        ];
        let changes = compare(&before, &now);
        assert_eq!(keys(&changes.added), ["/new", "x.y.new"]);
        assert_eq!(keys(&changes.removed), ["/gone", "x.y.gone"]);
        assert_eq!(
            changes.factory_changed,
            [FactoryChange {
                before: "0".to_owned(),
                now: choice("x.y.changed", "1"),
            }]
        );
        assert!(compare(&now, &now).is_empty());
    }

    /// Two screens may share a name, so each that moved answers for one new address.
    #[test]
    fn a_screen_with_another_address_is_the_same_screen() {
        let changes = compare(
            &[screen("/old", "Tasks")],
            &[screen("/new", "Tasks"), screen("/new/{id}", "Tasks")],
        );
        assert_eq!(keys(&changes.added), ["/new/{id}"]);
        assert!(changes.removed.is_empty());
    }

    #[test]
    fn a_new_text_alone_changes_nothing() {
        assert!(compare(&[screen("/a", "A")], &[screen("/a", "B")]).is_empty());
    }

    #[test]
    fn going_back_forgets_what_came_later() {
        let of = |version: &str| Photograph {
            version: version.to_owned(),
            entries: vec![screen("/a", version)],
        };
        let kept = ["1".to_owned(), "2".to_owned(), "3".to_owned()];
        let newer = |a: &str, b: &str| a > b;
        let at = Timestamp::UNIX_EPOCH;
        let ask = to_record(of("2"), &kept, Some(&of("3")), newer, at).expect("recorded");
        assert_eq!(ask.undone, BTreeSet::from(["3".to_owned()]));
        assert_eq!(to_record(of("3"), &kept, Some(&of("3")), newer, at), None);
        // The first start of all has nothing to undo.
        let first = to_record(of("1"), &[], None, newer, at).expect("recorded");
        assert!(first.undone.is_empty());
    }
}
