// SPDX-License-Identifier: GPL-3.0-or-later
//! The check that the database is whole: once a day by itself (docs/specs/operations/tasks.md,
//! item 24a), and for a moment when the diagnostics ask (diagnostics.md, item 4).

use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use elzevir_app::failures::FailureCause;
use elzevir_app::tasks::TaskEnd;
use elzevir_store::{ElzevirStore, HasCause};
use tokio::sync::watch::Receiver;

use crate::health::Integrity;
use crate::logging;

/// How long the daily check may read: a database of many gigabytes on a slow disk.
const LIMIT: Duration = Duration::from_hours(1);

/// The daily check. A server that closes stops it. What is damaged is what the run had to
/// leave, so that it is told apart from a check that did not get to its end.
pub(crate) async fn run(
    store: &Arc<ElzevirStore>,
    closing: Receiver<bool>,
    instance: &str,
) -> TaskEnd {
    let store = Arc::clone(store);
    let read = move || check(&store, LIMIT, move || *closing.borrow());
    match tokio::task::spawn_blocking(read).await {
        Ok(Integrity::Ok) => TaskEnd::done(1),
        Ok(Integrity::Failed) => {
            logging::database_check(instance, true);
            TaskEnd::done(0).leaving(1)
        }
        Ok(Integrity::Unknown) | Err(_) => {
            logging::database_check(instance, false);
            TaskEnd::FAILED
        }
    }
}

/// Reads the database with one of its readers until the first damage, for `limit` at most
/// and while nobody asks it to `stop`.
pub(crate) fn check(
    store: &ElzevirStore,
    limit: Duration,
    stop: impl Fn() -> bool + Send + 'static,
) -> Integrity {
    let read = store.readers().read_with_hooks(|connection| {
        let started = Instant::now();
        let interrupted = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(true));
        let (over, checking) = (Arc::clone(&interrupted), Arc::clone(&active));
        let watch = move || {
            let expired =
                checking.load(Ordering::Relaxed) && (started.elapsed() >= limit || stop());
            over.store(expired, Ordering::Relaxed);
            expired
        };
        if connection.progress_handler(1000, Some(watch)).is_err() {
            active.store(false, Ordering::Relaxed);
            return Ok(Integrity::Unknown);
        }
        let result =
            connection.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0));
        // Even if removing a hook fails, it must not interrupt a future borrower.
        active.store(false, Ordering::Relaxed);
        let restored = connection.progress_handler(0, None::<fn() -> bool>).is_ok();
        if !restored || interrupted.load(Ordering::Relaxed) {
            return Ok(Integrity::Unknown);
        }
        Ok::<_, Infallible>(match result {
            Ok(message) if message == "ok" => Integrity::Ok,
            Ok(_) => Integrity::Failed,
            // It can be damaged so that not even the check runs. Any other reason, such as
            // no memory, says nothing of the database.
            Err(error) => match error.cause() {
                Some(FailureCause::DatabaseDamaged | FailureCause::DiskError) => Integrity::Failed,
                _ => Integrity::Unknown,
            },
        })
    });
    read.unwrap_or_else(|never| match never {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek as _, SeekFrom, Write as _};

    fn open(path: &std::path::Path) -> ElzevirStore {
        let config = elzevir_store::StoreConfig::default();
        ElzevirStore::open(path, &config, elzevir_store::ElzevirHandler).unwrap()
    }

    #[test]
    fn a_damaged_page_is_found_and_a_check_cut_short_says_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("elzevir.db");
        let store = open(&path);
        assert_eq!(check(&store, LIMIT, || false), Integrity::Ok);
        assert_eq!(check(&store, Duration::ZERO, || false), Integrity::Unknown);
        assert_eq!(check(&store, LIMIT, || true), Integrity::Unknown);
        store.shutdown().unwrap();
        let (page, size): (u32, u32) = rusqlite::Connection::open(&path)
            .and_then(|db| {
                db.query_row(
                    "SELECT rootpage, page_size FROM sqlite_schema, pragma_page_size
                     WHERE name = 'audit_log'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })
            .unwrap();
        let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        let noise = vec![0xA5; usize::try_from(size).unwrap()];
        file.seek(SeekFrom::Start(u64::from(page - 1) * u64::from(size)))
            .unwrap();
        file.write_all(&noise).unwrap();
        // The library still opens, which is why nobody would know.
        assert_eq!(check(&open(&path), LIMIT, || false), Integrity::Failed);
    }
}
