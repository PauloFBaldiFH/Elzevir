// SPDX-License-Identifier: GPL-3.0-or-later
//! The branches of the library in the OPAC: where each is, how to reach it and what it says
//! (docs/specs/opac/branches.md, items 10 to 12).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::catalog::{CodeLists, Named};
use elzevir_app::contents::ContentReader;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{BranchLine, OpacBranch, OpacBranches};

use crate::{AppState, render};

/// The page of every branch, and of one under it.
const BRANCHES: &str = "/unidades";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(BRANCHES, get(every))
        .route("/unidades/{id}", get(one))
}

/// The registries, read off the async runtime.
async fn codes(state: &AppState) -> Option<CodeLists> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    tokio::task::spawn_blocking(move || catalog.codes().ok())
        .await
        .ok()
        .flatten()
}

/// The branches the public sees; none when they cannot be read.
pub(crate) async fn public_branches(state: &AppState) -> Vec<Named<BranchId>> {
    codes(state)
        .await
        .map(|codes| codes.public_branches().cloned().collect())
        .unwrap_or_default()
}

/// The branch of a signed-in patron.
pub(crate) async fn branch_of(state: &AppState, patron: PatronId) -> Option<i64> {
    let accounts = state.accounts.clone()?;
    tokio::task::spawn_blocking(move || accounts.home_branch(patron).ok().flatten())
        .await
        .ok()
        .flatten()
        .map(|branch| branch.0)
}

fn line(codes: &CodeLists, branch: &Named<BranchId>) -> BranchLine {
    let contact = codes
        .contacts
        .iter()
        .find(|(id, _)| *id == branch.id)
        .map(|(_, contact)| contact.clone())
        .unwrap_or_default();
    BranchLine {
        id: branch.id.0,
        name: branch.name.clone(),
        address: contact.address,
        dial: contact.phone.as_deref().map(|phone| {
            phone
                .chars()
                .filter(|sign| sign.is_ascii_digit() || *sign == '+')
                .collect()
        }),
        phone: contact.phone,
        email: contact.email,
        // Only an address a browser opens as a page becomes a link.
        site: contact
            .url
            .filter(|url| url.starts_with("https://") || url.starts_with("http://")),
    }
}

/// `GET /unidades`: every branch the public sees; with one alone, its page (item 10).
///
/// Koha: `opac-library.pl`
async fn every(State(state): State<AppState>) -> Response {
    if !state.inner.i18n.portal().branch_pages {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(codes) = codes(&state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let branches: Vec<&Named<BranchId>> = codes.public_branches().collect();
    if let [branch] = branches.as_slice() {
        return page(&state, &codes, branch, true).await;
    }
    render(&OpacBranches {
        t: &state.inner.i18n,
        branches: branches
            .into_iter()
            .map(|branch| line(&codes, branch))
            .collect(),
    })
}

/// `GET /unidades/{id}`: one branch, with its news (item 12).
async fn one(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    if !state.inner.i18n.portal().branch_pages {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(codes) = codes(&state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(branch) = codes.public_branches().find(|branch| branch.id.0 == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let alone = codes.public_branches().count() == 1;
    page(&state, &codes, branch, alone).await
}

async fn page(
    state: &AppState,
    codes: &CodeLists,
    branch: &Named<BranchId>,
    alone: bool,
) -> Response {
    let t = &state.inner.i18n;
    // The news of one branch are for its own patrons, unless the library shows them to all.
    let news = if t.portal().news_of_any_branch {
        let reader = ContentReader::OpacBranch(Some(branch.id));
        crate::contents_shown::news_of(state, reader).await
    } else {
        crate::contents_shown::news_of(state, ContentReader::OpacBranch(None)).await
    };
    render(&OpacBranch {
        t,
        branch: line(codes, branch),
        alone,
        news,
    })
}
