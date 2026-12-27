// SPDX-License-Identifier: GPL-3.0-or-later
//! The mistakes the public reports in the records (docs/specs/opac/record-reports.md): the
//! form of the OPAC and the cataloger's list.

use std::sync::Arc;

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Router, body::Body};
use elzevir_app::record_reports::{
    MAX_REPORT, MIN_REPORT, NewReport, PAGE, RecordReport, RecordReportError, RecordReports,
    ReportId, ReportRefusal, WhoReports, checked_report,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{OpacReport, OpacReportStep, RecordReportRow, StaffRecordReports};
use jiff::Timestamp;
use serde::Deserialize;

use crate::opac_rules::Viewer;
use crate::patron_login::{current_patron, form_token, form_token_matches, with_panel_cookie};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render, report_choice};

/// The cataloger's list.
const LIST: &str = "/equipe/acervo/erros-apontados";

/// The routes of the form and of the list.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/record/{id}/report", get(form).post(send))
        .route(LIST, get(list).post(solve))
        .route(
            report_choice::RECORD_REPORTS.path,
            post(report_choice::change),
        )
}

impl AppState {
    /// Connects the mistakes the public reports (docs/specs/opac/record-reports.md). Without
    /// it the OPAC does not offer the form and the list answers 404.
    #[must_use]
    pub fn with_record_reports(self, reports: Arc<dyn RecordReports>) -> Self {
        // Connected once, when the server starts; a second one changes nothing.
        self.inner.record_reports.get_or_init(|| reports);
        self
    }

    /// The mistakes, when they are connected.
    pub(crate) fn record_reports(&self) -> Option<&Arc<dyn RecordReports>> {
        self.inner.record_reports.get()
    }
}

/// Where a mistake of the record is reported, while the choice lets in who reads it (item
/// 2). It reads the database, so it is called where blocking is allowed.
pub(crate) fn offered(state: &AppState, id: InstanceId) -> Option<String> {
    let who = state.record_reports()?.who_reports().ok()?;
    let offers = match who {
        WhoReports::Nobody => false,
        // The link is the same for every visitor: the form asks who is signed in.
        WhoReports::Patrons => state.has_accounts(),
        WhoReports::Anyone => true,
    };
    offers.then(|| address(id))
}

fn address(id: InstanceId) -> String {
    format!("/record/{}/report", id.0)
}

pub(crate) fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// What the form needs of a record the visitor sees.
struct Reported {
    id: InstanceId,
    title: String,
    who: WhoReports,
}

/// The record, or the answer that ends the request: the record's own when the visitor does
/// not see it, and 404 when nobody may report.
async fn reported(
    state: &AppState,
    id: &str,
    viewer: Viewer,
) -> Result<(Arc<dyn RecordReports>, Reported), Box<Response>> {
    let (Some(reports), Ok(id)) = (state.record_reports().cloned(), id.parse().map(InstanceId))
    else {
        return Err(Box::new(crate::opac::not_found(state)));
    };
    let (worker, asked) = (state.clone(), Arc::clone(&reports));
    let read = tokio::task::spawn_blocking(move || {
        let sight = crate::opac_rules::sight_of(&worker, viewer);
        let record = worker.inner.opac.catalog.instance(id).map_err(drop)?;
        let who = asked.who_reports().map_err(drop)?;
        let title = record
            .filter(|record| record.is_seen(sight))
            .map(|record| record.title);
        Ok::<_, ()>((title, who))
    });
    let Ok(Ok((title, who))) = read.await else {
        return Err(Box::new(unavailable()));
    };
    match title {
        _ if who == WhoReports::Nobody => Err(Box::new(crate::opac::not_found(state))),
        Some(title) => Ok((reports, Reported { id, title, who })),
        None => {
            let address = |kept| address(InstanceId(kept));
            let missing = crate::opac::missing(state, id, viewer, address).await;
            Err(Box::new(missing))
        }
    }
}

/// The form, with what was typed and why it was refused, if any.
fn form_page(
    state: &AppState,
    record: &Reported,
    signed_in: bool,
    typed: ReportFields,
    refusal: Option<ReportRefusal>,
) -> Response {
    let t = &state.inner.i18n;
    let csrf = form_token();
    let error = refusal.map(|refusal| {
        t.get_numbers(
            refusal.message_key(),
            &[
                ("least", u64::try_from(MIN_REPORT).unwrap_or(0)),
                ("most", u64::try_from(MAX_REPORT).unwrap_or(0)),
            ],
        )
    });
    let mut response = render(&OpacReport {
        t,
        record: record.id.0,
        title: record.title.clone(),
        step: OpacReportStep::Form {
            csrf: csrf.clone().unwrap_or_default(),
            text: typed.erro,
            least: MIN_REPORT,
            most: MAX_REPORT,
            signed_in,
            named: !typed.nome.is_empty(),
            error,
        },
    });
    *response.status_mut() = match refusal {
        None => StatusCode::OK,
        Some(ReportRefusal::RecordFull | ReportRefusal::TooMany) => StatusCode::TOO_MANY_REQUESTS,
        Some(ReportRefusal::Off) => StatusCode::FORBIDDEN,
        Some(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    with_panel_cookie(state, response, csrf.as_deref())
}

/// What the page is asked for.
#[derive(Debug, Default, Deserialize)]
struct FormQuery {
    /// The report was just sent.
    #[serde(default)]
    enviado: Option<u8>,
}

/// `GET /record/{id}/report` (items 3 to 5).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<FormQuery>,
) -> Response {
    let patron = current_patron(&state, &headers).map(|session| session.identity.id);
    let record = match reported(&state, &id, Viewer::of(patron, &headers)).await {
        Ok((_, record)) => record,
        Err(response) => return *response,
    };
    if query.enviado.is_some() {
        return crate::patron_login::no_store(render(&OpacReport {
            t: &state.inner.i18n,
            record: record.id.0,
            title: record.title,
            step: OpacReportStep::Sent,
        }));
    }
    if !record.who.admits(patron.is_some()) {
        return Redirect::to("/conta/entrar").into_response();
    }
    form_page(
        &state,
        &record,
        patron.is_some(),
        ReportFields::default(),
        None,
    )
}

/// The fields of the form; `site` is the one people leave empty (item 6).
#[derive(Debug, Default, Deserialize)]
struct ReportFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    erro: String,
    /// The box of who wants the library to know who they are.
    #[serde(default)]
    nome: String,
    #[serde(default)]
    site: String,
}

/// `POST /record/{id}/report` (items 5 to 8).
///
/// Koha: `Koha::REST::V1::Tickets::add`
async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<ReportFields>,
) -> Response {
    let patron = current_patron(&state, &headers).map(|session| session.identity.id);
    let (reports, record) = match reported(&state, &id, Viewer::of(patron, &headers)).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    if !form_token_matches(&headers, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    if !fields.site.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let signed_in = patron.is_some();
    let text = match checked_report(&fields.erro) {
        Ok(text) => text,
        Err(refusal) => return form_page(&state, &record, signed_in, fields, Some(refusal)),
    };
    let report = NewReport {
        instance: record.id,
        text,
        patron: patron.filter(|_| !fields.nome.is_empty()),
        signed_in,
        at: Timestamp::now(),
    };
    match tokio::task::spawn_blocking(move || reports.report(report)).await {
        Ok(Ok(())) => Redirect::to(&format!("{}?enviado=1", address(record.id))).into_response(),
        Ok(Err(RecordReportError::Refused(refusal))) => {
            form_page(&state, &record, signed_in, fields, Some(refusal))
        }
        Ok(Err(RecordReportError::Busy)) => busy(),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

pub(crate) fn busy() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
        Body::empty(),
    )
        .into_response()
}

/// Whether the operator sees what the public reported.
pub(crate) fn sees_reports(state: &AppState, session: &ActiveSession) -> bool {
    state.record_reports().is_some() && session.identity.can(Permission::Cataloguing)
}

/// How many reports wait, for the Catalog hub (item 14).
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    let reports = state.record_reports().cloned()?;
    let read = tokio::task::spawn_blocking(move || reports.waiting_reports());
    read.await.ok()?.ok()
}

/// The operator and the reports, or the answer to who does not see them.
fn admitted(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn RecordReports>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(reports) = state.record_reports().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if sees_reports(state, &session) {
        Ok((session, reports))
    } else {
        Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])))
    }
}

/// `mostrar` of the list with the solved ones too.
const ALL: &str = "todos";

/// What the list is asked, and what the button that led here did.
#[derive(Debug, Default, Deserialize)]
struct ListQuery {
    #[serde(default)]
    mostrar: String,
    #[serde(default)]
    pagina: Option<usize>,
    /// `resolvido` or `reaberto`.
    #[serde(default)]
    feito: String,
    /// The line the button was on, which the next report took.
    #[serde(default)]
    linha: Option<usize>,
}

fn list_address(all: bool, page: usize) -> String {
    if all {
        format!("{LIST}?mostrar={ALL}&pagina={page}")
    } else {
        format!("{LIST}?pagina={page}")
    }
}

/// `GET /equipe/acervo/erros-apontados` (items 12 to 14).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let (session, reports) = match admitted(&state, &headers) {
        Ok(admitted) => admitted,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match query.feito.as_str() {
        "resolvido" => Some(t.get("record-reports-solved-done")),
        "reaberto" => Some(t.get("record-reports-reopened-done")),
        _ => None,
    };
    let all = query.mostrar == ALL;
    let asked = Asked {
        all,
        page: query.pagina.unwrap_or(1),
        line: query.linha,
    };
    list_page(&state, &session, reports, asked, notice, None).await
}

/// Which part of the list, and the line where the focus starts.
#[derive(Clone, Copy)]
struct Asked {
    all: bool,
    page: usize,
    line: Option<usize>,
}

async fn list_page(
    state: &AppState,
    session: &ActiveSession,
    reports: Arc<dyn RecordReports>,
    asked: Asked,
    notice: Option<String>,
    refused: Option<String>,
) -> Response {
    let worker = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let found = reports.reports(asked.all, asked.page)?;
        let who = reports.who_reports()?;
        let catalog = &*worker.inner.opac.catalog;
        let links: Vec<Option<String>> = found
            .reports
            .iter()
            .map(|report| {
                crate::titles_to_catalog::record_href(catalog, report.work, report.instance)
            })
            .collect();
        Ok::<_, RecordReportError>((found, who, links))
    });
    let Ok(Ok((found, who, links))) = read.await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let sees_patrons = crate::patrons::sees_patrons(session);
    let last = found.reports.len().saturating_sub(1);
    let line = asked.line.map(|line| line.min(last));
    let zone = &state.inner.config.time_zone;
    let day = |at| crate::loan_notes::day(t, at, zone);
    let row = |(at, (report, href)): (usize, (&RecordReport, Option<String>))| RecordReportRow {
        id: report.id.0,
        title: report.title.clone(),
        href,
        text: report.text.clone(),
        sent: day(report.at),
        named: report.patron.is_some(),
        staff: report.staff.clone(),
        patron_url: report
            .patron
            .filter(|_| sees_patrons)
            .map(|patron| format!("/equipe/leitores/{}", patron.0)),
        solved: report.solved.map(day),
        focused: line == Some(at),
    };
    let shown = u64::try_from(found.page.saturating_mul(PAGE)).unwrap_or(u64::MAX);
    let total = if asked.all {
        "record-reports-total-all"
    } else {
        "record-reports-total"
    };
    let status = if refused.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    let mut response = render(&StaffRecordReports {
        t,
        csrf: &session.csrf,
        path: LIST,
        off: who == WhoReports::Nobody,
        choice_url: session
            .identity
            .can(Permission::CatalogPolicy)
            .then(|| format!("{}#erros", crate::opac_rules::PAGE)),
        all: asked.all,
        page: found.page,
        total: t.get_numbers(total, &[("count", found.total)]),
        rows: found
            .reports
            .iter()
            .zip(links)
            .enumerate()
            .map(row)
            .collect(),
        previous: (found.page > 1).then(|| list_address(asked.all, found.page - 1)),
        next: (shown < found.total).then(|| list_address(asked.all, found.page + 1)),
        notice,
        refused,
    });
    *response.status_mut() = status;
    response
}

/// The button beside a report.
#[derive(Debug, Deserialize)]
struct SolveFields {
    #[serde(default)]
    csrf: String,
    erro: i64,
    /// `resolvido` or `reaberto`.
    #[serde(default)]
    acao: String,
    #[serde(default)]
    mostrar: String,
    #[serde(default)]
    pagina: Option<usize>,
    #[serde(default)]
    linha: Option<usize>,
}

/// `POST /equipe/acervo/erros-apontados`: "Solved" and "Reopen" (item 14).
async fn solve(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<SolveFields>,
) -> Response {
    let (session, reports) = match admitted(&state, &headers) {
        Ok(admitted) => admitted,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let solved = match fields.acao.as_str() {
        "resolvido" => true,
        "reaberto" => false,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let asked = Asked {
        all: fields.mostrar == ALL,
        page: fields.pagina.unwrap_or(1).max(1),
        line: fields.linha,
    };
    let (actor, report) = (session.identity.id, ReportId(fields.erro));
    let writer = Arc::clone(&reports);
    let written = tokio::task::spawn_blocking(move || {
        writer.solve_report(actor, report, solved, Timestamp::now())
    });
    match written.await {
        Ok(Ok(())) => {
            let done = if solved { "resolvido" } else { "reaberto" };
            let address = list_address(asked.all, asked.page);
            let line = asked.line.unwrap_or(0);
            Redirect::to(&format!("{address}&feito={done}&linha={line}")).into_response()
        }
        Ok(Err(RecordReportError::Refused(refusal))) => {
            let message = state.inner.i18n.get(refusal.message_key());
            list_page(&state, &session, reports, asked, None, Some(message)).await
        }
        Ok(Err(RecordReportError::NotPermitted)) => {
            crate::refusal::lacks(&[Permission::Cataloguing])
        }
        Ok(Err(RecordReportError::Busy)) => busy(),
        Ok(Err(RecordReportError::Unavailable(_))) | Err(_) => unavailable(),
    }
}
