// SPDX-License-Identifier: GPL-3.0-or-later
//! `/oai`: the OAI-PMH repository of the public catalog (docs/specs/opac/oai-pmh.md).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::oai::{OaiCatalog, OaiSetStore, OaiSettings, SetFinder, SetReader, respond};
use elzevir_app::search::{SearchError, SearchIndex, SearchScope};
use elzevir_domain::catalog::InstanceId;

use crate::AppState;
use crate::opac::SearchParams;

/// The most bytes the arguments of a request may carry (item 3).
const MAX_FORM: usize = 8 * 1024;

/// What the log says of one request (item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaiEvent {
    /// The verb, when it was one.
    pub verb: Option<&'static str>,
    /// The format asked for.
    pub format: Option<&'static str>,
    /// `answered`, an OAI error code or `unavailable`.
    pub outcome: &'static str,
    /// How many records or headers went out.
    pub records: usize,
    /// Records whose MARC could not be written, left out of the response.
    pub broken: Vec<i64>,
    /// Why the sets could not be read again; the answer then has them as last read.
    pub sets_unread: Option<String>,
}

/// The repository: its records, its settings and where its log goes.
#[derive(Clone)]
pub struct OaiRepository {
    /// The records.
    pub catalog: Arc<dyn OaiCatalog>,
    /// The records written in each set.
    pub sets: Arc<dyn OaiSetStore>,
    /// Reads the sets again when the catalog changed (item 11d).
    pub reader: Arc<SetReader>,
    /// `[oai]`, checked.
    pub settings: Arc<OaiSettings>,
    /// The log.
    pub log: Arc<dyn Fn(OaiEvent) + Send + Sync>,
}

/// Finds the records of a set as the public's search does (item 11a).
struct OpacFinder {
    index: Arc<dyn SearchIndex>,
    /// Whether the institution has a repository of deposits.
    repository: bool,
}

impl SetFinder for OpacFinder {
    fn cursor(&self) -> Result<i64, SearchError> {
        self.index.cursor()
    }

    fn find(&self, search: &str) -> Result<Option<Vec<InstanceId>>, SearchError> {
        let Some(params) = SearchParams::of_set(search, self.repository) else {
            return Ok(None);
        };
        self.index
            .matching(&params.set_query(), SearchScope::Public)
            .map(Some)
    }
}

/// `GET /oai`.
pub(crate) async fn get(
    State(state): State<AppState>,
    Query(arguments): Query<Vec<(String, String)>>,
) -> Response {
    answer(&state, arguments).await
}

/// `POST /oai`, with the arguments as a form.
pub(crate) async fn post(
    State(state): State<AppState>,
    Form(arguments): Form<Vec<(String, String)>>,
) -> Response {
    answer(&state, arguments).await
}

async fn answer(state: &AppState, arguments: Vec<(String, String)>) -> Response {
    let Some(repository) = state.protocols.oai.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let size: usize = arguments
        .iter()
        .map(|(name, value)| name.len() + value.len())
        .sum();
    if size > MAX_FORM {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let worker = repository.clone();
    let finder = OpacFinder {
        index: Arc::clone(&state.inner.opac.index),
        repository: state.modules.repository().is_some(),
    };
    let answered = tokio::task::spawn_blocking(move || {
        // A harvest under way goes on with the sets it started with.
        let resumed = arguments.iter().any(|(name, _)| name == "resumptionToken");
        let sets_unread = if resumed {
            None
        } else {
            worker
                .reader
                .read(worker.sets.as_ref(), &finder)
                .err()
                .map(|error| error.to_string())
        };
        respond(
            &worker.settings,
            worker.catalog.as_ref(),
            &arguments,
            jiff::Timestamp::now(),
        )
        .map(|answer| (answer, sets_unread))
    })
    .await;
    if let Ok(Ok((answer, sets_unread))) = answered {
        (repository.log)(OaiEvent {
            verb: answer.verb,
            format: answer.format,
            outcome: answer.outcome,
            records: answer.records,
            broken: answer.broken,
            sets_unread,
        });
        (
            [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
            answer.xml,
        )
            .into_response()
    } else {
        (repository.log)(OaiEvent {
            verb: None,
            format: None,
            outcome: "unavailable",
            records: 0,
            broken: Vec::new(),
            sets_unread: None,
        });
        (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
    }
}
