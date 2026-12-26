// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of each title of a reading list against the places of the course, to print
//! (docs/specs/circulation/course-reserves.md, item 26g).

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::courses::Offering;
use elzevir_app::reading_lists::{Copies, Entry, EntryId, EntryKind};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::course_rule::{OfferingId, places_for_each};
use elzevir_web_templates::{CashFact, CopiesPage, CopiesRow, I18n};

use super::words::{days, period};
use super::{Port, counted, list_address, opened, there, with};
use crate::patrons::{shown, today};
use crate::{AppState, render};

/// What the page is drawn from: the course, its period, the titles, their copies, and the
/// records with online access.
struct Read {
    course: String,
    offering: Offering,
    entries: Vec<Entry>,
    copies: BTreeMap<EntryId, Copies>,
    online: BTreeMap<InstanceId, String>,
}

async fn read(state: &AppState, port: &Port, id: OfferingId) -> Result<Read, Box<Response>> {
    let Some(lists) = state.modules.reading_lists().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let read = with(port, move |port| {
        let Some(offering) = port.offering(id)? else {
            return Ok(None);
        };
        let course = port.course(offering.course)?;
        let (entries, copies) = (lists.entries(id)?, lists.copies(id)?);
        Ok(course.map(|course| (course.details.title(), offering, entries, copies)))
    });
    let (course, offering, entries, copies) = there(read.await)?;
    let instances: Vec<InstanceId> = entries
        .iter()
        .flat_map(|entry| entry.editions.iter().copied())
        .collect();
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    let online = tokio::task::spawn_blocking(move || catalog.online_access(&instances)).await;
    // A page that said "not online" for a reading that failed would tell the board a lie.
    let Ok(Ok(online)) = online else {
        return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
    };
    Ok(Read {
        course,
        offering,
        entries,
        copies,
        online,
    })
}

/// `GET /equipe/circulacao/cursos/ofertas/{offering}/vagas`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (_, port) = match opened(&state, &headers, None) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = OfferingId(number);
    let read = match read(&state, &port, id).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let details = &read.offering.details;
    let of = |kind: EntryKind| {
        let of_kind = read.entries.iter().filter(|one| one.details.kind == kind);
        let rows: Vec<CopiesRow> = of_kind.map(|one| row(t, &read, one)).collect();
        rows
    };
    let kinds = [
        (t.get("reading-list-basic"), of(EntryKind::Basic)),
        (
            t.get("reading-list-complementary"),
            of(EntryKind::Complementary),
        ),
    ];
    let summary = kinds
        .iter()
        .map(|(kind, rows)| CashFact {
            label: kind.clone(),
            value: summed(t, rows),
        })
        .collect();
    render(&CopiesPage {
        t,
        title: format!("{} · {}", read.course, period(t, details)),
        back: list_address(id),
        days: days(t, details.first, details.last),
        places: details
            .places
            .map(|places| t.get_numbers("courses-copies-places", &[("count", u64::from(places))])),
        on: t.get_with("courses-copies-on", "date", &shown(t, today(&state))),
        summary,
        kinds,
    })
}

/// How many titles of a kind there are, and how many have neither a copy nor online access.
fn summed(t: &I18n, rows: &[CopiesRow]) -> String {
    let missing = rows.iter().filter(|row| row.missing).count();
    let total = counted(t, "reading-list-total", rows.len());
    if missing == 0 {
        total
    } else {
        format!(
            "{total}; {}",
            counted(t, "courses-copies-missing-total", missing)
        )
    }
}

fn row(t: &I18n, read: &Read, entry: &Entry) -> CopiesRow {
    let copies = read.copies.get(&entry.id).copied().unwrap_or_default();
    let online = entry
        .editions
        .iter()
        .any(|edition| read.online.contains_key(edition));
    let each = read
        .offering
        .details
        .places
        .and_then(|places| places_for_each(places, copies.lendable));
    CopiesRow {
        title: entry.title.clone(),
        copies: copies.lendable,
        aside: copies.aside,
        apart: (copies.apart > 0)
            .then(|| t.get_numbers("courses-copies-apart", &[("count", copies.apart)])),
        online,
        each,
        missing: copies.lendable == 0 && !online,
    }
}
