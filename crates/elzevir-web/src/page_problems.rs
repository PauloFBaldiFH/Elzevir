// SPDX-License-Identifier: GPL-3.0-or-later
//! The problems the public reports in the pages of the OPAC
//! (docs/specs/opac/page-problems.md): the form, and the list of whoever keeps the portal.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::page_problems::{NewProblem, PageProblem, PageProblems, PublicPage};
use elzevir_app::record_reports::{
    MAX_REPORT, MIN_REPORT, PAGE, RecordReportError, ReportId, ReportRefusal, WhoReports,
    checked_report,
};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{OpacPageProblem, OpacReportStep, PageProblemRow, StaffPageProblems};
use jiff::Timestamp;
use serde::Deserialize;

use crate::patron_login::{current_patron, form_token, form_token_matches, with_panel_cookie};
use crate::record_reports::{busy, unavailable};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::staff_bar::query_value;
use crate::{AppState, render, report_choice};

/// The form of the OPAC.
const FORM: &str = "/problema";

/// The list of whoever keeps the portal.
const LIST: &str = "/equipe/portal/problemas";

/// The routes of the form and of the list.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(FORM, get(form).post(send))
        .route(LIST, get(list).post(solve))
        .route(
            report_choice::PAGE_PROBLEMS.path,
            post(report_choice::change_problems),
        )
}

impl AppState {
    /// Connects the problems the public reports in the pages, and links the foot of the
    /// OPAC to the form while the choice lets someone in. Without it the form and the list
    /// answer 404.
    #[must_use]
    pub fn with_page_problems(self, problems: Arc<dyn PageProblems>) -> Self {
        // A choice that cannot be read leaves the link out until the next change.
        let offered = problems
            .who_reports_problems()
            .is_ok_and(|who| who != WhoReports::Nobody);
        // Connected once, when the server starts; a second one changes nothing.
        self.inner.page_problems.get_or_init(|| problems);
        self.inner.i18n.set_page_problems(offered);
        self
    }

    /// The problems, when they are connected.
    pub(crate) fn page_problems(&self) -> Option<&Arc<dyn PageProblems>> {
        self.inner.page_problems.get()
    }
}

/// The page the visitor came from, as the browser says in `Referer` (item 5).
fn page_left(headers: &HeaderMap) -> Option<PublicPage> {
    let from: Uri = headers.get(header::REFERER)?.to_str().ok()?.parse().ok()?;
    let page = PublicPage::new(from.path_and_query()?.as_str())?;
    // The form itself is not where the problem was.
    (page.as_str() != FORM).then_some(page)
}

/// Who may report, or the answer that ends the request: 404 while nobody may.
async fn opened(state: &AppState) -> Result<(Arc<dyn PageProblems>, WhoReports), Box<Response>> {
    let Some(problems) = state.page_problems().cloned() else {
        return Err(Box::new(crate::opac::not_found(state)));
    };
    let asked = Arc::clone(&problems);
    match tokio::task::spawn_blocking(move || asked.who_reports_problems()).await {
        Ok(Ok(WhoReports::Nobody)) => Err(Box::new(crate::opac::not_found(state))),
        Ok(Ok(who)) => Ok((problems, who)),
        _ => Err(Box::new(unavailable())),
    }
}

/// The form, with what was typed and why it was refused, if any.
fn form_page(
    state: &AppState,
    page: Option<&PublicPage>,
    signed_in: bool,
    typed: ProblemFields,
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
    let mut response = render(&OpacPageProblem {
        t,
        page: page.map(PublicPage::as_str),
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
        Some(ReportRefusal::TooMany) => StatusCode::TOO_MANY_REQUESTS,
        Some(ReportRefusal::Off) => StatusCode::FORBIDDEN,
        Some(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    with_panel_cookie(state, response, csrf.as_deref())
}

/// What the page is asked for.
#[derive(Debug, Default, Deserialize)]
struct FormQuery {
    /// The problem was just sent.
    #[serde(default)]
    enviado: Option<u8>,
    /// The page it was about, to go back to.
    #[serde(default)]
    pagina: String,
}

/// `GET /problema` (items 3 to 5).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<FormQuery>,
) -> Response {
    let who = match opened(&state).await {
        Ok((_, who)) => who,
        Err(response) => return *response,
    };
    if query.enviado.is_some() {
        return crate::patron_login::no_store(render(&OpacPageProblem {
            t: &state.inner.i18n,
            page: PublicPage::new(&query.pagina)
                .as_ref()
                .map(PublicPage::as_str),
            step: OpacReportStep::Sent,
        }));
    }
    let signed_in = current_patron(&state, &headers).is_some();
    if !who.admits(signed_in) {
        return Redirect::to("/conta/entrar").into_response();
    }
    let page = page_left(&headers);
    form_page(
        &state,
        page.as_ref(),
        signed_in,
        ProblemFields::default(),
        None,
    )
}

/// The fields of the form; `site` is the one people leave empty (item 6).
#[derive(Debug, Default, Deserialize)]
struct ProblemFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    pagina: String,
    #[serde(default)]
    erro: String,
    /// The box of who wants the library to know who they are.
    #[serde(default)]
    nome: String,
    #[serde(default)]
    site: String,
}

/// `POST /problema` (items 5 to 8).
///
/// Koha: `opac-reportproblem.pl`
async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ProblemFields>,
) -> Response {
    let problems = match opened(&state).await {
        Ok((problems, _)) => problems,
        Err(response) => return *response,
    };
    if !form_token_matches(&headers, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    if !fields.site.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let patron: Option<PatronId> =
        current_patron(&state, &headers).map(|session| session.identity.id);
    let signed_in = patron.is_some();
    let page = PublicPage::new(&fields.pagina);
    let text = match checked_report(&fields.erro) {
        Ok(text) => text,
        Err(refusal) => return form_page(&state, page.as_ref(), signed_in, fields, Some(refusal)),
    };
    let problem = NewProblem {
        page: page.clone(),
        text,
        patron: patron.filter(|_| !fields.nome.is_empty()),
        signed_in,
        at: Timestamp::now(),
    };
    match tokio::task::spawn_blocking(move || problems.report_problem(problem)).await {
        Ok(Ok(())) => {
            let from = page.as_ref().map_or("/", PublicPage::as_str);
            let sent = format!("{FORM}?enviado=1&pagina={}", query_value(from));
            Redirect::to(&sent).into_response()
        }
        Ok(Err(RecordReportError::Refused(refusal))) => {
            form_page(&state, page.as_ref(), signed_in, fields, Some(refusal))
        }
        Ok(Err(RecordReportError::Busy)) => busy(),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// Whether the operator keeps the portal, and so sees the list (item 10).
pub(crate) fn sees_problems(state: &AppState, session: &ActiveSession) -> bool {
    state.page_problems().is_some() && session.identity.can(Permission::NewsAndPages)
}

/// How many problems wait, for the Portal hub (item 12).
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    let problems = Arc::clone(state.page_problems()?);
    let read = tokio::task::spawn_blocking(move || problems.waiting_problems());
    read.await.ok()?.ok()
}

/// The operator and the problems, or the answer to who does not see them.
fn admitted(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn PageProblems>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(problems) = state.page_problems().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if sees_problems(state, &session) {
        Ok((session, problems))
    } else {
        Err(Box::new(crate::refusal::lacks(&[Permission::NewsAndPages])))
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
    /// The line the button was on, which the next problem took.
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

/// `GET /equipe/portal/problemas` (items 10 to 12).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let (session, problems) = match admitted(&state, &headers) {
        Ok(admitted) => admitted,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match query.feito.as_str() {
        "resolvido" => Some(t.get("record-reports-solved-done")),
        "reaberto" => Some(t.get("record-reports-reopened-done")),
        _ => None,
    };
    let asked = Asked {
        all: query.mostrar == ALL,
        page: query.pagina.unwrap_or(1),
        line: query.linha,
    };
    list_page(&state, &session, problems, asked, notice, None).await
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
    problems: Arc<dyn PageProblems>,
    asked: Asked,
    notice: Option<String>,
    refused: Option<String>,
) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        let found = problems.problems(asked.all, asked.page)?;
        Ok::<_, RecordReportError>((found, problems.who_reports_problems()?))
    });
    let Ok(Ok((found, who))) = read.await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let sees_patrons = crate::patrons::sees_patrons(session);
    let last = found.problems.len().saturating_sub(1);
    let line = asked.line.map(|line| line.min(last));
    let zone = &state.inner.config.time_zone;
    let day = |at| crate::loan_notes::day(t, at, zone);
    let row = |(at, problem): (usize, &PageProblem)| PageProblemRow {
        id: problem.id.0,
        page: problem.page.clone(),
        text: problem.text.clone(),
        sent: day(problem.at),
        named: problem.patron.is_some(),
        patron_url: problem
            .patron
            .filter(|_| sees_patrons)
            .map(|patron| format!("/equipe/leitores/{}", patron.0)),
        solved: problem.solved.map(day),
        focused: line == Some(at),
    };
    let shown = u64::try_from(found.page.saturating_mul(PAGE)).unwrap_or(u64::MAX);
    let total = if asked.all {
        "page-problems-total-all"
    } else {
        "page-problems-total"
    };
    let status = if refused.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    let mut response = render(&StaffPageProblems {
        t,
        csrf: &session.csrf,
        path: LIST,
        off: who == WhoReports::Nobody,
        choice_url: session.identity.can(Permission::CatalogPolicy).then(|| {
            format!(
                "{}#{}",
                crate::opac_rules::PAGE,
                report_choice::PAGE_PROBLEMS.anchor
            )
        }),
        all: asked.all,
        page: found.page,
        total: t.get_numbers(total, &[("count", found.total)]),
        rows: found.problems.iter().enumerate().map(row).collect(),
        previous: (found.page > 1).then(|| list_address(asked.all, found.page - 1)),
        next: (shown < found.total).then(|| list_address(asked.all, found.page + 1)),
        notice,
        refused,
    });
    *response.status_mut() = status;
    response
}

/// The button beside a problem.
#[derive(Debug, Deserialize)]
struct SolveFields {
    #[serde(default)]
    csrf: String,
    problema: i64,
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

/// `POST /equipe/portal/problemas`: "Solved" and "Reopen" (item 12).
async fn solve(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<SolveFields>,
) -> Response {
    let (session, problems) = match admitted(&state, &headers) {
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
    let (actor, problem) = (session.identity.id, ReportId(fields.problema));
    let writer = Arc::clone(&problems);
    let written = tokio::task::spawn_blocking(move || {
        writer.solve_problem(actor, problem, solved, Timestamp::now())
    });
    match written.await {
        Ok(Ok(())) => {
            let done = if solved { "resolvido" } else { "reaberto" };
            let address = list_address(asked.all, asked.page);
            let line = asked.line.unwrap_or(0);
            Redirect::to(&format!("{address}&feito={done}&linha={line}")).into_response()
        }
        Ok(Err(RecordReportError::Refused(_))) => {
            let message = state.inner.i18n.get("page-problems-gone");
            list_page(&state, &session, problems, asked, None, Some(message)).await
        }
        Ok(Err(RecordReportError::NotPermitted)) => {
            crate::refusal::lacks(&[Permission::NewsAndPages])
        }
        Ok(Err(RecordReportError::Busy)) => busy(),
        Ok(Err(RecordReportError::Unavailable(_))) | Err(_) => unavailable(),
    }
}

/// The message to whoever keeps the portal, subject and body (item 15): how many, and never
/// what people wrote.
#[must_use]
pub fn problems_text(t: &elzevir_web_templates::I18n, count: u64) -> (String, String) {
    let count = [("count", count)];
    let body = format!(
        "{}\n\n{}\n",
        t.get_numbers("page-problems-mail-body", &count),
        t.get("page-problems-mail-where")
    );
    (t.get_numbers("page-problems-mail-subject", &count), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(referer: &str) -> Option<String> {
        let mut headers = HeaderMap::new();
        headers.insert(header::REFERER, referer.parse().unwrap());
        page_left(&headers).map(|page| page.as_str().to_owned())
    }

    #[test]
    fn the_page_is_the_one_the_browser_says_without_the_server() {
        assert_eq!(
            left("http://opac.example.org/record/7?aba=1").as_deref(),
            Some("/record/7")
        );
        assert_eq!(left("http://opac.example.org/problema?enviado=1"), None);
        assert_eq!(left("http://opac.example.org/equipe/acervo"), None);
        assert_eq!(page_left(&HeaderMap::new()), None);
    }

    #[test]
    fn the_message_says_how_many_and_where() {
        let t = elzevir_web_templates::I18n::english().unwrap();
        let (subject, body) = problems_text(&t, 2);
        assert_eq!(subject, "2 problems reported in the pages of the OPAC");
        assert!(body.contains("Problems reported in the pages"), "{body}");
    }
}
