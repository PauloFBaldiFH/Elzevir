// SPDX-License-Identifier: GPL-3.0-or-later
//! The inventory readings kept on the phone until the server confirms them.

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::api::SyncResult;
use crate::error::AppError;
use crate::files;

const FILE: &str = "inventory_queue.json";

/// One reading of one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryScan {
    /// Says it is the same reading when it is sent twice.
    pub idempotency_key: String,
    /// The barcode, without the spaces around it.
    pub barcode: String,
    /// When it was read.
    pub scanned_at: Timestamp,
    /// The shelf typed on the screen.
    pub shelf_location: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    items: Vec<InventoryScan>,
}

/// What came of a reading.
#[derive(Debug, Serialize)]
pub struct Queued {
    /// `false` when the item was already in the queue.
    pub added: bool,
    /// The whole queue, oldest first.
    pub items: Vec<InventoryScan>,
}

/// The queue file. Every change reads it, changes it and writes it under one
/// lock, so two readings close together cannot erase each other.
pub struct InventoryQueue {
    path: PathBuf,
    file: Mutex<()>,
    sending: Mutex<()>,
}

impl InventoryQueue {
    /// The queue kept in `folder`.
    pub fn new(folder: &Path) -> Self {
        Self {
            path: folder.join(FILE),
            file: Mutex::new(()),
            sending: Mutex::new(()),
        }
    }

    /// The readings waiting, oldest first.
    pub async fn list(&self) -> Result<Vec<InventoryScan>, AppError> {
        let _file = self.file.lock().await;
        Ok(self.load()?.items)
    }

    /// Adds a reading, unless the item is already waiting.
    pub async fn push(
        &self,
        barcode: &str,
        shelf_location: Option<String>,
        now: Timestamp,
    ) -> Result<Queued, AppError> {
        let barcode = barcode.trim();
        if barcode.is_empty() {
            return Err(AppError::EmptyBarcode);
        }
        let _file = self.file.lock().await;
        let mut stored = self.load()?;
        let added = !stored.items.iter().any(|scan| scan.barcode == barcode);
        if added {
            stored.items.push(InventoryScan {
                idempotency_key: Uuid::new_v4().to_string(),
                barcode: barcode.to_owned(),
                scanned_at: now,
                shelf_location: shelf_location
                    .map(|shelf| shelf.trim().to_owned())
                    .filter(|shelf| !shelf.is_empty()),
            });
            self.save(&stored)?;
        }
        Ok(Queued {
            added,
            items: stored.items,
        })
    }

    /// Takes one reading out of the queue.
    pub async fn remove(&self, idempotency_key: &str) -> Result<Vec<InventoryScan>, AppError> {
        self.forget(|scan| scan.idempotency_key == idempotency_key)
            .await
    }

    /// Sends what is waiting and takes out only what was sent. The file is free
    /// while the server answers, so reading may go on.
    pub async fn sync(
        &self,
        send: impl AsyncFnOnce(&[InventoryScan]) -> Result<SyncResult, AppError>,
    ) -> Result<SyncResult, AppError> {
        let _sending = self
            .sending
            .try_lock()
            .map_err(|_| AppError::AlreadySending)?;
        let batch = self.list().await?;
        if batch.is_empty() {
            return Ok(SyncResult::default());
        }
        let result = send(&batch).await?;
        let confirmed = result.accepted.saturating_add(result.duplicates);
        if confirmed < batch.len() {
            // Sending again is safe: each reading keeps its key.
            return Err(AppError::Unconfirmed {
                sent: batch.len(),
                confirmed,
            });
        }
        self.forget(|scan| {
            batch
                .iter()
                .any(|sent| sent.idempotency_key == scan.idempotency_key)
        })
        .await?;
        Ok(result)
    }

    async fn forget(
        &self,
        gone: impl Fn(&InventoryScan) -> bool,
    ) -> Result<Vec<InventoryScan>, AppError> {
        let _file = self.file.lock().await;
        let mut stored = self.load()?;
        stored.items.retain(|scan| !gone(scan));
        self.save(&stored)?;
        Ok(stored.items)
    }

    /// A file that cannot be understood is set aside with another name and
    /// reported once; the next call starts an empty queue.
    fn load(&self) -> Result<Stored, AppError> {
        let Some(content) = files::read(&self.path)? else {
            return Ok(Stored::default());
        };
        if let Ok(stored) = serde_json::from_slice(&content) {
            return Ok(stored);
        }
        let file = format!("inventory_queue.damaged-{}.json", Uuid::new_v4());
        std::fs::rename(&self.path, self.path.with_file_name(&file))?;
        Err(AppError::QueueDamaged { file })
    }

    fn save(&self, stored: &Stored) -> Result<(), AppError> {
        let content = serde_json::to_vec_pretty(stored).map_err(|error| AppError::Storage {
            reason: error.to_string(),
        })?;
        Ok(files::replace(&self.path, &content)?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests may unwrap")]
mod tests {
    use super::*;

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn queue() -> (tempfile::TempDir, InventoryQueue) {
        let folder = tempfile::tempdir().unwrap();
        let queue = InventoryQueue::new(folder.path());
        (folder, queue)
    }

    fn all(batch: &[InventoryScan]) -> SyncResult {
        SyncResult {
            accepted: batch.len(),
            duplicates: 0,
        }
    }

    fn codes(scans: &[InventoryScan]) -> Vec<&str> {
        scans.iter().map(|scan| scan.barcode.as_str()).collect()
    }

    #[tokio::test]
    async fn an_item_waits_once_and_survives_reopening() {
        let (folder, queue) = queue();
        let shelf = Some(" 800 ".to_owned());
        assert!(queue.push(" 101 ", shelf, NOW).await.unwrap().added);
        assert!(!queue.push("101", None, NOW).await.unwrap().added);
        assert_eq!(
            queue.push("  ", None, NOW).await.unwrap_err(),
            AppError::EmptyBarcode
        );
        let again = InventoryQueue::new(folder.path()).list().await.unwrap();
        assert_eq!(codes(&again), ["101"]);
        assert_eq!(again[0].shelf_location.as_deref(), Some("800"));
    }

    #[tokio::test]
    async fn a_book_read_during_the_send_stays() {
        let (_folder, queue) = queue();
        queue.push("101", None, NOW).await.unwrap();
        let sent = queue
            .sync(async |batch| {
                queue.push("102", None, NOW).await?;
                Ok(all(batch))
            })
            .await
            .unwrap();
        assert_eq!(sent.accepted, 1);
        assert_eq!(codes(&queue.list().await.unwrap()), ["102"]);
    }

    #[tokio::test]
    async fn a_failed_or_partial_send_keeps_everything() {
        let (_folder, queue) = queue();
        queue.push("101", None, NOW).await.unwrap();
        queue.push("102", None, NOW).await.unwrap();
        let failed = queue.sync(async |_| Err(AppError::Unreachable)).await;
        assert_eq!(failed.unwrap_err(), AppError::Unreachable);
        let partial = queue
            .sync(async |_| {
                Ok(SyncResult {
                    accepted: 1,
                    duplicates: 0,
                })
            })
            .await;
        assert_eq!(
            partial.unwrap_err(),
            AppError::Unconfirmed {
                sent: 2,
                confirmed: 1
            }
        );
        assert_eq!(codes(&queue.list().await.unwrap()), ["101", "102"]);
    }

    #[tokio::test]
    async fn two_sends_do_not_run_together() {
        let (_folder, queue) = queue();
        queue.push("101", None, NOW).await.unwrap();
        queue
            .sync(async |batch| {
                let second = queue.sync(async |batch| Ok(all(batch))).await;
                assert_eq!(second.unwrap_err(), AppError::AlreadySending);
                Ok(all(batch))
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn one_reading_can_be_taken_out() {
        let (_folder, queue) = queue();
        queue.push("101", None, NOW).await.unwrap();
        let items = queue.push("102", None, NOW).await.unwrap().items;
        let left = queue.remove(&items[0].idempotency_key).await.unwrap();
        assert_eq!(codes(&left), ["102"]);
    }

    #[tokio::test]
    async fn a_damaged_file_is_told_and_kept() {
        let (folder, queue) = queue();
        std::fs::write(folder.path().join(FILE), "{\"items\": [{\"bar").unwrap();
        let AppError::QueueDamaged { file } = queue.push("101", None, NOW).await.unwrap_err()
        else {
            panic!("the damage was not told");
        };
        let kept = std::fs::read_to_string(folder.path().join(file)).unwrap();
        assert!(kept.starts_with("{\"items\""));
        assert!(queue.push("101", None, NOW).await.unwrap().added);
    }

    #[tokio::test]
    async fn the_queue_of_the_first_version_is_read() {
        let (folder, queue) = queue();
        let old = r#"{"items":[{"idempotency_key":"k","barcode":"101",
            "scanned_at":"2026-12-27T19:00:00.123456789Z","shelf_location":null}]}"#;
        std::fs::write(folder.path().join(FILE), old).unwrap();
        assert_eq!(codes(&queue.list().await.unwrap()), ["101"]);
    }
}
