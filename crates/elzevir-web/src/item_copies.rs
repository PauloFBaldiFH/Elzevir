// SPDX-License-Identifier: GPL-3.0-or-later
//! The free barcodes for "+N rows" in the Item grid, so the grid never saves a taken one
//! (docs/specs/catalog/item-batches.md, items 34 to 38), counted by the library's barcode
//! format (docs/specs/catalog/automatic-barcodes.md, items 12 and 15).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::item_copies::{CopiesFormat, CopiesRefusal, FreeBarcodesError, free_barcodes};
use elzevir_app::staff::Permission;
use elzevir_domain::barcode::BarcodeRunRefusal;
use elzevir_domain::barcode_format::BarcodePrefix;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::I18n;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::staff::current_session;

/// What the grid asks: the starting barcode and how many copies.
#[derive(Debug, Deserialize)]
pub(crate) struct CopiesQuery {
    /// The starting barcode.
    #[serde(default)]
    de: String,
    /// How many copies; text, so a bad number is refused with its reason.
    #[serde(default)]
    quantos: String,
    /// The new copies' home branch, whose prefix the branch format puts before them;
    /// empty or unknown when the rows have none.
    #[serde(default)]
    biblioteca: String,
}

/// The free barcodes, and what the grid tells about the taken ones.
#[derive(Debug, Serialize)]
struct FreeAnswer {
    barcodes: Vec<String>,
    skipped: usize,
    /// Empty when no barcode was taken.
    message: String,
}

/// A refusal: its name and what the grid shows.
#[derive(Debug, Serialize)]
struct Refused {
    reason: &'static str,
    message: String,
}

/// `GET /equipe/acervo/exemplares/codigos?de=ABC0099&quantos=20&biblioteca=1`: the free
/// barcodes from `de` on (item 36), counted by the library's format with the prefix of the
/// home branch `biblioteca` (automatic-barcodes.md, item 15), for staff who catalogue.
/// 422 with the reason when refused.
pub(crate) async fn free(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CopiesQuery>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let t = &state.inner.i18n;
    let Ok(count) = query.quantos.trim().parse::<usize>() else {
        return refused(t, CopiesRefusal::BadCount);
    };
    let format = match crate::catalog_settings::auto_barcode(&state).await {
        Ok(format) => format,
        Err(response) => return *response,
    };
    let today = crate::circulation::now(&state).date();
    let branch = query.biblioteca.trim().parse::<i64>().ok().map(BranchId);
    let items = Arc::clone(&state.inner.staff_ports.items);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let start = query.de;
    let read = tokio::task::spawn_blocking(move || {
        let prefix = match branch {
            Some(branch) => prefix_of(&catalog.codes()?.barcode_prefixes, branch),
            None => None,
        };
        let rule = CopiesFormat {
            format,
            today,
            prefix,
        };
        free_barcodes(&*items, &start, count, &rule)
    })
    .await;
    match read {
        Ok(Ok(run)) => {
            let message = if run.skipped == 0 {
                String::new()
            } else {
                t.get_numbers(
                    "items-copies-skipped",
                    &[("count", u64::try_from(run.skipped).unwrap_or(u64::MAX))],
                )
            };
            Json(FreeAnswer {
                barcodes: run.barcodes,
                skipped: run.skipped,
                message,
            })
            .into_response()
        }
        Ok(Err(FreeBarcodesError::Refused(refusal))) => refused(t, refusal),
        Ok(Err(FreeBarcodesError::Read(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The prefix of `branch` among the branches that have one.
fn prefix_of(prefixes: &[(BranchId, BarcodePrefix)], branch: BranchId) -> Option<BarcodePrefix> {
    prefixes
        .iter()
        .find(|(id, _)| *id == branch)
        .map(|(_, prefix)| prefix.clone())
}

/// The 422 answer for `refusal`.
fn refused(t: &I18n, refusal: CopiesRefusal) -> Response {
    let reason = match refusal {
        CopiesRefusal::BadStart => "bad-start",
        CopiesRefusal::BadCount => "bad-count",
        CopiesRefusal::NoPrefix => "no-prefix",
        CopiesRefusal::Run(BarcodeRunRefusal::NoNumber) => "no-number",
        CopiesRefusal::Run(BarcodeRunRefusal::TooManyTaken) => "too-many-taken",
    };
    let message = t.get(&format!("items-copies-error-{reason}"));
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(Refused { reason, message }),
    )
        .into_response()
}
