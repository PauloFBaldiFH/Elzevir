// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff selection from one server-held ISBN page. No catalog write or source query.

use super::{AppState, access, contributors, failed};
use crate::concepts::language_names;
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use elzevir_app::capture_lookup::PhotographicLookup;
use elzevir_app::capture_review::{CaptureReview, EditionOrigin, FieldStatus, ReviewError};
use elzevir_app::catalog::CatalogReader;
use elzevir_domain::capture::{CaptureFields, StatedText};
use elzevir_web_templates::I18n;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Selection {
    Local { position: usize },
    Source { source: usize, position: usize },
}

impl Selection {
    fn review(
        self,
        page: &PhotographicLookup,
        reader: &dyn CatalogReader,
    ) -> Result<CaptureReview, ReviewError> {
        match self {
            Self::Local { position } => {
                let record = page
                    .candidates()
                    .local
                    .records
                    .get(position)
                    .ok_or(ReviewError::Unavailable)?;
                page.review_local(record.instance, reader)
            }
            Self::Source { source, position } => page.review_source(source, position),
        }
    }
}

pub(super) async fn compare(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(key): Path<String>,
    Json(selection): Json<Selection>,
) -> Result<Response, StatusCode> {
    let (photos, session, active) = access(&state, &headers)?;
    let institution = photos.institution;
    let enabled = photos.matches.is_some();
    let key = super::super::parse_id(&key)?;
    let inner = Arc::clone(&state.inner);
    let permit = Arc::clone(&photos.slot)
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let current = || {
            inner
                .sessions
                .lookup_page(&session, &active.csrf, institution, key)
        };
        let page = current()?;
        let review = selection.review(&page, inner.opac.catalog.as_ref());
        // The staff grant or the reading can disappear during the local read.
        current()?;
        let review = review.map(Arc::new);
        let comparison = match &review {
            Ok(r) if enabled => Some(inner.sessions.keep_comparison(
                &session,
                &active.csrf,
                institution,
                key,
                Arc::clone(r),
            )?),
            _ => None,
        };
        Ok((review, comparison))
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let t = &state.inner.i18n;
    match result {
        Ok((Ok(review), key)) => {
            let mut result = comparison(t, &review, key);
            if photos.suggest.is_some()
                && key.is_some()
                && let Some(gap) = review.gap_request()
                && let Value::Object(fields) = &mut result
            {
                fields.insert("suggest".into(), json!(gap.isbn()));
            }
            Ok(Json(result).into_response())
        }
        Ok((Err(ReviewError::Catalog(_)), _)) => Err(StatusCode::SERVICE_UNAVAILABLE),
        Ok((Err(_), _)) => Err(StatusCode::UNPROCESSABLE_ENTITY),
        Err(e) => Ok(failed(t, &e)),
    }
}

/// The name of a stated text on the screen.
pub(crate) const fn stated_label(text: StatedText) -> &'static str {
    match text {
        StatedText::Edition => "staff-fields-edition",
        StatedText::Place => "staff-fields-place",
        StatedText::Publisher => "staff-fields-publisher",
        StatedText::Date => "staff-fields-date",
        StatedText::Extent => "staff-fields-extent",
        StatedText::Series => "staff-fields-series",
    }
}

fn field(
    t: &I18n,
    (property, name): (&str, &str),
    status: FieldStatus,
    photo: &[String],
    edition: &[String],
) -> Value {
    let key = match status {
        FieldStatus::Missing => "capture-both-missing",
        FieldStatus::PhotographOnly => "capture-photo-only",
        FieldStatus::EditionOnly => "capture-edition-only",
        FieldStatus::Agrees => "capture-agrees",
        FieldStatus::NeedsReview => "capture-needs-review",
    };
    json!({"property": property, "name": t.get(name), "status": t.get(key),
        "differs": status == FieldStatus::NeedsReview, "photo": photo, "edition": edition})
}

fn comparison(t: &I18n, review: &CaptureReview, key: Option<[u8; 16]>) -> Value {
    let origin = match &review.origin {
        EditionOrigin::Local(id, _) => format!("{} #{}", t.get("capture-local"), id.0),
        EditionOrigin::Draft { origin, .. } => origin.clone(),
    };
    let photo = &review.photograph;
    let edition = &review.edition;
    let mut fields = vec![
        field(
            t,
            ("title", "draft-title"),
            review.title,
            photo.work_title.as_slice(),
            edition.work_title.as_slice(),
        ),
        field(
            t,
            ("contributions", "staff-fields-contributions"),
            review.contributions,
            &contributors(t, photo),
            &contributors(t, edition),
        ),
        field(
            t,
            ("isbns", "draft-isbn"),
            review.isbns,
            &photo.isbns,
            &edition.isbns,
        ),
    ];
    let mut later = |mut field: Value, suggested: bool| {
        // Nothing to decide when neither side has a value, and a value that the model
        // judged is not one that the page states.
        if let Value::Object(field) = &mut field {
            field.insert("optional".into(), json!(true));
            field.insert("suggested".into(), json!(suggested));
        }
        fields.push(field);
    };
    for (text, status) in &review.stated {
        let values = |fields: &CaptureFields| fields.observed(*text).cloned();
        later(
            field(
                t,
                (text.name(), stated_label(*text)),
                *status,
                values(photo).as_slice(),
                values(edition).as_slice(),
            ),
            false,
        );
    }
    later(
        field(
            t,
            ("languages", "staff-fields-languages"),
            review.languages,
            &language_names(t, &photo.languages),
            &language_names(t, &edition.languages),
        ),
        true,
    );
    let Some(key) = key else {
        return json!({"origin":origin, "fields":fields});
    };
    let kinds: Vec<_> = elzevir_domain::catalog::AgentKind::ALL
        .iter()
        .map(|&kind| (kind, t.get(crate::record_fields::agent_key(kind))))
        .collect();
    let languages: Vec<_> = crate::concepts::languages(t, &photo.languages)
        .into_iter()
        .map(|option| (option.value, option.label))
        .collect();
    json!({"origin":origin, "fields":fields,"kinds":kinds,"languages":languages,
        "comparison":format!("{:032x}",u128::from_be_bytes(key))})
}

pub(super) async fn suggest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(key): Path<String>,
    _empty: axum::body::Bytes,
) -> Result<Response, StatusCode> {
    let (photos, session, active) = access(&state, &headers)?;
    let ask = photos.suggest.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let key = super::super::parse_id(&key)?;
    let _slot = photos
        .slot
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let result = state
        .inner
        .sessions
        .suggest_fields(&session, &active.csrf, photos.institution, key, |request| {
            ask(active.identity.id, request)
        })
        .await;
    let t = &state.inner.i18n;
    Ok(match result {
        Ok(fields) => Json(json!({
            "title": fields.work_title.as_slice(),
            "contributions": contributors(t, &fields),
        }))
        .into_response(),
        Err(e) => failed(t, &e),
    })
}
