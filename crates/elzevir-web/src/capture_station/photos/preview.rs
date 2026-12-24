// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit field choices for the existing staff approval page.
use super::{AppState, PhotoStation, Photos, ResultFields, access, failed};
use crate::{CaptureRevision, session::capture::PreviewStep};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use elzevir_app::{
    capture_confirmation::CaptureWriter,
    capture_lookup::CaptureCatalog,
    capture_matches::CaptureMatches,
    capture_selection::{Choice, FieldChoices},
    capture_usage::AuditedProposal,
    staff::StaffId,
};
use elzevir_domain::{capture::StatedText, catalog::AgentKind};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

impl AppState {
    /// Enable photo review with one institution's lookup, duplicate reader and writer.
    /// The reader validates images and transcription as in [`Self::with_capture_photos`].
    #[must_use]
    pub fn with_capture_photo_review<C, R>(
        self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
    ) -> Self
    where
        C: CaptureCatalog + CaptureMatches + CaptureWriter + 'static,
        R: Future<Output = ResultFields> + Send + 'static,
    {
        self.photo_review(institution, store, reader, None)
    }

    /// Enable staff review with an additional opt-in reader for missing Work values.
    /// Both readers belong to this institution. The text reader authorizes the
    /// actor, sends only the typed request and returns validated suggestions.
    #[must_use]
    pub fn with_capture_photo_suggestions<C, R, S>(
        self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
        suggest: impl Fn(StaffId, super::GapRequest) -> S + Send + Sync + 'static,
    ) -> Self
    where
        C: CaptureCatalog + CaptureMatches + CaptureWriter + 'static,
        R: Future<Output = ResultFields> + Send + 'static,
        S: Future<Output = super::Suggestion> + Send + 'static,
    {
        self.photo_review(institution, store, reader, Some(suggester(suggest)))
    }

    /// Enable review using the institution's audited photographic reader.
    /// The reader must commit a validated proposal before returning it.
    #[must_use]
    pub fn with_audited_capture_review<C, R>(
        self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
    ) -> Self
    where
        C: CaptureCatalog + CaptureMatches + CaptureWriter + 'static,
        R: Future<Output = ResultFields<AuditedProposal>> + Send + 'static,
    {
        self.photos
            .open_review(institution, Arc::clone(&store), reader);
        self.with_capture_writer(store)
    }

    /// Enable audited capture and opt-in suggestions from this institution.
    /// Both readers return only committed proposals for the current operator.
    #[must_use]
    pub fn with_audited_capture_suggestions<C, R, S>(
        self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
        suggest: impl Fn(StaffId, super::GapRequest) -> S + Send + Sync + 'static,
    ) -> Self
    where
        C: CaptureCatalog + CaptureMatches + CaptureWriter + 'static,
        R: Future<Output = ResultFields<AuditedProposal>> + Send + 'static,
        S: Future<Output = super::Suggestion<AuditedProposal>> + Send + 'static,
    {
        self.photos
            .open_suggestions(institution, Arc::clone(&store), reader, suggest);
        self.with_capture_writer(store)
    }

    fn photo_review<C, R, T: Into<super::Evidence>>(
        self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
        suggest: Option<Box<super::Suggest>>,
    ) -> Self
    where
        C: CaptureCatalog + CaptureMatches + CaptureWriter + 'static,
        R: Future<Output = ResultFields<T>> + Send + 'static,
    {
        self.photos
            .open(institution, Arc::clone(&store), reader, suggest);
        self.with_capture_writer(store)
    }
}

impl PhotoStation {
    /// Opens the station with the institution's audited photographic reader, in place
    /// of the one in service. The reader commits a validated proposal before returning it.
    pub fn open_review<C, R>(
        &self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
    ) where
        C: CaptureCatalog + CaptureMatches + Send + Sync + 'static,
        R: Future<Output = ResultFields<AuditedProposal>> + Send + 'static,
    {
        self.open(institution, store, reader, None);
    }

    /// Opens the station with an audited reader and suggestions of missing fields.
    /// Both return only committed proposals for the current operator.
    pub fn open_suggestions<C, R, S>(
        &self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
        suggest: impl Fn(StaffId, super::GapRequest) -> S + Send + Sync + 'static,
    ) where
        C: CaptureCatalog + CaptureMatches + Send + Sync + 'static,
        R: Future<Output = ResultFields<AuditedProposal>> + Send + 'static,
        S: Future<Output = super::Suggestion<AuditedProposal>> + Send + 'static,
    {
        self.open(institution, store, reader, Some(suggester(suggest)));
    }

    fn open<C, R, T: Into<super::Evidence>>(
        &self,
        institution: [u8; 16],
        store: Arc<C>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
        suggest: Option<Box<super::Suggest>>,
    ) where
        C: CaptureCatalog + CaptureMatches + Send + Sync + 'static,
        R: Future<Output = ResultFields<T>> + Send + 'static,
    {
        let mut photos = Photos::new(institution, Some(Arc::<C>::clone(&store)), reader);
        photos.suggest = suggest;
        photos.matches = Some(store);
        self.put(Some(photos));
    }
}

fn suggester<S, T: Into<super::Evidence>>(
    suggest: impl Fn(StaffId, super::GapRequest) -> S + Send + Sync + 'static,
) -> Box<super::Suggest>
where
    S: Future<Output = super::Suggestion<T>> + Send + 'static,
{
    Box::new(move |actor, request| {
        let result = suggest(actor, request);
        Box::pin(async move { result.await.map(|fields| fields.map(Into::into)) })
    })
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Pick<T> {
    Photograph,
    Edition,
    Suggestion,
    Omit,
    Replace(T),
}

impl<T> From<Pick<T>> for Choice<T> {
    fn from(value: Pick<T>) -> Self {
        match value {
            Pick::Photograph => Self::Photograph,
            Pick::Edition => Self::Edition,
            Pick::Suggestion => Self::Suggestion,
            Pick::Omit => Self::Omit,
            Pick::Replace(v) => Self::Replace(v),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fields {
    title: Pick<String>,
    contributions: Pick<Vec<(AgentKind, String)>>,
    isbns: Pick<Vec<String>>,
    edition: Pick<String>,
    place: Pick<String>,
    publisher: Pick<String>,
    date: Pick<String>,
    extent: Pick<String>,
    series: Pick<String>,
    languages: Pick<Vec<String>>,
}

impl From<Fields> for FieldChoices {
    fn from(f: Fields) -> Self {
        Self {
            title: f.title.into(),
            contributions: f.contributions.into(),
            isbns: f.isbns.into(),
            stated: [
                (StatedText::Edition, f.edition.into()),
                (StatedText::Place, f.place.into()),
                (StatedText::Publisher, f.publisher.into()),
                (StatedText::Date, f.date.into()),
                (StatedText::Extent, f.extent.into()),
                (StatedText::Series, f.series.into()),
            ]
            .into(),
            languages: f.languages.into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Request {
    Choose(Box<Fields>),
    Distinct(String),
}

pub(super) fn ready(key: CaptureRevision) -> Response {
    Json(json!({"url":super::super::url(key)})).into_response()
}

pub(super) async fn prepare(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(key): Path<String>,
    Json(request): Json<Request>,
) -> Result<Response, StatusCode> {
    let (photos, session, active) = access(&state, &headers)?;
    let scope = photos.institution;
    let matches = photos.matches.clone().ok_or(StatusCode::NOT_FOUND)?;
    let key = super::super::parse_id(&key)?;
    let inner = Arc::clone(&state.inner);
    let permit = Arc::clone(&photos.slot)
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let sessions = &inner.sessions;
        match request {
            Request::Choose(fields) => sessions.choose_fields(
                &session,
                &active.csrf,
                scope,
                key,
                *fields,
                matches.as_ref(),
            ),
            Request::Distinct(id) => {
                let decision =
                    super::super::parse_id(&id).map_err(|_| super::CaptureApprovalError::Stale)?;
                sessions.distinct_edition(&session, &active.csrf, scope, key, decision)
            }
        }
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(match result {
        Ok(PreviewStep::Ready(key)) => ready(key),
        Ok(PreviewStep::Matches(decision, snapshot)) => {
            let matches: Vec<_> = snapshot
                .candidates
                .iter()
                .map(|m| json!({"id":m.instance.0.to_string(),"title":m.title}))
                .collect();
            Json(json!({"decision":format!("{:032x}",u128::from_be_bytes(decision)),"matches":matches})).into_response()
        }
        Err(e) => failed(&state.inner.i18n, &e),
    })
}
