// SPDX-License-Identifier: GPL-3.0-or-later
//! Readiness only, on a separate loopback listener. No administrative commands.

use axum::{Json, extract::State, http::StatusCode};
use elzevir_app::system_health::{IndexName, Remade};
use elzevir_domain::catalog::InstanceId;
use elzevir_store::ElzevirStore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::logging::{self, Event};

/// A component's last observed state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Check {
    Starting,
    Ok,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Integrity {
    Ok,
    Failed,
    Unknown,
}

/// Versioned, bounded health response; never includes paths or user data.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Report {
    pub(crate) schema: u8,
    pub(crate) instance: String,
    pub(crate) pid: u32,
    pub(crate) version: String,
    pub(crate) uptime_seconds: u64,
    pub(crate) database: Check,
    pub(crate) indexer: Check,
}

impl Report {
    pub(crate) fn healthy(&self) -> bool {
        self.database == Check::Ok && self.indexer == Check::Ok
    }
}

/// The most records kept for the health page; the log has them all.
const MAX_UNHARVESTED: usize = 1_000;

pub(crate) struct Probe {
    instance: String,
    store: Arc<ElzevirStore>,
    started: Instant,
    indexer: Mutex<Option<(Check, Instant)>>,
    remade: OnceLock<Vec<(IndexName, Remade)>>,
    unharvested: Mutex<BTreeSet<InstanceId>>,
    inspections: Arc<tokio::sync::Semaphore>,
    integrity_checks: Arc<tokio::sync::Semaphore>,
}

impl Probe {
    pub(crate) fn new(store: Arc<ElzevirStore>) -> Result<Self, String> {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| "cannot generate instance identity")?;
        let instance = format!("{:032x}", u128::from_be_bytes(bytes));
        Ok(Self {
            instance,
            store,
            started: Instant::now(),
            indexer: Mutex::new(None),
            remade: OnceLock::new(),
            unharvested: Mutex::new(BTreeSet::new()),
            inspections: Arc::new(tokio::sync::Semaphore::new(4)),
            integrity_checks: Arc::new(tokio::sync::Semaphore::new(1)),
        })
    }

    pub(crate) fn instance(&self) -> &str {
        &self.instance
    }

    /// Keeps, and logs, the indexes made again as this server started.
    pub(crate) fn remade(&self, indexes: Vec<(IndexName, Remade)>) {
        for (index, why) in &indexes {
            let event = Event::IndexRemade {
                index: index.code(),
                cause: match why {
                    Remade::Damaged => "damaged",
                    Remade::Ahead => "ahead",
                },
            };
            logging::emit(&self.instance, event);
        }
        // Said once, at the start; a second time would change nothing.
        self.remade.set(indexes).ok();
    }

    /// The indexes made again as this server started.
    pub(crate) fn indexes_remade(&self) -> Vec<(IndexName, Remade)> {
        self.remade.get().cloned().unwrap_or_default()
    }

    /// Keeps the records a harvest had to leave out, up to [`MAX_UNHARVESTED`].
    pub(crate) fn not_harvested(&self, records: &[i64]) {
        // What the health page only reports never stops an answer.
        if let Ok(mut kept) = self.unharvested.lock() {
            for record in records {
                if kept.len() == MAX_UNHARVESTED {
                    break;
                }
                kept.insert(InstanceId(*record));
            }
        }
    }

    /// The records harvests had to leave out since this server started, without those that
    /// no longer are `still` so.
    pub(crate) fn unharvested(&self, still: impl Fn(InstanceId) -> bool) -> Vec<InstanceId> {
        let kept = self
            .unharvested
            .lock()
            .map(|kept| kept.clone())
            .unwrap_or_default();
        let (left, gone): (Vec<_>, Vec<_>) = kept.into_iter().partition(|record| still(*record));
        if let Ok(mut kept) = self.unharvested.lock() {
            kept.retain(|record| !gone.contains(record));
        }
        left
    }

    pub(crate) fn indexed(&self, success: bool) {
        // A poisoned observation is reported as failed, never recovered as healthy.
        if let Ok(mut observation) = self.indexer.lock() {
            *observation = Some((
                if success { Check::Ok } else { Check::Failed },
                Instant::now(),
            ));
        }
    }

    /// Whether the last try to put the changes in the index failed.
    pub(crate) fn index_failed(&self) -> bool {
        self.indexer.lock().map_or(true, |observation| {
            matches!(*observation, Some((Check::Failed, _)))
        })
    }

    fn report(&self, database: Check) -> Report {
        let indexer = self.indexer.lock().map_or(Check::Failed, |observation| {
            index_state(*observation, Instant::now())
        });
        Report {
            schema: 1,
            instance: self.instance.clone(),
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            uptime_seconds: self.started.elapsed().as_secs(),
            database,
            indexer,
        }
    }

    fn inspect(&self) -> Report {
        let database = self
            .store
            .readers()
            .read(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) = 3 FROM sqlite_schema
                 WHERE type = 'table'
                   AND name IN ('staff_accounts', 'audit_log', 'effect_outbox')",
                    [],
                    |row| row.get::<_, bool>(0),
                )
            })
            .is_ok_and(|ready| ready);
        self.report(if database { Check::Ok } else { Check::Failed })
    }

    pub(crate) async fn snapshot(self: &Arc<Self>) -> Report {
        let Ok(permit) = Arc::clone(&self.inspections).try_acquire_owned() else {
            return self.report(Check::Failed);
        };
        let worker = Arc::clone(self);
        match tokio::task::spawn_blocking(move || {
            // Keep the permit inside the worker even if its caller cancels.
            let _permit = permit;
            worker.inspect()
        })
        .await
        {
            Ok(report) => report,
            Err(_) => self.report(Check::Failed),
        }
    }
    pub(crate) async fn integrity(self: &Arc<Self>) -> Integrity {
        let Ok(permit) = Arc::clone(&self.integrity_checks).try_acquire_owned() else {
            return Integrity::Unknown;
        };
        let probe = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            // Cancellation must not release the concurrency bound before SQLite finishes.
            let _permit = permit;
            crate::database_check::check(&probe.store, Duration::from_secs(1), || false)
        })
        .await
        .unwrap_or(Integrity::Unknown)
    }
}

fn index_state(observation: Option<(Check, Instant)>, now: Instant) -> Check {
    match observation {
        None => Check::Starting,
        Some((_, at)) if now.saturating_duration_since(at) > Duration::from_secs(5) => {
            Check::Failed
        }
        Some((state, _)) => state,
    }
}

pub(crate) async fn endpoint(State(probe): State<Arc<Probe>>) -> impl axum::response::IntoResponse {
    let report = probe.snapshot().await;
    (
        if report.healthy() {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(report),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn explicit_integrity_is_bounded_and_leaves_readers_usable() {
        let root = tempfile::tempdir().unwrap();
        let data = crate::open_store(root.path()).unwrap();
        let probe = Arc::new(Probe::new(Arc::new(data.store)).unwrap());
        let busy = Arc::clone(&probe.integrity_checks)
            .try_acquire_owned()
            .unwrap();
        assert_eq!(probe.integrity().await, Integrity::Unknown);
        drop(busy);
        assert_eq!(probe.integrity().await, Integrity::Ok);
        assert_eq!(probe.integrity().await, Integrity::Ok);
        assert_eq!(probe.snapshot().await.database, Check::Ok);
    }

    #[tokio::test]
    async fn inspection_pressure_is_bounded_and_recovers_when_capacity_returns() {
        let root = tempfile::tempdir().unwrap();
        let data = crate::open_store(root.path()).unwrap();
        let probe = Arc::new(Probe::new(Arc::new(data.store)).unwrap());
        probe.indexed(true);
        let busy = Arc::clone(&probe.inspections)
            .try_acquire_many_owned(4)
            .unwrap();
        assert!(!probe.snapshot().await.healthy());
        drop(busy);
        assert!(probe.snapshot().await.healthy());
    }

    #[test]
    fn a_record_left_out_of_a_harvest_is_kept_once_while_it_still_is() {
        let root = tempfile::tempdir().unwrap();
        let data = crate::open_store(root.path()).unwrap();
        let probe = Probe::new(Arc::new(data.store)).unwrap();
        probe.not_harvested(&[7, 3]);
        probe.not_harvested(&[3]);
        assert_eq!(probe.unharvested(|_| true), [3, 7].map(InstanceId));
        assert_eq!(probe.unharvested(|record| record.0 == 7), [InstanceId(7)]);
        assert_eq!(probe.unharvested(|_| true), [InstanceId(7)]);

        let many: Vec<i64> = (1..=2_000).collect();
        probe.not_harvested(&many);
        assert_eq!(probe.unharvested(|_| true).len(), MAX_UNHARVESTED);
    }

    #[test]
    fn stale_or_failed_indexer_is_not_healthy() {
        let at = Instant::now();
        assert_eq!(index_state(None, at), Check::Starting);
        assert_eq!(index_state(Some((Check::Ok, at)), at), Check::Ok);
        assert_eq!(index_state(Some((Check::Failed, at)), at), Check::Failed);
        assert_eq!(
            index_state(Some((Check::Ok, at)), at + Duration::from_secs(6)),
            Check::Failed
        );
    }

    #[test]
    fn a_failed_database_is_not_ready_even_with_a_fresh_indexer() {
        let root = tempfile::tempdir().unwrap();
        let data = crate::open_store(root.path()).unwrap();
        let probe = Probe::new(Arc::new(data.store)).unwrap();
        probe.indexed(true);
        assert!(probe.inspect().healthy());
        assert!(!probe.report(Check::Failed).healthy());
    }

    #[tokio::test]
    async fn http_readiness_requires_a_successful_cycle_and_recovers_from_failure() {
        use axum::response::IntoResponse;
        use http_body_util::BodyExt as _;

        let root = tempfile::tempdir().unwrap();
        let data = crate::open_store(root.path()).unwrap();
        let probe = Arc::new(Probe::new(Arc::new(data.store)).unwrap());
        for (cycle, expected, state) in [
            (None, StatusCode::SERVICE_UNAVAILABLE, "starting"),
            (Some(false), StatusCode::SERVICE_UNAVAILABLE, "failed"),
            (Some(true), StatusCode::OK, "ok"),
        ] {
            if let Some(success) = cycle {
                probe.indexed(success);
            }
            let response = endpoint(State(Arc::clone(&probe))).await.into_response();
            assert_eq!(response.status(), expected);
            assert_eq!(response.headers()["cache-control"], "no-store");
            let body = response.into_body().collect().await.unwrap().to_bytes();
            let report: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(report["database"], "ok");
            assert_eq!(report["indexer"], state);
        }
    }
}
