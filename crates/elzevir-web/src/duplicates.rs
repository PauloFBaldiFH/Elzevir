// SPDX-License-Identifier: GPL-3.0-or-later
//! The records a new one may repeat, asked before the creation command
//! (docs/specs/catalog/record-creation.md, items 29 to 35).

use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{NewIdentifier, NewInstance, NewRecord};
use elzevir_app::duplicates::{Candidate, Creating, Likeness, Sources, candidates};
use elzevir_domain::catalog::IdentifierKind;
use elzevir_web_templates::{DuplicateView, DuplicatesPanel};
use serde::Serialize;

use crate::AppState;
use crate::editing::family_page;

/// What is being created, owned so the look-up can run off the async thread.
pub(crate) enum Created {
    /// A new family (item 31).
    Family(Box<NewRecord>),
    /// A Work with no Instance, which only a Work repeats
    /// (docs/specs/catalog/copy-cataloging.md, item 27e).
    Work(Box<NewRecord>),
    /// An Instance of a known Work, or a Work beside a stored one (item 30).
    Instance(Box<NewInstance>),
}

/// The 409 answer (item 33).
#[derive(Serialize)]
struct Duplicates {
    duplicates: String,
}

/// The stored records the new one may repeat. A look-up that fails lets the creation go
/// on: the check is a warning and never stands in the way (item 29).
pub(crate) async fn look_up(state: &AppState, created: Created) -> Vec<Candidate> {
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    let index = Arc::clone(&state.inner.opac.index);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let lone = state.lone_works.clone();
    let found = tokio::task::spawn_blocking(move || {
        let sources = Sources {
            listing: &*listing,
            index: &*index,
            catalog: &*catalog,
            lone: lone.as_deref(),
        };
        match &created {
            Created::Family(record) | Created::Work(record) => {
                candidates(sources, Creating::Family(record))
            }
            Created::Instance(instance) => candidates(sources, Creating::Instance(instance)),
        }
    })
    .await;
    match found {
        Ok(Ok(found)) => found,
        // See above: no candidates rather than no record.
        Ok(Err(_)) | Err(_) => Vec::new(),
    }
}

/// The 409 with the panel when the new record may repeat stored ones; `None` lets the
/// command run (item 33).
pub(crate) async fn refused(state: &AppState, created: Created) -> Option<Response> {
    let family = matches!(created, Created::Family(_));
    let found = look_up(state, created).await;
    if found.is_empty() {
        return None;
    }
    let candidates = found
        .into_iter()
        .map(|candidate| view(candidate, family))
        .collect();
    let panel = DuplicatesPanel {
        t: &state.inner.i18n,
        candidates,
    };
    let html = askama::Template::render(&panel).ok()?;
    Some((StatusCode::CONFLICT, Json(Duplicates { duplicates: html })).into_response())
}

fn view(candidate: Candidate, family: bool) -> DuplicateView {
    let detail = [candidate.work.agent.clone(), candidate.date.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    DuplicateView {
        page: page(&candidate),
        title: candidate.title,
        detail: (!detail.is_empty()).then_some(detail),
        // The same ISBN is the same Instance: adding another to its Work would repeat it.
        use_work: (family && candidate.likeness == Likeness::SameTitleAndAuthor)
            .then_some(candidate.work.id.0),
        why_key: match candidate.likeness {
            Likeness::SameIsbn(_) => "duplicates-why-isbn",
            Likeness::SameTitleAndAuthor => "duplicates-why-title",
        },
    }
}

pub(crate) fn page(candidate: &Candidate) -> String {
    family_page(candidate.work.family)
}

/// The stored Instance with this ISBN, as the field names it: its title and family page
/// (item 35).
pub(crate) async fn stored_isbn(state: &AppState, isbn: &str) -> Option<(String, String)> {
    let instance = NewInstance {
        identifiers: vec![NewIdentifier {
            kind: IdentifierKind::Isbn,
            value: isbn.to_owned(),
            qualifier: None,
        }],
        ..NewInstance::default()
    };
    let found = look_up(state, Created::Instance(Box::new(instance))).await;
    let candidate = found.into_iter().next()?;
    let page = page(&candidate);
    Some((candidate.title, page))
}
