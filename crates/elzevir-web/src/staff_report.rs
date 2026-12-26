// SPDX-License-Identifier: GPL-3.0-or-later
//! A mistake in a record that a staff member saw, and what the cataloger is told by e-mail
//! (docs/specs/opac/record-reports.md, items 22 to 26).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::record_reports::{
    MAX_REPORT, MIN_REPORT, RecordReportError, RecordReports, ReportRefusal, StaffReport, Untold,
    checked_report,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{I18n, StaffReportPage};
use jiff::Timestamp;
use serde::Deserialize;

use crate::record_reports::busy;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The route of the form.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/acervo/instancia/{id}/apontar-erro",
        get(form).post(send),
    )
}

fn address(id: i64) -> String {
    format!("/equipe/acervo/instancia/{id}/apontar-erro")
}

/// The record a staff member reports a mistake in.
struct Opened {
    session: ActiveSession,
    reports: Arc<dyn RecordReports>,
    id: i64,
    title: String,
    /// Where the catalog shows the record.
    back: String,
}

async fn opened(state: &AppState, headers: &HeaderMap, id: i64) -> Result<Opened, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(reports) = state.record_reports().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let record = catalog.instance(InstanceId(id)).ok()?;
        Some(record.map(|record| {
            let back =
                crate::titles_to_catalog::record_href(&*catalog, record.work, InstanceId(id));
            (record.title, back)
        }))
    });
    match read.await {
        Ok(Some(Some((title, back)))) => Ok(Opened {
            session,
            reports,
            id,
            title,
            back: back.unwrap_or_else(|| crate::facets::STAFF_LISTING.to_owned()),
        }),
        Ok(Some(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

fn page(
    state: &AppState,
    opened: &Opened,
    text: &str,
    sent: bool,
    refusal: Option<ReportRefusal>,
) -> Response {
    let t = &state.inner.i18n;
    let number = |count: usize| u64::try_from(count).unwrap_or(0);
    let error = refusal.map(|refusal| {
        let limits = [("least", number(MIN_REPORT)), ("most", number(MAX_REPORT))];
        t.get_numbers(refusal.message_key(), &limits)
    });
    let mut response = render(&StaffReportPage {
        t,
        csrf: &opened.session.csrf,
        path: address(opened.id),
        title: &opened.title,
        back: &opened.back,
        text,
        least: MIN_REPORT,
        most: MAX_REPORT,
        sent,
        error,
    });
    if refusal.is_some() {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What the page is asked for.
#[derive(Debug, Default, Deserialize)]
struct PageQuery {
    /// The report was just sent.
    #[serde(default)]
    enviado: Option<u8>,
}

/// `GET /equipe/acervo/instancia/{id}/apontar-erro` (item 22).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    match opened(&state, &headers, id).await {
        Ok(opened) => page(&state, &opened, "", query.enviado.is_some(), None),
        Err(response) => *response,
    }
}

#[derive(Debug, Deserialize)]
struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    erro: String,
}

/// `POST /equipe/acervo/instancia/{id}/apontar-erro` (item 22).
///
/// Koha: `Koha::REST::V1::Tickets::add`, with `CatalogConcerns`
async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Fields>,
) -> Response {
    let opened = match opened(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let text = match checked_report(&fields.erro) {
        Ok(text) => text,
        Err(refusal) => return page(&state, &opened, &fields.erro, false, Some(refusal)),
    };
    let report = StaffReport {
        instance: InstanceId(id),
        text,
        staff: opened.session.identity.id,
        at: Timestamp::now(),
    };
    let reports = Arc::clone(&opened.reports);
    match tokio::task::spawn_blocking(move || reports.report_by_staff(report)).await {
        Ok(Ok(())) => Redirect::to(&format!("{}?enviado=1", address(id))).into_response(),
        Ok(Err(RecordReportError::Refused(refusal))) => {
            page(&state, &opened, &fields.erro, false, Some(refusal))
        }
        Ok(Err(RecordReportError::NotPermitted)) => StatusCode::FORBIDDEN.into_response(),
        Ok(Err(RecordReportError::Busy)) => busy(),
        Ok(Err(RecordReportError::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The subject and the text of the message to the cataloger: how many mistakes, and in
/// which titles, without what people wrote (item 26).
#[must_use]
pub fn mistakes_text(t: &I18n, untold: &Untold) -> (String, String) {
    let count = [("count", untold.count)];
    let mut body = t.get_numbers("record-reports-mail-body", &count);
    body.push_str("\n\n");
    for title in &untold.titles {
        body.push_str("- ");
        body.push_str(title);
        body.push('\n');
    }
    body.push('\n');
    body.push_str(&t.get("record-reports-mail-where"));
    body.push('\n');
    (t.get_numbers("record-reports-mail-subject", &count), body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::record_reports::ReportId;

    #[test]
    fn the_message_has_the_titles_and_the_way_to_the_list() {
        let untold = Untold {
            count: 2,
            titles: vec!["Dom Casmurro".to_owned()],
            last: ReportId(9),
        };
        let t = I18n::english().unwrap();
        let (subject, body) = mistakes_text(&t, &untold);
        assert_eq!(subject, "2 mistakes reported in the catalog");
        assert!(body.contains("- Dom Casmurro\n"), "{body}");
        assert!(body.contains("Mistakes reported"), "{body}");
    }
}
