// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily removal of staged import batches past their retention
//! (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage, point 10).
//! The server tries ten minutes after it starts and then every hour, and removes once per
//! day in the library's time zone; a try that cannot open the batches, because a command
//! holds them, is repeated the next hour.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use elzevir_app::tasks::{Task, TaskEnd};
use jiff::tz::TimeZone;

use crate::import_config::ImportRetention;
use crate::import_service::remove_expired;
use crate::logging::{self, Event};
use crate::task_runs::Tasks;

/// How long after the start the first try waits.
const FIRST: Duration = Duration::from_mins(10);
/// How long between tries.
const EVERY: Duration = Duration::from_hours(1);

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Removes the batches past their retention.
async fn remove(data_dir: &Path, retention: ImportRetention, instance: &str) -> TaskEnd {
    let directory = data_dir.to_owned();
    let removal = tokio::task::spawn_blocking(move || {
        remove_expired(&directory, retention, SystemTime::now())
    })
    .await;
    if let Ok(Ok(removal)) = removal {
        let counts = [removal.removed, removal.busy, removal.failed].map(count);
        logging::emit(instance, Event::ImportBatchesExpired(Some(counts)));
        TaskEnd::done(counts[0]).leaving(counts[1].saturating_add(counts[2]))
    } else {
        logging::emit(instance, Event::ImportBatchesExpired(None));
        TaskEnd::FAILED
    }
}

/// Tries the removal ten minutes after the start and then every hour until `shutdown`
/// turns true; once a day's removal ran, the day's later tries do nothing.
pub(crate) async fn run(
    tasks: Tasks,
    data_dir: PathBuf,
    (retention, time_zone): (ImportRetention, TimeZone),
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let mut wait = FIRST;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        wait = EVERY;
        let at = jiff::Timestamp::now().to_zoned(time_zone.clone());
        let removed = remove(&data_dir, retention, &instance);
        tasks.run(Task::ImportBatches, &at, removed).await;
    }
}
