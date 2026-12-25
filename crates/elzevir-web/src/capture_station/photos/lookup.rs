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
use std::mem::size_of_val;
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
        let sources = state
            .drafts
            .as_ref()
            .map(|drafts| drafts.of(active.identity.id));
        let page = Arc::new(inner.sessions.lookup_reading(
            &session,
            &active.csrf,
            institution,
            id,
            position,
            (catalog.as_ref(), sources.as_deref()),
        )?);
        if !fits_session(page.candidates()) {
            return Err(super::CaptureApprovalError::Unavailable);
        }
        let key =
            inner
                .sessions
                .keep_page(&session, &active.csrf, institution, id, Arc::clone(&page))?;
        Ok((key, page))
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let t = &state.inner.i18n;
    Ok(match result {
        Ok((key, page)) => Json(summary(t, key, page.candidates())).into_response(),
        Err(e) => failed(t, &e),
    })
}

// Account for the strings and their entries, including data omitted from the JSON.
fn fits_session(page: &CaptureLookup) -> bool {
    fn strings(values: &[String]) -> usize {
        size_of_val(values) + values.iter().map(String::capacity).sum::<usize>()
    }

    let mut bytes = page.isbn.capacity();
    for local in &page.local.records {
        bytes += size_of_val(local) + local.title.capacity();
    }
    for source in &page.sources {
        bytes += size_of_val(source) + source.source.capacity();
        match &source.outcome {
            SourceOutcome::NoResponse(_) => (),
            SourceOutcome::Refused(message) => bytes += message.capacity(),
            SourceOutcome::Found { drafts, .. } => {
                for draft in drafts {
                    let s = &draft.summary;
                    bytes += size_of_val(draft) + draft.origin.capacity() + s.title.capacity();
                    bytes += [&s.author, &s.edition, &s.publication]
                        .into_iter()
                        .flatten()
                        .map(String::capacity)
                        .sum::<usize>();
                    bytes += strings(&s.isbns);
                    if let Some(fields) = &draft.description {
                        bytes += fields.work_title.as_ref().map_or(0, String::capacity);
                        bytes += strings(&fields.isbns);
                        bytes += size_of_val(fields.contributions.as_slice())
                            + fields
                                .contributions
                                .iter()
                                .map(|(_, name)| name.capacity())
                                .sum::<usize>();
                    }
                }
            }
        }
    }
    bytes <= 1024 * 1024
}

fn summary(t: &I18n, key: [u8; 16], page: &CaptureLookup) -> Value {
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
    json!({"page":format!("{:032x}", u128::from_be_bytes(key)), "isbn": page.isbn, "local": local, "more": page.local.has_more, "sources": sources})
}

fn source(t: &I18n, result: &SourceResult<SourceCandidate>) -> Value {
    let name = &result.source;
    match &result.outcome {
        SourceOutcome::NoResponse(why) => {
            json!({"name": name, "status": crate::draft_station::silence(t, *why)})
        }
        SourceOutcome::Refused(_) => {
            json!({"name": name, "status": t.get("capture-source-refused")})
        }
        SourceOutcome::Found {
            total,
            drafts,
            skipped,
            missing,
            ..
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
                    "publication":record.publication, "isbns":record.isbns, "evidence": evidence,
                    "selectable": candidate.description.is_some()})
                })
                .collect();
            json!({"name":name, "status":t.get_numbers("draft-found", &[("total", *total)]),
                "skipped":skipped, "missing":missing, "records":records})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::capture_lookup::LocalCandidates;
    use elzevir_app::drafts::DraftSummary;

    #[test]
    fn oversized_pages_cannot_stay_in_a_staff_session() {
        let mut page = CaptureLookup {
            isbn: "9780306406157".into(),
            local: LocalCandidates::default(),
            sources: vec![],
        };
        assert!(fits_session(&page));
        page.sources.push(SourceResult {
            source: "North".into(),
            outcome: SourceOutcome::Refused("x".repeat(1024 * 1024)),
        });
        assert!(!fits_session(&page));
    }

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
                    kept: None,
                    loosened: Vec::new(),
                    total: 24,
                    skipped: 2,
                    missing: 3,
                    drafts,
                },
            },
        );
        assert_eq!(page["skipped"], 2);
        assert_eq!(page["missing"], 3);
        assert_eq!(page["records"][0]["isbns"][0], "0-306-40615-2");
        assert_eq!(page["records"][0]["evidence"], "Matching ISBN");
        assert_eq!(page["records"][1]["evidence"], "Different ISBN");
        assert_eq!(page["records"][2]["evidence"], "Unverified ISBN");
        assert!(!page.to_string().contains("private"));
    }
}
