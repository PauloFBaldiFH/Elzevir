// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff review of the selected families' identifiers.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use elzevir_app::batch::identifiers::{self, Finding, Issue, ReviewError};
use elzevir_app::editing::IssnReview;
use elzevir_app::listing::FamilyHead;
use elzevir_app::staff::Permission;
use elzevir_web_templates::I18n;
use serde_json::{Value, json};

use crate::{AppState, editing};

pub(crate) async fn review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(names): Json<Vec<String>>,
) -> Result<impl IntoResponse, StatusCode> {
    let session = editing::authorize(&state, &headers)?;
    let operator = session.identity.clone();
    let source = state.clone();
    let result = tokio::task::spawn_blocking(move || {
        let check = || {
            let account = source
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
        };
        check()?;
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
        check()?;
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
    let label = t.get_texts(
        "identifier-review-row",
        &[
            ("instance", &instance),
            ("version", &version),
            ("position", &finding.position.to_string()),
        ],
    );
    json!({"title": finding.title, "instance": instance, "version": version,
        "position": finding.position, "href": href, "label": label, "message": message})
}
