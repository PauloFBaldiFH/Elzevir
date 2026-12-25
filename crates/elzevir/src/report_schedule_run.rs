// SPDX-License-Identifier: GPL-3.0-or-later
//! The round of the reports on a schedule (docs/specs/operations/reports.md, "Reports on a
//! schedule"), which the server looks for every minute. Koha: `C4::Scheduler`, which hands
//! them to the `at` daemon.

use elzevir_app::tasks::TaskEnd;
use elzevir_web::{AppState, ScheduledRound, run_scheduled_reports};

use crate::logging::{self, Event};

/// Runs what is due, and delivers what it gave.
pub(crate) async fn round(state: &AppState, instance: &str) -> TaskEnd {
    let Ok(round) = run_scheduled_reports(state).await else {
        logging::emit(instance, Event::ReportsScheduled(None));
        return TaskEnd::FAILED;
    };
    let ScheduledRound {
        kept,
        stopped,
        delivered,
        refused,
    } = round;
    if round != ScheduledRound::default() {
        let counts = [kept, stopped, delivered, refused];
        logging::emit(instance, Event::ReportsScheduled(Some(counts)));
    }
    TaskEnd::done(kept + delivered).leaving(stopped + refused)
}
