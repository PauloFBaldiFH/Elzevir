// SPDX-License-Identifier: GPL-3.0-or-later
//! The address of a record answering as data to a program that asks for it
//! (docs/specs/opac/record-as-data.md).

use std::sync::Arc;

use axum::Router;
use axum::extract::Path;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::rdf::{RdfFormat, public_rdf};
use elzevir_domain::catalog::InstanceId;

use crate::AppState;
use crate::catalog::{iri_base, request_origin};
use crate::found_by::Told;

/// The addresses the RDF of this library names its records by, when it did not configure
/// others (item 6).
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/bibframe/instances/{id}", get(named))
}

/// `GET /bibframe/instances/{id}`: `303` to the record, since the edition itself is not a
/// page (item 6).
async fn named(Path(id): Path<i64>) -> Response {
    Redirect::to(&format!("/record/{id}")).into_response()
}

/// A form of a record other than its page (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Data {
    /// BIBFRAME in Turtle.
    Turtle,
    /// BIBFRAME in RDF/XML.
    RdfXml,
    /// The words of `schema.org`, in JSON-LD.
    JsonLd,
}

impl Data {
    const ALL: [Self; 3] = [Self::Turtle, Self::RdfXml, Self::JsonLd];

    /// The name of the form in `Accept` and `Content-Type`.
    const fn media_type(self) -> &'static str {
        match self {
            Self::Turtle => "text/turtle",
            Self::RdfXml => "application/rdf+xml",
            Self::JsonLd => "application/ld+json",
        }
    }

    /// What follows the record's number in the address of the form.
    const fn extension(self) -> &'static str {
        match self {
            Self::Turtle => "ttl",
            Self::RdfXml => "rdf",
            Self::JsonLd => "jsonld",
        }
    }

    /// The record and the form `segment`, such as `7.ttl`, names.
    pub(crate) fn addressed(segment: &str) -> Option<(InstanceId, Self)> {
        let (id, extension) = segment.split_once('.')?;
        let form = Self::ALL
            .into_iter()
            .find(|form| form.extension() == extension)?;
        Some((InstanceId(id.parse().ok()?), form))
    }

    /// The form `headers` prefer to a page; `None` for whoever takes a page as well,
    /// which every browser does (item 2).
    pub(crate) fn asked(headers: &HeaderMap) -> Option<Self> {
        let accepted = headers.get(header::ACCEPT)?.to_str().ok()?;
        let page = ["text/html", "application/xhtml+xml", "text/*", "*/*"]
            .into_iter()
            .map(|kind| quality(accepted, kind))
            .max()
            .unwrap_or_default();
        let mut best = None;
        for form in Self::ALL {
            let wanted = quality(accepted, form.media_type());
            if wanted > best.map_or(page, |(most, _)| most) {
                best = Some((wanted, form));
            }
        }
        best.map(|(_, form)| form)
    }
}

/// How much `accepted` wants `kind`, in thousandths; zero when it does not name it.
fn quality(accepted: &str, kind: &str) -> u16 {
    accepted
        .split(',')
        .filter_map(|range| {
            let mut parts = range.split(';').map(str::trim);
            parts
                .next()
                .filter(|name| name.eq_ignore_ascii_case(kind))?;
            let weight =
                parts.find_map(|part| part.strip_prefix("q=").or_else(|| part.strip_prefix("Q=")));
            Some(weight.map_or(1000, thousandths))
        })
        .max()
        .unwrap_or_default()
}

/// A weight such as `0.8` in thousandths; a text that is no weight is not wanted.
fn thousandths(weight: &str) -> u16 {
    let (whole, decimals) = weight.split_once('.').unwrap_or((weight, ""));
    if whole == "1" {
        return 1000;
    }
    if whole != "0" || decimals.len() > 3 || !decimals.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    format!("{decimals:0<3}").parse().unwrap_or_default()
}

/// Record `id` in `form`, for everyone alike: a patron who sees more than the public asks
/// with the page (item 4).
pub(crate) async fn answer(
    state: AppState,
    headers: &HeaderMap,
    id: InstanceId,
    form: Data,
) -> Response {
    let origin = request_origin(&state, headers);
    let Some(base) = iri_base(&state, headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let worker_state = state.clone();
    let read = move || match form {
        Data::Turtle | Data::RdfXml => {
            let Some(records) = &worker_state.protocols.public_records else {
                return Ok(None);
            };
            let format = if form == Data::Turtle {
                RdfFormat::Turtle
            } else {
                RdfFormat::RdfXml
            };
            public_rdf(&**records, id, format, &base).map_err(drop)
        }
        Data::JsonLd => {
            let catalog = Arc::clone(&worker_state.inner.opac.catalog);
            let instance = catalog.instance(id).map_err(drop)?;
            let covers = crate::opac::record_covers(&worker_state, id);
            Ok(instance
                .filter(elzevir_app::catalog::InstanceView::is_public)
                .map(|instance| {
                    Told::of(&instance)
                        .at(origin.as_deref(), id, covers.first())
                        .json_ld
                }))
        }
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(Some(text))) => (
            [
                (
                    header::CONTENT_TYPE,
                    format!("{}; charset=utf-8", form.media_type()),
                ),
                (
                    header::CONTENT_LOCATION,
                    format!("/record/{}.{}", id.0, form.extension()),
                ),
            ],
            text,
        )
            .into_response(),
        Ok(Ok(None)) => {
            crate::opac::missing(&state, id, crate::opac_rules::Viewer::default(), |kept| {
                format!("/record/{kept}.{}", form.extension())
            })
            .await
        }
        Ok(Err(())) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Marks `response` as one of the forms of its address, for the caches on the way.
pub(crate) fn one_of_many(mut response: Response) -> Response {
    response
        .headers_mut()
        .append(header::VARY, HeaderValue::from_static("Accept"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_who_prefers_data_to_a_page_gets_data() {
        let asked = |accept: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::ACCEPT, accept.parse().unwrap());
            Data::asked(&headers)
        };
        assert_eq!(Data::asked(&HeaderMap::new()), None);
        for page in [
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            "*/*",
            "text/turtle;q=0.5, text/html",
            "text/html, text/turtle",
            "application/json",
            "text/turtle;q=0",
            "text/turtle;q=nothing",
        ] {
            assert_eq!(asked(page), None, "{page}");
        }
        assert_eq!(asked("text/turtle"), Some(Data::Turtle));
        assert_eq!(asked("Text/Turtle, */*;q=0.1"), Some(Data::Turtle));
        assert_eq!(asked("application/rdf+xml;q=0.9"), Some(Data::RdfXml));
        assert_eq!(asked("application/ld+json"), Some(Data::JsonLd));
        assert_eq!(
            asked("text/turtle;q=0.8, application/rdf+xml;q=0.95, text/html;q=0.3"),
            Some(Data::RdfXml)
        );
    }

    #[test]
    fn an_address_names_a_record_and_a_form() {
        let named = |segment| Data::addressed(segment).map(|(id, form)| (id.0, form));
        assert_eq!(named("7.ttl"), Some((7, Data::Turtle)));
        assert_eq!(named("7.rdf"), Some((7, Data::RdfXml)));
        assert_eq!(named("7.jsonld"), Some((7, Data::JsonLd)));
        for none in ["7", "7.", "7.html", "x.ttl", ".ttl", "7.ttl.ttl"] {
            assert_eq!(named(none), None, "{none}");
        }
    }
}
