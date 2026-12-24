// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily removal of staged import batches past their retention
//! (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage, point 10).
//! The server tries ten minutes after it starts and then every hour, and removes once per
//! day in the library's time zone; a try that cannot open the batches, because a command
//! holds them, is repeated the next hour.

use std::path::Path;
use std::time::SystemTime;

use elzevir_app::tasks::TaskEnd;

use crate::import_config::ImportRetention;
use crate::import_service::remove_expired;
use crate::logging::{self, Event};

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Removes the batches past their retention.
pub(crate) async fn remove(data_dir: &Path, retention: ImportRetention, instance: &str) -> TaskEnd {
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
