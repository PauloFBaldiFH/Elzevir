// SPDX-License-Identifier: GPL-3.0-or-later
//! When the server starts, what this version has is recorded once, so that after an update
//! the library reads what changed (docs/specs/operations/what-changed.md, items 1 to 4).

use elzevir_app::commands::WriteCommand;
use elzevir_app::what_changed::{Entry, Photograph, ReleaseHistory as _, to_record};
use elzevir_store::ElzevirStore;
use elzevir_web_templates::I18n;
use jiff::Timestamp;

use crate::logging::{self, Event};

/// Records the running version. A failure only means that the next start tries again: the
/// server opens all the same.
pub(crate) fn record(store: &ElzevirStore, instance: &str) {
    let recorded = match (I18n::english(), I18n::portuguese()) {
        (Ok(english), Ok(portuguese)) => write(
            store,
            env!("CARGO_PKG_VERSION"),
            elzevir_web::release_inventory(&english, &portuguese),
        ),
        _ => None,
    };
    if recorded.is_none() {
        logging::emit(instance, Event::VersionNotRecorded);
    }
}

/// Records `entries` as what `version` has, unless it is already so; `None` when the
/// database refused.
fn write(store: &ElzevirStore, version: &str, entries: Vec<Entry>) -> Option<()> {
    let kept = store.photographed_versions().ok()?;
    let newest = match kept.last() {
        Some(newest) => store.photograph(newest).ok()?,
        None => None,
    };
    let running = Photograph {
        version: version.to_owned(),
        entries,
    };
    let newer = crate::personal_update::newer;
    let Some(ask) = to_record(running, &kept, newest.as_ref(), newer, Timestamp::now()) else {
        return Some(());
    };
    store
        .submit(WriteCommand::Photograph(Box::new(ask)))
        .ok()?
        .wait()
        .ok()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use elzevir_app::what_changed::{EntryKind, compare};
    use elzevir_store::{ElzevirHandler, StoreConfig};

    use super::*;

    fn screens(names: &[&str]) -> Vec<Entry> {
        names
            .iter()
            .map(|name| Entry {
                kind: EntryKind::Screen,
                key: format!("/{name}"),
                factory: None,
                english: (*name).to_owned(),
                portuguese: (*name).to_owned(),
            })
            .collect()
    }

    fn photographs(store: &ElzevirStore) -> i64 {
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FROM audit_log WHERE kind = 'operations.version_started'",
                    [],
                    |row| row.get(0),
                )
            })
            .map_err(|error: rusqlite::Error| error)
            .unwrap()
    }

    /// Between two test versions, one skipped, and back again.
    #[test]
    fn each_version_is_recorded_once_and_going_back_forgets_the_newer() {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("library.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let versions = || store.photographed_versions().unwrap();
        write(&store, "0.1.0-alpha.9", screens(&["a", "old"])).unwrap();
        write(&store, "0.1.0-alpha.9", screens(&["a", "old"])).unwrap();
        assert_eq!(photographs(&store), 1, "an ordinary start writes nothing");

        // Version 10 was never installed: the comparison adds up what it brought.
        write(&store, "0.1.0-alpha.11", screens(&["a", "new"])).unwrap();
        assert_eq!(versions(), ["0.1.0-alpha.9", "0.1.0-alpha.11"]);
        let of = |version| store.photograph(version).unwrap().unwrap().entries;
        let changes = compare(&of("0.1.0-alpha.9"), &of("0.1.0-alpha.11"));
        assert_eq!(changes.added, screens(&["new"]));
        assert_eq!(changes.removed, screens(&["old"]));

        write(&store, "0.1.0-alpha.9", screens(&["a", "old"])).unwrap();
        assert_eq!(versions(), ["0.1.0-alpha.9"]);
        assert_eq!(of("0.1.0-alpha.9"), screens(&["a", "old"]));
    }

    /// The real inventory fits the table, and starting again leaves nothing behind.
    #[test]
    fn the_real_inventory_is_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("library.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        record(&store, "test");
        record(&store, "test");
        assert_eq!(photographs(&store), 1);
        let kept = store
            .photograph(env!("CARGO_PKG_VERSION"))
            .unwrap()
            .unwrap();
        assert!(kept.entries.len() > 300);
    }
}
