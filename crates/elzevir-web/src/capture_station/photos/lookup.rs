// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare one photographed ISBN without accepting bibliographic input from the client.

use super::{AppState, access, failed};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use elzevir_app::capture_lookup::{CaptureLookup, IsbnEvidence, SourceCandidate};
use elzevir_app::drafts::{SourceOutcome, SourceResult};
use elzevir_web_templates::I18n;
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) async fn check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, position)): Path<(String, usize)>,
) -> Result<Response, StatusCode> {
    let (photos, session, active) = access(&state, &headers)?;
    let id = super::super::parse_id(&id)?;
    let catalog = photos.catalog.clone().ok_or(StatusCode::NOT_FOUND)?;
    let institution = photos.institution;
    let inner = Arc::clone(&state.inner);
    let permit = Arc::clone(&photos.slot)
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    // A disconnected browser cannot cancel blocking source I/O or free its slot early.
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let sources = state.drafts.as_ref().map(|drafts| drafts.port());
        inner.sessions.lookup_reading(
            &session,
            &active.csrf,
            institution,
            id,
            position,
            (catalog.as_ref(), sources),
        )
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let t = &state.inner.i18n;
    Ok(match result {
        Ok(page) => Json(summary(t, page.candidates())).into_response(),
        Err(e) => failed(t, &e),
    })
}

fn summary(t: &I18n, page: &CaptureLookup) -> Value {
    let local: Vec<_> = page
        .local
        .records
        .iter()
        .map(|item| json!({"id": item.instance.0.to_string(), "title": item.title}))
        .collect();
    let sources: Vec<_> = page
        .sources
        .iter()
        .map(|result| source(t, result))
        .collect();
    json!({"isbn": page.isbn, "local": local, "more": page.local.has_more, "sources": sources})
}

fn source(t: &I18n, result: &SourceResult<SourceCandidate>) -> Value {
    let name = &result.source;
    match &result.outcome {
        SourceOutcome::NoResponse => json!({"name": name, "status": t.get("draft-no-response")}),
        SourceOutcome::Refused(_) => {
            json!({"name": name, "status": t.get("capture-source-refused")})
        }
        SourceOutcome::Found {
            total,
            drafts,
            skipped,
        } => {
            let records: Vec<_> = drafts
                .iter()
                .map(|candidate| {
                    let record = &candidate.summary;
                    let evidence = t.get(match candidate.evidence {
                        IsbnEvidence::Exact => "capture-isbn-exact",
                        IsbnEvidence::Different => "capture-isbn-different",
                        IsbnEvidence::Unverified => "capture-isbn-unverified",
                    });
                    json!({"title":record.title, "author":record.author, "edition":record.edition,
                    "publication":record.publication, "isbns":record.isbns, "evidence": evidence})
                })
                .collect();
            json!({"name":name, "status":t.get_numbers("draft-found", &[("total", *total)]),
                "skipped":skipped, "records":records})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::drafts::DraftSummary;

    #[test]
    fn source_summaries_keep_the_evidence_and_exclude_internal_values() {
        let t = I18n::english().unwrap();
        let drafts = [
            IsbnEvidence::Exact,
            IsbnEvidence::Different,
            IsbnEvidence::Unverified,
        ]
        .into_iter()
        .map(|evidence| SourceCandidate {
            origin: "private origin".into(),
            summary: DraftSummary {
                title: "<title>".into(),
                edition: Some("First".into()),
                isbns: vec!["0-306-40615-2".into()],
                ..DraftSummary::default()
            },
            description: None,
            evidence,
        })
        .collect();
        let page = source(
            &t,
            &SourceResult {
                source: "North".into(),
                outcome: SourceOutcome::Found {
                    total: 24,
                    skipped: 2,
                    drafts,
                },
            },
        );
        assert_eq!(page["skipped"], 2);
        assert_eq!(page["records"][0]["isbns"][0], "0-306-40615-2");
        assert_eq!(page["records"][0]["evidence"], "Matching ISBN");
        assert_eq!(page["records"][1]["evidence"], "Different ISBN");
        assert_eq!(page["records"][2]["evidence"], "Unverified ISBN");
        assert!(!page.to_string().contains("private"));
    }
}
