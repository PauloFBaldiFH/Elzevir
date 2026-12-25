// SPDX-License-Identifier: GPL-3.0-or-later
//! How the servers have been answering, on their screen
//! (docs/specs/catalog/copy-cataloging.md, items 21a and 21b).

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use elzevir_app::source_health::{DaySums, Health, KEPT_DAYS, Misconfigured, PauseReason};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::{ServerId, SourceServer};
use elzevir_web_templates::{I18n, ServerHealth, ServerLink};
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};

use super::Port;
use super::testing::millis;
use crate::AppState;

/// The list, and why no search asks some of its servers now.
pub(super) struct Kept {
    pub(super) servers: Vec<SourceServer>,
    pub(super) alone: BTreeMap<ServerId, NoAnswer>,
    /// The addresses that servers said they moved to for good (item 19a).
    pub(super) moved: BTreeMap<ServerId, String>,
}

impl Deref for Kept {
    type Target = [SourceServer];

    fn deref(&self) -> &Self::Target {
        &self.servers
    }
}

impl Kept {
    /// The list of `port`; `None` when it cannot be read.
    pub(super) fn read(port: &Port) -> Option<Self> {
        let servers = port.servers().ok()?;
        let now = Timestamp::now();
        // Without the health, the list still says everything else.
        let health = port.health().unwrap_or_default();
        let alone = health
            .iter()
            .filter_map(|(id, health)| Some((*id, health.leave_alone(now)?)))
            .collect();
        let moved = health
            .into_iter()
            .filter_map(|(id, health)| Some((id, health.moved_to?)))
            .collect();
        Some(Self {
            servers,
            alone,
            moved,
        })
    }
}

/// Why a search leaves a server alone, in the few words of its row.
pub(super) fn note(t: &I18n, why: NoAnswer) -> Option<String> {
    let key = match why {
        NoAnswer::Paused { why, .. } => match why {
            PauseReason::Failures => "sources-alone-failures",
            PauseReason::Blocked => "sources-alone-blocked",
            PauseReason::AskedForLess => "sources-alone-less",
        },
        NoAnswer::Misconfigured(what) => match what {
            Misconfigured::NoAddress => "sources-alone-address",
            Misconfigured::NotListening => "sources-alone-port",
            Misconfigured::Insecure => "sources-alone-certificate",
        },
        _ => return None,
    };
    Some(t.get(key))
}

/// The health of `server` as its page shows it; `None` when it cannot be read.
pub(super) async fn of(state: &AppState, server: ServerId) -> Option<ServerHealth> {
    let port = Arc::clone(state.copying.servers.as_ref()?);
    let (health, days) = tokio::task::spawn_blocking(move || {
        let health = port.health().ok()?.remove(&server).unwrap_or_default();
        Some((health, port.days(server).ok()?))
    })
    .await
    .ok()??;
    let t = &state.inner.i18n;
    let now = Timestamp::now();
    let can_try = state.copying.tester.is_some() && health.leave_alone(now).is_some();
    let oldest = crate::patrons::today(state)
        .checked_sub(KEPT_DAYS.days())
        .unwrap_or(Date::MIN);
    let days: Vec<(Date, DaySums)> = days.into_iter().filter(|(day, _)| *day > oldest).collect();
    let total = days
        .iter()
        .fold(DaySums::default(), |total, (_, day)| total.and(*day));
    Some(ServerHealth {
        standing: standing(state, &health, now, can_try),
        can_try,
        moved: health.moved_to.map(|address| ServerLink {
            url: format!("{}?endereco=novo", super::page_of(server)),
            label: t.get_with("sources-moved", "address", &address),
        }),
        summary: summary(t, &total),
        days: table(t, &days, &total),
    })
}

/// Whether a search asks it, why not, and what to do.
fn standing(state: &AppState, health: &Health, now: Timestamp, can_try: bool) -> Vec<String> {
    let t = &state.inner.i18n;
    let alone = health.leave_alone(now);
    let mut said = vec![alone.map_or_else(
        || t.get("sources-health-asked"),
        |why| crate::draft_station::silence(t, why),
    )];
    if can_try {
        said.push(t.get(match alone {
            Some(NoAnswer::Misconfigured(_)) => "sources-try-fixed",
            _ => "sources-try-hint",
        }));
    }
    if let Some(until) = health.slower_until.filter(|until| *until > now) {
        let zone = state.inner.config.time_zone.clone();
        let when = crate::return_when::moment(t, until.to_zoned(zone).datetime());
        said.push(t.get_with("sources-health-slower", "when", &when));
    }
    said
}

fn summary(t: &I18n, total: &DaySums) -> String {
    let days = ("days", KEPT_DAYS.unsigned_abs());
    if total.asked() == 0 {
        return t.get_numbers("sources-days-none", &[days]);
    }
    let (answered, asked) = (total.answered.into(), total.asked().into());
    t.get_numbers(
        "sources-days-some",
        &[days, ("answered", answered), ("asked", asked)],
    )
}

/// The lines of the table; none when there is no day to show.
fn table(t: &I18n, days: &[(Date, DaySums)], total: &DaySums) -> Vec<(String, Vec<String>)> {
    if days.is_empty() {
        return Vec::new();
    }
    let cells = |sums: &DaySums| {
        let time = sums.usual_time().map_or_else(String::new, |time| {
            t.get_numbers("sources-test-millis", &[("count", millis(time))])
        });
        vec![
            sums.answered.to_string(),
            time,
            sums.no_name.to_string(),
            sums.no_connection.to_string(),
            sums.no_answer.to_string(),
            sums.blocked.to_string(),
            sums.asked_for_less.to_string(),
        ]
    };
    days.iter()
        .map(|(day, sums)| (crate::patrons::shown(t, *day), cells(sums)))
        .chain([(t.get("sources-day-total"), cells(total))])
        .collect()
}
