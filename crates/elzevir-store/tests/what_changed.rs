// SPDX-License-Identifier: GPL-3.0-or-later
//! What each version had and what each account saw of it, over the real store
//! (docs/specs/operations/what-changed.md, items 4, 5, 12 and 13).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::what_changed::{
    ChangesSeen, Entry, EntryKind, KEPT_VERSIONS, Photograph, RecordPhotograph, ReleaseHistory as _,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("library.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        Self { _dir: dir, store }
    }

    fn submit(&self, command: WriteCommand) {
        self.store.submit(command).unwrap().wait().unwrap();
    }

    fn account(&self, login: &str) -> StaffId {
        self.submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: "synthetic".to_owned(),
            permissions: [Permission::StaffInterface].into(),
        }));
        let id = self
            .store
            .readers()
            .read(|c| -> rusqlite::Result<i64> {
                c.query_row("SELECT max(id) FROM staff_accounts", [], |row| row.get(0))
            })
            .unwrap();
        StaffId(id)
    }

    fn start(&self, version: &str, undone: &[&str]) {
        self.submit(WriteCommand::Photograph(Box::new(RecordPhotograph {
            photograph: Photograph {
                version: version.to_owned(),
                entries: vec![Entry {
                    kind: EntryKind::Choice,
                    key: "a.b.c".to_owned(),
                    factory: Some("0".to_owned()),
                    english: version.to_owned(),
                    portuguese: version.to_owned(),
                }],
            },
            undone: undone
                .iter()
                .map(|v| (*v).to_owned())
                .collect::<BTreeSet<_>>(),
            at: Timestamp::UNIX_EPOCH,
        })));
    }

    fn seen(&self, staff: StaffId) -> Option<String> {
        self.store.changes_seen(staff).unwrap()
    }

    fn see(&self, staff: StaffId, version: &str) {
        let version = version.to_owned();
        self.store
            .see_changes(ChangesSeen { staff, version })
            .unwrap();
    }
}

#[test]
fn going_back_takes_who_saw_the_newer_version_to_the_one_in_use() {
    let library = Library::new();
    let old = library.account("ana");
    library.start("1", &[]);
    assert_eq!(library.seen(old), None, "from before the first photograph");
    let new = library.account("bia");
    assert_eq!(library.seen(new).as_deref(), Some("1"));

    library.start("2", &[]);
    library.see(old, "2");
    library.start("1", &["2"]);
    assert_eq!(library.store.photographed_versions().unwrap(), ["1"]);
    assert_eq!(library.seen(old).as_deref(), Some("1"));
    // A version nobody recorded is not something an account saw.
    library.see(old, "9");
    assert_eq!(library.seen(old).as_deref(), Some("1"));
}

#[test]
fn only_the_newest_versions_stay() {
    let library = Library::new();
    library.start("0", &[]);
    let staff = library.account("ana");
    for version in 1..=KEPT_VERSIONS {
        library.start(&version.to_string(), &[]);
    }
    let kept = library.store.photographed_versions().unwrap();
    assert_eq!(kept.len(), KEPT_VERSIONS);
    assert_eq!(kept.first().map(String::as_str), Some("1"));
    assert_eq!(library.store.photograph("0").unwrap(), None);
    assert_eq!(library.seen(staff), None, "it starts at the oldest kept");
}
