// SPDX-License-Identifier: GPL-3.0-or-later
//! What is brought from outside the list of servers, joined to the lines of the search: the
//! record at an address somebody pasted, and the basic record of an ISBN no server had
//! (docs/specs/catalog/copy-cataloging.md, items 34 to 35d).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::basic_records::{BasicIsbn, BasicSource};
use elzevir_app::drafts::{Draft, SourceOutcome};
use elzevir_app::record_address::{AddressProblem, AtAddress, RecordAddress};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::ServerId;
use elzevir_web_templates::{DraftAnswer, DraftOutcome, I18n, JoinedLines};
use serde::Deserialize;

use crate::draft_station::{Answered, Drafts, cataloguer, in_lines, silence};
use crate::{AppState, render};

/// Stands for the pasted address among the servers of a search, whose numbers start at 1.
const PASTED: ServerId = ServerId(-1);
/// Stands for the services asked last.
const LAST: ServerId = ServerId(-2);

/// The query string.
#[derive(Deserialize)]
pub(crate) struct AddressParams {
    #[serde(default)]
    address: String,
    /// The search whose lines the record joins.
    #[serde(default)]
    search: String,
}

/// `GET /equipe/acervo/fontes/endereco`: the record at `address`.
pub(crate) async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<AddressParams>,
) -> Response {
    let Some(drafts) = state.drafts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let staff = match cataloguer(&state, &headers) {
        Ok(operator) => operator.id,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let address = match RecordAddress::new(&params.address) {
        Ok(address) => address,
        Err(why) => {
            let key = match why {
                AddressProblem::NotAnAddress => "draft-address-wrong",
                AddressProblem::Login => "draft-address-login",
            };
            return (StatusCode::UNPROCESSABLE_ENTITY, t.get(key)).into_response();
        }
    };
    let own = state.clone();
    let answered = tokio::task::spawn_blocking(move || {
        Some(match drafts.of(staff).record_at(&address)? {
            AtAddress::Found(found) => {
                let from = (PASTED, address.host().to_owned());
                join(&own, &drafts, &params.search, from, found)
            }
            nothing => silent(why(&own, &nothing)),
        })
    })
    .await;
    match answered {
        Ok(Some((outcome, joined))) => render(&DraftAnswer { t, outcome, joined }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The query string of the last resort.
#[derive(Deserialize)]
pub(crate) struct LastResortParams {
    #[serde(default)]
    isbn: String,
    /// The search whose lines the record joins.
    #[serde(default)]
    search: String,
}

/// `GET /equipe/acervo/fontes/ultimo-recurso`: what Open Library, or Crossref when it has
/// nothing, knows of an ISBN (items 35 to 35d).
pub(crate) async fn last_resort(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<LastResortParams>,
) -> Response {
    let Some(drafts) = state.drafts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let staff = match cataloguer(&state, &headers) {
        Ok(operator) => operator.id,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let Some(isbn) = BasicIsbn::new(&params.isbn) else {
        let wrong = t.get("draft-last-isbn");
        return (StatusCode::UNPROCESSABLE_ENTITY, wrong).into_response();
    };
    let own = state.clone();
    let answered = tokio::task::spawn_blocking(move || {
        let mut said = Vec::new();
        for (source, answer) in drafts.of(staff).basic_records(&isbn) {
            match answer {
                AtAddress::Found(found) => {
                    let name = named(&own.inner.i18n, source);
                    return join(&own, &drafts, &params.search, (LAST, name), found);
                }
                nothing => said.push(format!("{}: {}", source.name(), unknown(&own, &nothing))),
            }
        }
        silent(said.join(" "))
    })
    .await;
    match answered {
        Ok((outcome, joined)) => render(&DraftAnswer { t, outcome, joined }),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The name of `source` in a line, which says that its record is a basic one.
fn named(t: &I18n, source: BasicSource) -> String {
    t.get_with("draft-basic-source", "name", source.name())
}

/// An answer that brought nothing, and says why.
fn silent(why: String) -> (DraftOutcome, Option<JoinedLines>) {
    (DraftOutcome::NoResponse(why), None)
}

/// The answer whose records `found` join the lines of `search`, in place of those the same
/// source had brought.
fn join(
    state: &AppState,
    drafts: &Drafts,
    search: &str,
    (server, name): (ServerId, String),
    found: Vec<Draft>,
) -> (DraftOutcome, Option<JoinedLines>) {
    let from = Answered {
        server,
        name,
        page: 1,
        again: true,
    };
    let outcome = SourceOutcome::Found {
        total: u64::try_from(found.len()).unwrap_or(u64::MAX),
        drafts: found,
        skipped: 0,
        missing: 0,
        kept: None,
        loosened: Vec::new(),
    };
    let search = drafts.search(search);
    in_lines(state, drafts, search.as_deref(), &from, outcome)
}

/// Why a service asked last brought nothing.
fn unknown(state: &AppState, nothing: &AtAddress) -> String {
    match nothing {
        AtAddress::NoRecord | AtAddress::Status(404) => state.inner.i18n.get("draft-last-nothing"),
        other => why(state, other),
    }
}

/// Why no record came, in the operator's words.
fn why(state: &AppState, nothing: &AtAddress) -> String {
    let t: &I18n = &state.inner.i18n;
    match nothing {
        // Here nobody can give the exception a server of the list may have.
        AtAddress::NoResponse(NoAnswer::NotPublic) => t.get("draft-address-not-public"),
        AtAddress::NoResponse(why) => silence(t, *why),
        AtAddress::Status(404 | 410) => t.get("draft-address-gone"),
        AtAddress::Status(status) => {
            t.get_numbers("draft-address-refused", &[("status", u64::from(*status))])
        }
        AtAddress::NoRecord | AtAddress::Found(_) => t.get("draft-address-no-record"),
    }
}
