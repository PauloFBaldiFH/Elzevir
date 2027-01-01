// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of a patron (docs/specs/catalog/history.md, section 5): every logged
//! command that touched the patron, a page at a time, newest first. Reading it is an
//! opening of the record, logged before the data leaves the server
//! (docs/specs/circulation/lgpd.md).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::patrons::{Patron, PatronCommand, PatronDeskError};
use elzevir_app::trail::{
    PATRON_RECORD_KINDS, TRAIL_PAGE_SIZE, TrailEntry, TrailPage, TrailReader, What, describe,
};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, StaffPatronTrail, StaffRefusal};
use serde::Deserialize;

use crate::circulation::open;
use crate::patron_batch_change::{Names, PatronBatchHistory};
use crate::patrons::{failed, full_name};
use crate::trail_lines::{Words, desks, voided};
use crate::{AppState, render};

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct TrailQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
}

impl TrailQuery {
    /// The page asked for, from 1.
    pub(crate) fn page(&self) -> usize {
        self.pagina.unwrap_or(1).max(1)
    }
}

/// What the page read: the patron, the page and each line's earlier record.
struct Read {
    patron: Patron,
    page: TrailPage,
    earlier: Vec<Option<TrailEntry>>,
    batches: PatronBatchHistory,
    /// The names of the additional fields, by id.
    fields: BTreeMap<i64, String>,
    /// The branches where the operations were made.
    desks: BTreeMap<i64, String>,
    /// How much each voided credit was of.
    amounts: BTreeMap<i64, elzevir_domain::catalog::Money>,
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
    let batches = state.batches.patrons.clone();
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let actor = session.identity.id;
    let id = PatronId(id);
    let page = query.page();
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
        let fields = patrons.fields()?;
        Ok::<_, PatronDeskError>(Some(Read {
            patron,
            fields: fields
                .into_iter()
                .map(|line| (line.id.0, line.spec.name))
                .collect(),
            amounts: voided(trail.as_ref(), &read.entries).map_err(unavailable)?,
            desks: desks(trail.as_ref(), &read.entries).map_err(unavailable)?,
            page: read,
            earlier,
            batches: batches.map_or_else(
                || Ok(PatronBatchHistory::default()),
                |batches| {
                    PatronBatchHistory::read(batches.as_ref(), id, || {
                        Names::read(&*patrons, &*catalog)
                    })
                },
            )?,
        }))
    })
    .await;
    let t = &state.inner.i18n;
    match read {
        Ok(Ok(Some(read))) => page_of(t, id, page, read),
        Ok(Ok(None)) => gone(t, id),
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The refusal for an anonymized or unknown patron: nothing is shown or logged.
pub(crate) fn gone(t: &I18n, id: PatronId) -> Response {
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
pub(crate) fn unavailable(error: elzevir_app::catalog::CatalogReadError) -> PatronDeskError {
    PatronDeskError::Unavailable(error.0)
}

/// What an entry says in the History of `patron`: a checkout of someone else that returned
/// the Item this patron had says only the return, and names nobody
/// (docs/specs/circulation/desk-exceptions.md, item 31). A checkout that names nobody any
/// more is one of those too: a patron taken off their own checkout leaves its History.
fn for_patron(patron: PatronId, what: What) -> What {
    match what {
        What::Done {
            kind,
            barcode,
            patron: borrower,
            ..
        } if kind == "circ.checkout" && borrower != Some(patron.0) => What::Done {
            kind: "circ.returned_at_checkout".to_owned(),
            barcode,
            patron: None,
            exception: None,
            chosen_due: None,
        },
        what => what,
    }
}

fn page_of(t: &I18n, id: PatronId, page: usize, read: Read) -> Response {
    let Read {
        patron,
        page: trail,
        earlier,
        batches,
        fields,
        desks,
        amounts,
    } = read;
    let pages = trail.total.div_ceil(TRAIL_PAGE_SIZE).max(1);
    // The patron's own History: lines need not name them.
    let words = Words::plain(t)
        .naming_branches(desks)
        .with_amounts(amounts)
        .with_batches(batches.lines(t))
        .naming_patron_fields(fields);
    let lines = trail
        .entries
        .iter()
        .zip(&earlier)
        .map(|(entry, earlier)| {
            words.line(entry, for_patron(id, describe(entry, earlier.as_ref())))
        })
        .collect();
    render(&StaffPatronTrail {
        t,
        name: full_name(&patron.fields.surname, patron.fields.called()),
        cardnumber: patron.fields.cardnumber,
        record: format!("/equipe/leitores/{}", id.0),
        lines,
        total: u64::try_from(trail.total).unwrap_or(u64::MAX),
        page: u64::try_from(page).unwrap_or(u64::MAX),
        pages: u64::try_from(pages).unwrap_or(u64::MAX),
    })
}
