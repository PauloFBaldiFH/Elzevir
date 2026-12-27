// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desktop window asks before it sends its journal, and before it erases it
//! (docs/specs/circulation/offline.md, items 55 to 58). It writes nothing: the file goes by
//! the same form as any other, and a person confirms it.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use super::{failed, opened, with};
use crate::AppState;
use crate::active_branch::branches;

/// Characters of a digest.
const DIGEST: usize = 64;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    /// The digest of the file the window may have sent already.
    resumo: String,
}

/// A branch where the desk may have been.
#[derive(Serialize)]
struct Branch {
    id: i64,
    name: String,
    /// Whether the session is at it.
    selected: bool,
}

#[derive(Serialize)]
struct Ready {
    /// What the form of the file asks for, as on the page.
    csrf: String,
    branches: Vec<Branch>,
    /// Whether the library has the file asked about.
    received: bool,
}

/// `GET /equipe/circulacao/offline/janela?resumo=`.
pub(super) async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let received = if asked.resumo.len() == DIGEST {
        match with(&desks, move |port| port.was_received(&asked.resumo)).await {
            Ok(received) => received,
            Err(error) => return failed(&error),
        }
    } else {
        false
    };
    let branches = branches(&state, &session)
        .await
        .into_iter()
        .map(|branch| Branch {
            id: branch.id,
            name: branch.name,
            selected: branch.selected,
        })
        .collect();
    let ready = Ready {
        csrf: session.csrf.clone(),
        branches,
        received,
    };
    ([(header::CACHE_CONTROL, "no-store")], Json(ready)).into_response()
}
