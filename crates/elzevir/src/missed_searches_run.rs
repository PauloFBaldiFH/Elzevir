// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the counts of the searches without a result
//! (docs/specs/opac/searches-without-result.md, items 9 to 11): every quarter of an hour
//! when there is something to write, and once more when the server stops. A server that is
//! cut off loses the counts since the last time.

use std::sync::Arc;
use std::time::Duration;

use elzevir_app::catalog_settings::CatalogSettingsStore as _;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::missed_searches::{
    KeepMissedSearches, MissedSearchBook, MissedSearchCommand, MissedSearches,
};
use elzevir_store::ElzevirStore;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::logging::{self, Event};

/// How long between two writes.
const EVERY: Duration = Duration::from_mins(15);

/// What writes the counts of one institution.
#[derive(Clone)]
pub(crate) struct Keeper {
    store: Arc<ElzevirStore>,
    missed: Arc<MissedSearches>,
    zone: TimeZone,
    instance: String,
}

impl Keeper {
    /// What the pages of `state` count goes to `store`.
    pub(crate) fn new(
        store: &Arc<ElzevirStore>,
        state: &elzevir_web::AppState,
        loaded: &crate::config::Loaded,
        instance: &str,
    ) -> Self {
        Self {
            store: Arc::clone(store),
            missed: state.missed_searches(),
            zone: loaded.time_zone.clone(),
            instance: instance.to_owned(),
        }
    }

    /// Writes what waits as the server stops, and lets the store go.
    pub(crate) fn finish(self) {
        self.keep_now();
    }

    /// Writes what waits; a failure is logged, and the counts wait for the next time.
    fn keep_now(&self) {
        let today = Timestamp::now().to_zoned(self.zone.clone()).date();
        if !keep(&self.store, &self.missed, today) {
            logging::emit(&self.instance, Event::MissedSearchesNotKept);
        }
    }

    /// Writes every quarter of an hour until `shutdown` turns true.
    pub(crate) async fn run(self, mut shutdown: tokio::sync::watch::Receiver<bool>) {
        loop {
            tokio::select! {
                () = tokio::time::sleep(EVERY) => {}
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        return;
                    }
                }
            }
            let keeper = self.clone();
            // The write logs its own failure; a task that panicked loses this turn's counts.
            drop(tokio::task::spawn_blocking(move || keeper.keep_now()).await);
        }
    }
}

/// Writes the counts and deletes the days past their period, when there is either; says
/// whether nothing was left undone.
fn keep(store: &ElzevirStore, missed: &MissedSearches, today: Date) -> bool {
    let mut counts = missed.take();
    let (Ok(settings), Ok(oldest)) = (store.catalog_settings(), store.oldest_missed_day()) else {
        missed.put_back(counts);
        return false;
    };
    let before = settings.missed_days_in_force().first_day(today);
    // Counted before the library chose a shorter period, or none.
    counts.retain(|count| count.day >= before);
    let past = oldest.is_some_and(|day| day < before);
    if counts.is_empty() && !past {
        return true;
    }
    let command = KeepMissedSearches {
        counts: counts.clone(),
        before,
    };
    let written = store
        .submit(WriteCommand::MissedSearches(MissedSearchCommand::Keep(
            command,
        )))
        .is_ok_and(|pending| matches!(pending.wait(), Ok(WriteOutput::MissedSearchesKept)));
    if !written {
        missed.put_back(counts);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};
    use elzevir_app::missed_searches::{KeptDays, MissedCount};
    use jiff::civil::date;

    #[test]
    fn it_writes_only_when_there_is_something_and_deletes_what_is_past() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        let runs = || -> i64 {
            rusqlite::Connection::open(&path)
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM audit_log WHERE kind = 'opac.keep_missed_searches'",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };
        let missed = MissedSearches::default();
        let today = date(2026, 12, 24);
        assert!(keep(&store, &missed, today));
        assert_eq!(runs(), 0, "nothing to write, no line in the log");

        let count = |day, searches| MissedCount {
            day,
            term: "a fictional title".to_owned(),
            searches,
        };
        missed.put_back(vec![count(today, 2)]);
        assert!(keep(&store, &missed, today));
        assert_eq!(runs(), 1);
        assert_eq!(missed.take(), []);
        assert_eq!(store.oldest_missed_day().unwrap(), Some(today));

        // Half a year later the day goes, with nothing new to count.
        let later = date(2027, 6, 22);
        assert!(keep(&store, &missed, later));
        assert_eq!(runs(), 1, "the last day of its period");
        assert!(keep(&store, &missed, later.tomorrow().unwrap()));
        assert_eq!(store.oldest_missed_day().unwrap(), None);
        assert_eq!(runs(), 2);

        // A library that keeps nothing writes nothing, and what it had goes.
        missed.put_back(vec![count(later, 2)]);
        assert!(keep(&store, &missed, later));
        store
            .submit(WriteCommand::CatalogSettings(
                CatalogSettingsCommand::MigrateKohaChoice(CatalogChoice::MissedSearchDays(
                    KeptDays::new(0),
                )),
            ))
            .unwrap()
            .wait()
            .unwrap();
        missed.put_back(vec![count(later, 5)]);
        assert!(keep(&store, &missed, later));
        assert_eq!(store.oldest_missed_day().unwrap(), None);
        assert_eq!(runs(), 4);
        missed.put_back(vec![count(later, 5)]);
        assert!(keep(&store, &missed, later));
        assert_eq!((runs(), missed.take()), (4, Vec::new()));
    }
}
