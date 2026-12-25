// SPDX-License-Identifier: GPL-3.0-or-later
//! The record at an address somebody pasted, joined to the lines of the search
//! (docs/specs/catalog/copy-cataloging.md, items 34 to 34d).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::drafts::SourceOutcome;
use elzevir_app::record_address::{AddressProblem, AtAddress, RecordAddress};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::ServerId;
use elzevir_web_templates::{DraftAnswer, DraftOutcome, I18n};
use serde::Deserialize;

use crate::draft_station::{Answered, cataloguer, in_lines, silence};
use crate::{AppState, render};

/// Stands for the pasted address among the servers of a search, whose numbers start at 1.
const PASTED: ServerId = ServerId(-1);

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
        let found = match drafts.of(staff).record_at(&address)? {
            AtAddress::Found(found) => found,
            nothing => return Some((DraftOutcome::NoResponse(why(&own, &nothing)), None)),
        };
        let from = Answered {
            server: PASTED,
            name: address.host().to_owned(),
            page: 1,
            // Another address takes the place of the one read before it.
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
        let search = drafts.search(&params.search);
        Some(in_lines(&own, &drafts, search.as_deref(), &from, outcome))
    })
    .await;
    match answered {
        Ok(Some((outcome, joined))) => render(&DraftAnswer { t, outcome, joined }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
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
