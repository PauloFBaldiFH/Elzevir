// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of a patron (docs/specs/catalog/history.md, section 5): every logged
//! command that touched the patron, a page at a time, newest first. Reading it is an
//! opening of the record, logged before the data leaves the server
//! (docs/specs/circulation/lgpd.md).

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::patrons::{Patron, PatronCommand, PatronDeskError};
use elzevir_app::trail::{
    PATRON_RECORD_KINDS, PartChange, PatronPart, TRAIL_PAGE_SIZE, TrailEntry, TrailPage,
    TrailReader, What, describe,
};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, StaffPatronTrail, StaffRefusal, TrailChange, TrailLine};
use serde::Deserialize;

use crate::circulation::open;
use crate::patrons::{failed, full_name};
use crate::{AppState, render};

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct TrailQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
}

/// What the page read: the patron, the page and each line's earlier record.
struct Read {
    patron: Patron,
    page: TrailPage,
    earlier: Vec<Option<TrailEntry>>,
}

/// `GET /equipe/leitores/{id}/historico`: the patron's History, for staff who may open
/// the record. An anonymized or unknown patron's History is not shown: the page says so.
pub(crate) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, patrons, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(trail) = state.trail.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let actor = session.identity.id;
    let id = PatronId(id);
    let page = query.pagina.unwrap_or(1).max(1);
    let read = tokio::task::spawn_blocking(move || {
        let Some(patron) = patrons.patron(id)? else {
            return Ok(None);
        };
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(id))?;
        let offset = (page - 1).saturating_mul(TRAIL_PAGE_SIZE);
        let read = trail
            .trail(AuditEntity::Patron, id.0, offset, TRAIL_PAGE_SIZE)
            .map_err(unavailable)?;
        let earlier = earlier_records(trail.as_ref(), id, &read.entries)?;
        Ok::<_, PatronDeskError>(Some(Read {
            patron,
            page: read,
            earlier,
        }))
    })
    .await;
    let t = &state.inner.i18n;
    match read {
        Ok(Ok(Some(read))) => page_of(t, id, page, read),
        Ok(Ok(None)) => {
            let number = id.0.to_string();
            let mut response = render(&StaffRefusal {
                t,
                fact: t.get("trail-patron-gone"),
                lines: vec![
                    t.get_with("trail-patron-gone-value", "patron", &number),
                    t.get("trail-patron-gone-source"),
                    t.get("trail-patron-gone-next"),
                ],
            });
            *response.status_mut() = StatusCode::NOT_FOUND;
            response
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// For each change of the record on the page, the whole record before it: the next older
/// one on the page, or the newest before the page.
fn earlier_records(
    trail: &dyn TrailReader,
    patron: PatronId,
    entries: &[TrailEntry],
) -> Result<Vec<Option<TrailEntry>>, PatronDeskError> {
    let record = |entry: &TrailEntry| PATRON_RECORD_KINDS.contains(&entry.kind.as_str());
    entries
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            if entry.kind != "patrons.update" {
                return Ok(None);
            }
            let older = entries.iter().skip(at + 1).find(|older| record(older));
            match older {
                Some(older) => Ok(Some(older.clone())),
                None => trail
                    .latest_before(
                        AuditEntity::Patron,
                        patron.0,
                        entry.seq,
                        &PATRON_RECORD_KINDS,
                    )
                    .map_err(unavailable),
            }
        })
        .collect()
}

/// The store could not read the trail.
fn unavailable(error: elzevir_app::catalog::CatalogReadError) -> PatronDeskError {
    PatronDeskError::Unavailable(error.0)
}

fn page_of(t: &I18n, id: PatronId, page: usize, read: Read) -> Response {
    let Read {
        patron,
        page: trail,
        earlier,
    } = read;
    let pages = trail.total.div_ceil(TRAIL_PAGE_SIZE).max(1);
    let lines = trail
        .entries
        .iter()
        .zip(&earlier)
        .map(|(entry, earlier)| line(t, entry, describe(entry, earlier.as_ref())))
        .collect();
    render(&StaffPatronTrail {
        t,
        name: full_name(&patron.fields.surname, patron.fields.first_name.as_deref()),
        cardnumber: patron.fields.cardnumber,
        record: format!("/equipe/leitores/{}", id.0),
        lines,
        total: u64::try_from(trail.total).unwrap_or(u64::MAX),
        page: u64::try_from(page).unwrap_or(u64::MAX),
        pages: u64::try_from(pages).unwrap_or(u64::MAX),
    })
}

fn line(t: &I18n, entry: &TrailEntry, what: What) -> TrailLine {
    let when = entry.at.as_deref().map_or_else(
        || t.get("history-unknown-time"),
        |at| {
            format!(
                "{} {} UTC",
                at.get(..10).unwrap_or(at),
                at.get(11..16).unwrap_or("")
            )
        },
    );
    let (sentence, changes) = sentence(t, &entry.kind, what);
    TrailLine {
        at: entry.at.clone().unwrap_or_default(),
        when,
        who: entry
            .actor
            .clone()
            .unwrap_or_else(|| t.get("trail-no-account")),
        what: sentence,
        changes,
    }
}

/// The sentence of a command kind, `trail-` and the kind with dashes; "Other change" for a
/// kind this build has no sentence for.
fn sentence(t: &I18n, kind: &str, what: What) -> (String, Vec<TrailChange>) {
    let key = format!("trail-{}", kind.replace(['.', '_'], "-"));
    let known = t.has(&key);
    let said = |texts: &[(&str, &str)]| {
        if known {
            t.get_texts(&key, texts)
        } else {
            t.get("history-other")
        }
    };
    match what {
        What::Done { barcode, .. } => (
            said(&[("barcode", barcode.as_deref().unwrap_or(""))]),
            Vec::new(),
        ),
        What::Turned { on, .. } => (
            said(&[("state", if on { "on" } else { "off" })]),
            Vec::new(),
        ),
        What::Changed(parts) => (
            t.get("trail-patrons-update"),
            parts.iter().map(|part| change(t, part)).collect(),
        ),
        What::ChangedWhole => (t.get("trail-patrons-update-whole"), Vec::new()),
    }
}

fn change(t: &I18n, change: &PartChange) -> TrailChange {
    let blank = |text: &str| {
        if text.is_empty() {
            t.get("trail-blank")
        } else {
            text.to_owned()
        }
    };
    TrailChange {
        part: t.get(part_label(change.part)),
        values: change
            .values
            .as_ref()
            .map(|(was, became)| (blank(was), blank(became))),
    }
}

/// The record's own label for each part.
fn part_label(part: PatronPart) -> &'static str {
    match part {
        PatronPart::CardNumber => "patron-cardnumber",
        PatronPart::Surname => "patron-surname",
        PatronPart::FirstName => "patron-first-name",
        PatronPart::IdNumber => "patron-cpf",
        PatronPart::DateOfBirth => "patron-date-of-birth",
        PatronPart::Email => "patron-email",
        PatronPart::Phone => "patron-phone",
        PatronPart::MobileNumber => "patron-mobile-number",
        PatronPart::Address => "patron-address",
        PatronPart::Branch => "patron-branch",
        PatronPart::Category => "patron-category",
        PatronPart::Enrolled => "patron-enrolled",
        PatronPart::Expires => "patron-expires",
        PatronPart::StaffNote => "patron-staff-note",
        PatronPart::ReadingHistory => "patron-reading-history",
        PatronPart::AdditionalFields => "trail-additional-fields",
    }
}
