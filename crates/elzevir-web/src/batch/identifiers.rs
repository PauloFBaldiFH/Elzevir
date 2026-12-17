// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff review of the selected families' identifiers.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use elzevir_app::batch::identifiers::{self, Finding, Issue, ReviewError};
use elzevir_app::editing::{Edit, IssnReview};
use elzevir_app::listing::FamilyHead;
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::I18n;
use serde_json::{Value, json};

use crate::{AppState, editing};

fn check_directory(state: &AppState, operator: &StaffIdentity) -> Result<(), StatusCode> {
    let account = state
        .inner
        .staff
        .by_login(&operator.login)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .ok_or(StatusCode::FORBIDDEN)?;
    if account.active
        && account.id == operator.id
        && account.login == operator.login
        && [Permission::StaffInterface, Permission::Cataloguing]
            .iter()
            .all(|&right| operator.can(right) && account.permissions.contains(&right))
    {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

pub(crate) async fn review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(names): Json<Vec<String>>,
) -> Result<impl IntoResponse, StatusCode> {
    let session = editing::authorize(&state, &headers)?;
    let operator = session.identity.clone();
    let source = state.clone();
    let result = tokio::task::spawn_blocking(move || {
        check_directory(&source, &operator)?;
        let result = identifiers::review(
            source.inner.staff_ports.listing.as_ref(),
            source.inner.opac.catalog.as_ref(),
            &names,
        )
        .map_err(|error| match error {
            ReviewError::Invalid => StatusCode::BAD_REQUEST,
            ReviewError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ReviewError::Stale => StatusCode::CONFLICT,
            ReviewError::Catalog(_) => StatusCode::SERVICE_UNAVAILABLE,
        })?;
        check_directory(&source, &operator)?;
        Ok::<_, StatusCode>(result)
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)??;
    if editing::authorize(&state, &headers)?.identity != session.identity {
        return Err(StatusCode::FORBIDDEN);
    }
    let t = &state.inner.i18n;
    let summary = t.get_texts(
        "identifier-review-summary",
        &[
            ("instances", &result.instances.to_string()),
            ("checked", &result.checked.to_string()),
            ("findings", &result.findings.len().to_string()),
        ],
    );
    let rows: Vec<_> = result
        .findings
        .iter()
        .map(|finding| row(t, finding))
        .collect();
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({
            "summary": summary, "instances": result.instances, "checked": result.checked, "findings": rows
        })),
    ))
}

fn row(t: &I18n, finding: &Finding) -> Value {
    let comparison = |key, entered: &str, expected: char, candidate: &str| {
        t.get_texts(
            key,
            &[
                ("entered", entered),
                ("expected", &expected.to_string()),
                ("candidate", candidate),
            ],
        )
    };
    let message = match &finding.issue {
        Issue::Isbn(None) => t.get("edit-error-isbn"),
        Issue::Isbn(Some(isbn)) => comparison(
            "edit-isbn-review",
            &isbn.entered,
            isbn.expected,
            &isbn.candidate,
        ),
        Issue::Issn(IssnReview::Placeholder) => t.get("edit-issn-placeholder"),
        Issue::Issn(IssnReview::Mismatch {
            entered,
            expected,
            candidate,
        }) => comparison("edit-issn-review", entered, *expected, candidate),
        Issue::Issn(IssnReview::Invalid | IssnReview::Clear) => t.get("edit-error-issn"),
    };
    let key = &finding.family.sort_key;
    let href = match finding.family.head {
        FamilyHead::Work(work) => editing::family_page(key, work),
        FamilyHead::Hub(hub) => editing::hub_page(key, hub),
    };
    let instance = finding.instance.0.to_string();
    let version = finding.version.to_string();
    let label = row_label(t, &instance, &version, finding.position);
    let correctable = matches!(
        finding.issue,
        Issue::Isbn(Some(_)) | Issue::Issn(IssnReview::Mismatch { .. })
    );
    json!({"correctable": correctable, "title": finding.title, "instance": instance, "version": version,
        "position": finding.position, "href": href, "label": label, "message": message})
}

fn row_label(t: &I18n, instance: &str, version: &str, position: usize) -> String {
    t.get_texts(
        "identifier-review-row",
        &[
            ("instance", instance),
            ("version", version),
            ("position", &position.to_string()),
        ],
    )
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Transcription {
    instance: String,
    version: String,
    position: usize,
    value: String,
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Proposal {
    Preview(Transcription),
    Batch { rows: Vec<Transcription> },
    Reject { token: String },
    Approve { token: String },
}

enum Decision {
    Preview(Value),
    Reject,
    Approve(Vec<identifiers::Correction>),
}

pub(crate) async fn proposal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<Proposal>,
) -> Result<axum::response::Response, StatusCode> {
    use crate::staff::{SESSION_COOKIE, cookie};
    use StatusCode as Status;

    let session = editing::authorize(&state, &headers)?;
    let id = cookie(&headers, SESSION_COOKIE).ok_or(Status::UNAUTHORIZED)?;
    let operator = session.identity.clone();
    let source = state.clone();
    let approve = matches!(request, Proposal::Approve { .. });
    let decision = tokio::task::spawn_blocking(move || {
        check_directory(&source, &operator)?;
        match request {
            Proposal::Preview(row) => preview(&source, &operator, &id, vec![row], true),
            Proposal::Batch { rows } => preview(&source, &operator, &id, rows, false),
            Proposal::Reject { token } | Proposal::Approve { token } => {
                let change = source
                    .inner
                    .sessions
                    .with_correction(&id, &operator, |slot| {
                        if slot
                            .as_ref()
                            .is_some_and(|(key, _)| crate::security::tokens_match(key, &token))
                        {
                            slot.take().map(|(_, change)| change)
                        } else {
                            None
                        }
                    })
                    .ok_or(Status::FORBIDDEN)?
                    .ok_or(Status::CONFLICT)?;
                let now = jiff::Timestamp::now().as_second();
                if change.iter().any(|row| row.expires <= now) {
                    return Err(Status::CONFLICT);
                }
                Ok(if approve {
                    Decision::Approve(change)
                } else {
                    Decision::Reject
                })
            }
        }
    })
    .await
    .map_err(|_| Status::SERVICE_UNAVAILABLE)??;
    if editing::authorize(&state, &headers)?.identity != session.identity {
        return Err(Status::FORBIDDEN);
    }
    let reply = match decision {
        Decision::Preview(preview) => Json(preview).into_response(),
        Decision::Approve(mut changes) => {
            let edit = if changes.len() == 1 {
                Edit::ConfirmIdentifier(Box::new(changes.pop().ok_or(Status::CONFLICT)?))
            } else {
                Edit::ConfirmIdentifiers(changes)
            };
            editing::apply(&state, &session, edit).await
        }
        Decision::Reject => Status::NO_CONTENT.into_response(),
    };
    Ok(([(header::CACHE_CONTROL, "private, no-store")], reply).into_response())
}

fn preview(
    state: &AppState,
    operator: &StaffIdentity,
    id: &str,
    rows: Vec<Transcription>,
    singleton: bool,
) -> Result<Decision, StatusCode> {
    use StatusCode as Status;
    if !(1..=identifiers::MAX_CORRECTIONS).contains(&rows.len()) {
        return Err(Status::UNPROCESSABLE_ENTITY);
    }
    let t = &state.inner.i18n;
    let expires = jiff::Timestamp::now().as_second() + 600;
    let mut changes = Vec::with_capacity(rows.len());
    let mut comparisons = Vec::with_capacity(rows.len());
    for row in rows {
        let instance = InstanceId(row.instance.parse().map_err(|_| Status::BAD_REQUEST)?);
        let view = state
            .inner
            .opac
            .catalog
            .instance(instance)
            .map_err(|_| Status::SERVICE_UNAVAILABLE)?
            .ok_or(Status::CONFLICT)?;
        if view.id != instance || view.version.to_string() != row.version {
            return Err(Status::CONFLICT);
        }
        let change =
            identifiers::Correction::prepare(&view, row.position, &row.value, operator.id, expires)
                .ok_or(Status::UNPROCESSABLE_ENTITY)?;
        let label = row_label(t, &instance.0.to_string(), &row.version, row.position);
        comparisons.push(json!({
            "title": view.title.chars().take(180).collect::<String>(), "label": label,
            "scheme": t.get(crate::record_fields::identifier_key(change.kind)),
            "before": change.before, "after": change.after
        }));
        changes.push(change);
    }
    if !identifiers::valid_selection(&changes) {
        return Err(Status::UNPROCESSABLE_ENTITY);
    }
    check_directory(state, operator)?;
    let token = crate::security::random_token().map_err(|_| Status::SERVICE_UNAVAILABLE)?;
    let preview = if singleton {
        let change = changes.first().ok_or(Status::UNPROCESSABLE_ENTITY)?;
        json!({"before":change.before,"after":change.after,"token":token})
    } else {
        let summary = t.get_texts(
            "identifier-comparison",
            &[("count", &changes.len().to_string())],
        );
        json!({"rows":comparisons,"summary":summary,"token":token})
    };
    state
        .inner
        .sessions
        .with_correction(id, operator, |slot| {
            *slot = Some((token, changes));
        })
        .ok_or(Status::FORBIDDEN)?;
    Ok(Decision::Preview(preview))
}
