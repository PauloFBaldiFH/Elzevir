// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting for good, together, what is past the period of the bin
//! (docs/specs/catalog/record-bin.md, items 52 to 54).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::bin_purge::{
    BATCHES_PER_REQUEST, DELETIONS_PER_REQUEST, PastPurged, empty_all, purge_all,
};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::record_batches::empty_batch;
use elzevir_app::record_bin::PurgeDeletion;
use elzevir_app::staff::Permission;
use elzevir_domain::bin_period::BinPeriod;
use elzevir_web_templates::BinPastPage;
use jiff::civil::Date;
use serde::Deserialize;

use crate::bin_pages::{purges, what_is_left};
use crate::bin_period::{Past, in_force, past, period_text};
use crate::block_deletion::count;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the page.
pub(crate) const PATH: &str = "/equipe/acervo/lixeira/fora-do-prazo";

/// The session that may delete for good, or the answer to who does not.
fn admitted(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if purges(state, &session) {
        Ok(session)
    } else {
        Err(Box::new(crate::refusal::lacks(&[Permission::PurgeBin])))
    }
}

/// The period, what the bin lists past it, and the deletions of it that can go.
struct Waiting {
    period: BinPeriod,
    past: Option<Past>,
    deletions: Vec<i64>,
}

async fn waiting(state: &AppState) -> Option<Waiting> {
    let period = in_force(state).await?.bin_period_in_force();
    if period == BinPeriod::ForEver {
        return Some(Waiting {
            period,
            past: None,
            deletions: Vec::new(),
        });
    }
    let past = past(state, period).await?;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let until = past.until;
    let deletions = tokio::task::spawn_blocking(move || catalog.past_deletions(until))
        .await
        .ok()?
        .ok()?;
    Some(Waiting {
        period,
        past: Some(past),
        deletions,
    })
}

/// What the last request did, for the page that follows it.
struct Done {
    purged: PastPurged,
    /// It stopped before the end: the writer was busy or storage failed.
    stopped: bool,
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    waiting: &Waiting,
    done: Option<&Done>,
) -> Response {
    let t = &state.inner.i18n;
    let can_go = waiting.deletions.len();
    let listed = waiting.past.map_or(0, |past| past.count);
    let batches = waiting.past.map_or(0, |past| past.batches);
    let numbers = |key: &str, value: usize| t.get_numbers(key, &[("count", count(value))]);
    let some = |key: &str, value: usize| (value > 0).then(|| numbers(key, value));
    render(&BinPastPage {
        t,
        csrf: &session.csrf,
        endpoint: PATH,
        until: waiting
            .past
            .map(|past| past.until.to_string())
            .unwrap_or_default(),
        list: waiting
            .past
            .map_or_else(|| crate::bin_pages::PATH.to_owned(), Past::href),
        period: t.get_with("bin-period-kept", "value", &period_text(t, waiting.period)),
        gone: done.filter(|done| done.purged.deletions > 0).map(|done| {
            t.get_with(
                "bin-purged",
                "counts",
                &what_is_left(t, &done.purged.blocks),
            )
        }),
        needed: done.and_then(|done| some("bin-past-needed", done.purged.needed)),
        stopped: done.is_some_and(|done| done.stopped),
        // Nothing to offer again when all that is left is what another deletion needs.
        offers: can_go > done.map_or(0, |done| done.purged.needed) || batches > 0,
        batches: some("bin-past-batches", batches),
        batch_list: crate::record_batches_done::list_for(state, session),
        emptied: done.and_then(|done| some("bin-past-emptied", done.purged.batches)),
        total: numbers("bin-past-total", can_go),
        most: some(
            "bin-past-slice",
            if can_go > DELETIONS_PER_REQUEST {
                DELETIONS_PER_REQUEST
            } else {
                0
            },
        ),
        described: some("bin-past-description-only", listed.saturating_sub(can_go)),
    })
}

/// `GET /equipe/acervo/lixeira/fora-do-prazo` (item 52).
pub(crate) async fn confirm(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    match waiting(&state).await {
        Some(waiting) => page(&state, &session, &waiting, None),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// What the page posts: the token and the last day it showed.
#[derive(Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    ate: String,
}

/// `POST /equipe/acervo/lixeira/fora-do-prazo`: up to [`DELETIONS_PER_REQUEST`] deletions, the
/// oldest first, each a `catalog.purge_deletion` (item 53).
pub(crate) async fn purge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(confirmed) = fields.ate.parse::<Date>() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // Only what the person confirmed and the period in force now still leaves past it.
    let Some(settings) = in_force(&state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
    let done = match settings.bin_period_in_force().past_until(today) {
        Some(until) => match purge_until(&state, &session, until.min(confirmed)).await {
            Some(done) => done,
            None => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        None => Done {
            purged: PastPurged::default(),
            stopped: false,
        },
    };
    let Some(waiting) = waiting(&state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut answer = page(&state, &session, &waiting, Some(&done));
    if done.stopped {
        *answer.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    }
    answer
}

/// `None` when the bin cannot be read, and nothing went.
async fn purge_until(state: &AppState, session: &ActiveSession, until: Date) -> Option<Done> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let reader = state.batches.records.clone();
    tokio::task::spawn_blocking(move || {
        let deletions = catalog.past_deletions(until).ok()?;
        let batches = match reader {
            Some(reader) => reader.past_batches(until).ok()?,
            None => Vec::new(),
        };
        let (mut purged, mut end) = purge_all(&deletions, DELETIONS_PER_REQUEST, |deletion| {
            match editor.apply(actor, Edit::PurgeDeletion(PurgeDeletion { deletion })) {
                Ok(CatalogOutput::Purged(purged)) => Ok(Ok(purged)),
                Err(EditFailed::Refused(CatalogRefusal::Purge(refusal))) => Ok(Err(refusal)),
                Ok(_) | Err(_) => Err(()),
            }
        });
        if end.is_ok() {
            let now = jiff::Timestamp::now();
            (purged.batches, end) = empty_all(&batches, BATCHES_PER_REQUEST, |batch| {
                empty_batch(batch, now, |command| {
                    match editor.apply(actor, Edit::Batch(Box::new(command))) {
                        Ok(CatalogOutput::Batch(slice)) => Ok(slice),
                        Ok(_) | Err(_) => Err(()),
                    }
                })
            });
        }
        Some(Done {
            purged,
            stopped: end.is_err(),
        })
    })
    .await
    .ok()?
}
