// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports on a schedule (docs/specs/operations/reports.md, "Reports on a schedule"). The
//! server looks every minute for one whose day and time came. Koha: `C4::Scheduler`, which
//! hands them to the `at` daemon.

use std::time::Duration;

use elzevir_web::{AppState, ScheduledRound, run_scheduled_reports};

use crate::logging::{self, Event};

/// How long after the start the first look waits: a day missed runs as soon as the server is
/// back.
const FIRST: Duration = Duration::from_secs(5);
/// How long between looks.
const EVERY: Duration = Duration::from_mins(1);

/// Runs what is due every minute until `shutdown` turns true. A round that takes longer than
/// that delays the next one.
pub(crate) async fn run(
    state: AppState,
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
        match run_scheduled_reports(&state).await {
            Ok(round) if round == ScheduledRound::default() => {}
            Ok(ScheduledRound {
                kept,
                stopped,
                delivered,
                refused,
            }) => {
                let counts = [kept, stopped, delivered, refused];
                logging::emit(&instance, Event::ReportsScheduled(Some(counts)));
            }
            Err(_) => logging::emit(&instance, Event::ReportsScheduled(None)),
        }
    }
}
