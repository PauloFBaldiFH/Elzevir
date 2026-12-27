// SPDX-License-Identifier: GPL-3.0-or-later
//! The authority file as a download (docs/specs/catalog/authority-export.md, items 25 to
//! 30): every authority, those of some classes, or those the authority search found.

use std::io::{BufWriter, Read, Seek, Write};
use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_export::{
    AuthorityExportOptions, AuthorityExportReport, AuthorityFormat, AuthorityRecordSource,
    AuthoritySelection, export_authorities, valid_agency,
};
use elzevir_app::authority_search::{AuthorityClass, MAX_LOOKUP};
use elzevir_app::export::ExportError;
use elzevir_app::rdf::RdfFormat;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::SubjectKind;
use elzevir_web_templates::{AuthorityExportPage, ExportChoice, FoundAuthorities, I18n, LeftOut};
use tokio::sync::Semaphore;

use crate::authority_list::{address, class_name};
use crate::catalog::iri_base;
use crate::patrons::today;
use crate::refusal::lacks;
use crate::repository::stream;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::staff_bar::catalogues;
use crate::{AppState, render};

/// The form's address; the file's is under it.
pub(crate) const PATH: &str = "/equipe/acervo/autoridades/exportar";

/// Authorities read from the database at a time (item 5).
const BATCH: NonZeroUsize = NonZeroUsize::new(1024).unwrap();

/// How many of the authorities left out the form names.
const NAMED: usize = 20;

/// The classes, as the form sends and names them.
const CLASSES: [(SubjectKind, &str, &str); 9] = [
    (SubjectKind::Person, "person", "authority-export-person"),
    (SubjectKind::Family, "family", "authority-export-family"),
    (
        SubjectKind::Organization,
        "organization",
        "authority-export-organization",
    ),
    (SubjectKind::Meeting, "meeting", "authority-export-meeting"),
    (SubjectKind::Title, "title", "authority-export-title-class"),
    (SubjectKind::Topic, "topic", "authority-export-topic"),
    (SubjectKind::Place, "place", "authority-export-place"),
    (SubjectKind::Temporal, "period", "authority-export-period"),
    (
        SubjectKind::GenreForm,
        "genre-form",
        "authority-export-genre-form",
    ),
];

/// The formats: what the form sends, the name and the use of each.
const FORMATS: [(&str, &str, &str); 4] = [
    (
        "marc21",
        "authority-export-marc21",
        "authority-export-marc21-hint",
    ),
    (
        "marcxml",
        "authority-export-marcxml",
        "authority-export-marcxml-hint",
    ),
    (
        "turtle",
        "authority-export-turtle",
        "authority-export-turtle-hint",
    ),
    (
        "rdfxml",
        "authority-export-rdfxml",
        "authority-export-rdfxml-hint",
    ),
];

/// Where the authorities are read, and how many files may be under way at a time.
pub(crate) struct Exporter {
    source: Arc<dyn AuthorityRecordSource + Send + Sync>,
    slots: Arc<Semaphore>,
}

impl Exporter {
    pub(crate) fn new(source: Arc<dyn AuthorityRecordSource + Send + Sync>) -> Self {
        Self {
            source,
            slots: Arc::new(Semaphore::new(2)),
        }
    }

    /// The library's own code (item 4a), or 503 when it cannot be read.
    async fn agency(&self) -> Result<String, StatusCode> {
        let source = Arc::clone(&self.source);
        match tokio::task::spawn_blocking(move || source.agency()).await {
            Ok(Ok(agency)) => Ok(agency),
            Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
        }
    }
}

/// Whether the form answers: a cataloguer, once the authorities can be read (item 25).
pub(crate) fn exports(state: &AppState, session: &ActiveSession) -> bool {
    state.authority_export.is_some() && catalogues(state, session)
}

/// What the form asks for.
struct Asked {
    /// The search and its tab, when the list of authorities led here.
    search: Option<(String, AuthorityClass)>,
    /// The classes ticked.
    classes: Vec<&'static str>,
    format: &'static str,
    agency: String,
    /// Whether the authorities that cannot go out were seen and accepted.
    partial: bool,
}

impl Asked {
    /// Reads the address; without a search or a class, `classes` are the ones ticked, and
    /// without a code, `agency` is the library's own (item 4a).
    fn read(pairs: &[(String, String)], classes: &[&'static str], agency: &str) -> Self {
        let last = |name: &str| {
            let mut of_name = pairs.iter().rev().filter(|(key, _)| key == name);
            of_name.next().map_or("", |(_, value)| value.trim())
        };
        let query: String = last("q").chars().take(MAX_LOOKUP).collect();
        let subjects = last("classe") == class_name(AuthorityClass::Subject);
        let class = if subjects {
            AuthorityClass::Subject
        } else {
            AuthorityClass::Agent
        };
        let ticked: Vec<&'static str> = CLASSES
            .iter()
            .map(|(_, value, _)| *value)
            .filter(|value| {
                pairs
                    .iter()
                    .any(|(key, sent)| key == "tipo" && sent == value)
            })
            .collect();
        let format = last("formato");
        Self {
            search: (!query.is_empty()).then_some((query, class)),
            classes: if ticked.is_empty() {
                classes.to_vec()
            } else {
                ticked
            },
            format: FORMATS
                .iter()
                .map(|(value, _, _)| *value)
                .find(|value| *value == format)
                .unwrap_or("marc21"),
            agency: if pairs.iter().any(|(key, _)| key == "codigo") {
                last("codigo").to_owned()
            } else {
                agency.to_owned()
            },
            partial: last("parcial") == "1",
        }
    }

    /// The kinds of the classes ticked; none, which means all, when every one is.
    fn kinds(&self) -> Vec<SubjectKind> {
        if self.classes.len() == CLASSES.len() {
            return Vec::new();
        }
        CLASSES
            .iter()
            .filter(|(_, value, _)| self.classes.contains(value))
            .map(|(kind, _, _)| *kind)
            .collect()
    }
}

/// The session, when it may export; else the answer.
fn allowed(state: &AppState, headers: &HeaderMap) -> Result<Arc<Exporter>, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(exporter) = state.authority_export.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !exports(state, &session) {
        return Err(Box::new(lacks(&[Permission::Cataloguing])));
    }
    Ok(exporter)
}

/// `GET /equipe/acervo/autoridades/exportar?q=&classe=` (items 25 to 27).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let agency = match allowed(&state, &headers) {
        Ok(exporter) => exporter.agency().await,
        Err(answer) => return *answer,
    };
    let asked = match agency {
        Ok(agency) => Asked::read(&pairs, &CLASSES.map(|(_, value, _)| value), &agency),
        Err(status) => return status.into_response(),
    };
    page(&state, &asked, None, None, StatusCode::OK).await
}

/// How many authorities the search finds; `None` when the search cannot be read.
async fn count(state: &AppState, query: &str, class: AuthorityClass) -> Option<u64> {
    let lookup = state.authority_lookup.clone()?;
    let query = query.to_owned();
    let list =
        tokio::task::spawn_blocking(move || lookup.look_up(Some(class), &query, NonZeroUsize::MIN));
    Some(list.await.ok()?.ok()?.total())
}

/// The form with what was asked, why nothing was exported and what cannot be.
async fn page(
    state: &AppState,
    asked: &Asked,
    refused: Option<String>,
    left: Option<LeftOut>,
    status: StatusCode,
) -> Response {
    let t = &state.inner.i18n;
    let mut refused = refused;
    let found = match &asked.search {
        None => None,
        Some((query, class)) => {
            let total = count(state, query, *class).await;
            if total.is_none() {
                refused.get_or_insert_with(|| t.get("authority-list-unavailable"));
            }
            let key = match class {
                AuthorityClass::Agent => "authority-export-found-agents",
                AuthorityClass::Subject => "authority-export-found-subjects",
            };
            Some(FoundAuthorities {
                text: t.get_count_and_texts(
                    key,
                    ("count", total.unwrap_or_default()),
                    &[("query", query)],
                ),
                query: query.clone(),
                class: class_name(*class),
                list: address(query, *class, 1),
            })
        }
    };
    let mut response = render(&AuthorityExportPage {
        t,
        found,
        classes: CLASSES
            .iter()
            .map(|(_, value, label)| ExportChoice {
                value,
                label: t.get(label),
                hint: String::new(),
                checked: asked.classes.contains(value),
            })
            .collect(),
        formats: FORMATS
            .iter()
            .map(|(value, label, hint)| ExportChoice {
                value,
                label: t.get(label),
                hint: t.get(hint),
                checked: asked.format == *value,
            })
            .collect(),
        agency: asked.agency.clone(),
        agency_refused: !valid_agency(&asked.agency),
        refused,
        left,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// The file written to a temporary one that the system deletes when it is closed: its
/// size is known before the first byte is sent, and a failure is a page and not a file cut
/// short.
fn write(
    source: &dyn AuthorityRecordSource,
    options: &AuthorityExportOptions,
) -> Result<(std::fs::File, u64, AuthorityExportReport), ExportError> {
    let mut out = BufWriter::new(tempfile::tempfile()?);
    let report = export_authorities(source, &mut out, options)?;
    out.flush()?;
    let mut file = out
        .into_inner()
        .map_err(std::io::IntoInnerError::into_error)?;
    let bytes = file.stream_position()?;
    file.rewind()?;
    Ok((file, bytes, report))
}

/// `GET /equipe/acervo/autoridades/exportar/arquivo` (items 26 to 30).
pub(crate) async fn file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let exporter = match allowed(&state, &headers) {
        Ok(exporter) => exporter,
        Err(answer) => return *answer,
    };
    let t = &state.inner.i18n;
    let asked = match exporter.agency().await {
        Ok(agency) => Asked::read(&pairs, &[], &agency),
        Err(status) => return status.into_response(),
    };
    let refuse = |text: String, status: StatusCode| page(&state, &asked, Some(text), None, status);
    if asked.search.is_none() && asked.classes.is_empty() {
        let text = t.get("authority-export-no-class");
        return refuse(text, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    if !valid_agency(&asked.agency) {
        let text = t.get_with("authority-export-bad-agency", "code", &asked.agency);
        return refuse(text, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    let rdf = |syntax| iri_base(&state, &headers).map(|base| AuthorityFormat::Rdf { syntax, base });
    let (format, content_type, extension) = match asked.format {
        "marcxml" => (
            Some(AuthorityFormat::MarcXml),
            "application/marcxml+xml; charset=utf-8",
            "xml",
        ),
        "turtle" => (rdf(RdfFormat::Turtle), "text/turtle; charset=utf-8", "ttl"),
        "rdfxml" => (
            rdf(RdfFormat::RdfXml),
            "application/rdf+xml; charset=utf-8",
            "rdf",
        ),
        _ => (Some(AuthorityFormat::Iso2709), "application/marc", "mrc"),
    };
    let Some(format) = format else {
        return (StatusCode::BAD_REQUEST, "no host to name the IRIs after").into_response();
    };
    let Ok(permit) = Arc::clone(&exporter.slots).try_acquire_owned() else {
        let text = t.get("authority-export-busy");
        return refuse(text, StatusCode::SERVICE_UNAVAILABLE).await;
    };
    let today = today(&state);
    let mut options = AuthorityExportOptions {
        selection: AuthoritySelection {
            kinds: asked.kinds(),
            agency: asked.agency.clone(),
        },
        only: None,
        format,
        today,
        batch: BATCH,
    };
    let search = asked.search.clone();
    let lookup = state.authority_lookup.clone();
    let written = tokio::task::spawn_blocking(move || {
        if let Some((query, class)) = search {
            let found = lookup.map(|lookup| lookup.found(class, &query));
            options.only = Some(found.transpose()?.unwrap_or_default());
        }
        write(&*exporter.source, &options)
    })
    .await;
    let Ok(Ok((file, bytes, report))) = written else {
        let text = t.get("authority-export-failed");
        return refuse(text, StatusCode::SERVICE_UNAVAILABLE).await;
    };
    if !report.failures.is_empty() && !asked.partial {
        let left = Some(left_out(t, &report));
        return page(&state, &asked, None, left, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    if report.written == 0 {
        let text = t.get("authority-export-none");
        return refuse(text, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    let reader: Box<dyn Read + Send> = Box::new(file);
    (
        [
            (header::CONTENT_TYPE, content_type.to_owned()),
            (header::CONTENT_LENGTH, bytes.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"elzevir-authorities-{today}.{extension}\""),
            ),
        ],
        stream(reader.take(bytes), permit),
    )
        .into_response()
}

/// What cannot go out, named before anything is sent (item 29).
fn left_out(t: &I18n, report: &AuthorityExportReport) -> LeftOut {
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let left = report.failures.len();
    LeftOut {
        text: t.get_numbers("authority-export-left", &[("count", count(left))]),
        rows: report
            .failures
            .iter()
            .take(NAMED)
            .map(|(key, failure)| format!("{}: {failure}", key.qualified()))
            .collect(),
        more: (left > NAMED).then(|| {
            t.get_numbers(
                "authority-export-left-more",
                &[("count", count(left - NAMED))],
            )
        }),
        others: (report.written > 0)
            .then(|| t.get_numbers("authority-export-others", &[("count", report.written)])),
    }
}
