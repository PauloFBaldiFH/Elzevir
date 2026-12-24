// SPDX-License-Identifier: GPL-3.0-or-later
//! The results that are kept of a report (docs/specs/operations/reports.md, "Kept results").

use std::sync::Arc;

use axum::Router;
use axum::extract::rejection::FormRejection;
use axum::extract::{DefaultBodyLimit, Form, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::{self, Asked, Checked, Question};
use elzevir_app::reports::kept::{
    Answered, Content, Keep, KeepError, KeptFrom, KeptPage, KeptResult, MOST_BYTES, MOST_LINES,
    MOST_PATRONS, OpenError, Origin, ResultId, Whole,
};
use elzevir_app::reports::run::{ReportPage, RunError, drawn as chart_lines};
use elzevir_app::reports::studio::{Cell, Download, Operation, PreviewError, Run, RunRevision};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::{I18n, KeptRow, ReportKept, ReportRunLines};

use super::super::lines::View;
use super::super::{institution, run_access};
use super::{
    Offer, Opened, Outcome, Refused, Runs, Saved, Typed, field_of, files, open, refusal, values,
    word,
};
use crate::label_batches::moment;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where what is kept of a report is.
const LIST: &str = "/equipe/relatorios/estudio/{id}/guardados";
/// One kept result.
const ONE: &str = "/equipe/relatorios/estudio/{id}/guardados/{result}";
/// Its deletion.
const DELETE: &str = "/equipe/relatorios/estudio/{id}/guardados/{result}/apagar";

pub(in crate::report_studio) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            LIST,
            post(keep).layer(DefaultBodyLimit::max(super::MAX_FORM)),
        )
        .route(ONE, get(first_page).post(other_page))
        .route(DELETE, post(delete))
}

pub(in crate::report_studio) fn list_of(report: i64) -> String {
    LIST.replace("{id}", &report.to_string())
}

fn address(report: i64, result: ResultId) -> String {
    format!("{}/{}", list_of(report), result.0)
}

/// What is kept of a report, as its page lists it.
pub(super) fn rows(state: &AppState, report: i64, kept: &[KeptResult]) -> Vec<KeptRow> {
    let t = &state.inner.i18n;
    (kept.iter())
        .map(|kept| KeptRow {
            address: address(report, kept.id),
            ran_at: moment(state, t, &kept.ran_at),
            ran_by: who(t, kept),
            lines: kept.lines,
            until: until(t, kept),
            emptied: kept.emptied,
        })
        .collect()
}

fn who(t: &I18n, kept: &KeptResult) -> String {
    let who = (kept.ran_by.clone()).unwrap_or_else(|| t.get("trail-no-account"));
    match &kept.from {
        KeptFrom::Person => who,
        KeptFrom::Address => t.get_with("report-kept-by-address", "who", &who),
        KeptFrom::Schedule(name) => {
            t.get_texts("report-kept-by-schedule", &[("name", name), ("who", &who)])
        }
    }
}

pub(in crate::report_studio) fn until(t: &I18n, kept: &KeptResult) -> String {
    match kept.until {
        Some(day) => crate::patrons::shown(t, day),
        None => t.get("report-kept-no-limit"),
    }
}

/// `POST …/guardados`: runs the whole report with these answers and keeps what it gives.
async fn keep(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    let opened = match open(&state, &headers, Saved::Own(id), None).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let typed = match form {
        Ok(Form(typed)) => typed,
        Err(rejection) => return rejection.into_response(),
    };
    let token = values(&typed, "csrf").next().unwrap_or_default();
    if !tokens_match(&opened.session.csrf, token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !opened.keeps() {
        // Its page has no button for this.
        return StatusCode::NOT_FOUND.into_response();
    }
    let answers = match opened.read(&state.inner.i18n, &typed) {
        Ok(answers) => answers,
        Err(mistakes) => {
            let outcome = Outcome::Mistaken(mistakes);
            return opened.page(&state, StatusCode::UNPROCESSABLE_ENTITY, &typed, outcome);
        }
    };
    let view = View::read(|name| values(&typed, name).next());
    match opened.keep(&state, id, &typed, answers, view).await {
        Ok(kept) => Redirect::to(&address(id, kept)).into_response(),
        Err((status, why)) => opened.page(&state, status, &typed, Outcome::Refused(why)),
    }
}

impl Opened {
    async fn keep(
        &self,
        state: &AppState,
        id: i64,
        typed: &Typed,
        answers: Vec<Vec<Given>>,
        view: View,
    ) -> Result<ResultId, Refused> {
        let t = &state.inner.i18n;
        let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
            return Err((StatusCode::TOO_MANY_REQUESTS, t.get("studio-run-busy")));
        };
        let Runs::Blocks(report) = self.running.sorted(view).1 else {
            return Err((StatusCode::NOT_FOUND, t.get("report-kept-failed")));
        };
        let reader = Arc::clone(&self.running.reader);
        let operator = self.running.operator;
        let today = crate::patrons::today(state);
        let funds = state.inner.config.fund_values;
        let mut keep = Keep {
            report_id: id,
            revision: self.revision,
            name: self.running.name.clone(),
            body: self.body.clone(),
            ran_on: today,
            answered: answered(t, self.running.report.questions(), &self.offered, typed),
            whole: Whole::default(),
            origin: Origin::Person,
        };
        let kept = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let filled = Filled {
                report: &report,
                answers: &answers,
                today,
                funds,
            };
            keep.whole = reader.read_whole(operator, filled)?;
            Ok::<_, KeepError>(reader.keep_result(operator, keep))
        })
        .await;
        let failed = || (StatusCode::SERVICE_UNAVAILABLE, t.get("report-kept-failed"));
        match kept {
            Ok(Ok(Ok(kept))) => Ok(kept),
            Ok(Err(error)) => Err(not_kept(t, &error)),
            Ok(Ok(Err(PreviewError::Told(why)))) => {
                Err((StatusCode::UNPROCESSABLE_ENTITY, institution::why(t, &why)))
            }
            // The report or a patron went away between the run and the writing.
            Ok(Ok(Err(PreviewError::Refused))) => {
                Err((StatusCode::CONFLICT, t.get("report-kept-changed")))
            }
            Ok(Ok(Err(PreviewError::Unavailable))) | Err(_) => Err(failed()),
        }
    }
}

/// The questions with their answers in the words of the page, and the form as it was sent.
pub(super) fn answered<'a>(
    t: &I18n,
    questions: impl Iterator<Item = (&'a Question, Asked)>,
    offered: &[Option<Offer>],
    typed: &Typed,
) -> Answered {
    let shown = (questions.zip(offered))
        .map(|((question, asked), offered)| {
            let field = field_of(question);
            let label = (question.title.clone()).unwrap_or_else(|| super::label(t, asked));
            let answers = values(typed, &field)
                .map(|value| {
                    let picked = offered.as_ref().and_then(|offered| {
                        let mut offered = offered.iter();
                        offered.find(|(number, _)| number.to_string() == value)
                    });
                    picked.map_or_else(|| value.trim().to_owned(), |(_, name)| name.clone())
                })
                .collect();
            (label, answers)
        })
        .collect();
    let typed = (typed.iter())
        .filter(|(name, _)| name.starts_with("q."))
        .cloned()
        .collect();
    Answered { shown, typed }
}

/// Why a result was not kept, with the limit and what to do.
fn not_kept(t: &I18n, error: &KeepError) -> Refused {
    let limit = |key: &str, most: usize| {
        let most = u64::try_from(most).unwrap_or(u64::MAX);
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get_numbers(key, &[("most", most)]),
        )
    };
    match error {
        KeepError::Run(error) => refusal(t, error),
        KeepError::Lines => limit("report-kept-lines", MOST_LINES),
        KeepError::Bytes => limit("report-kept-bytes", MOST_BYTES / (1024 * 1024)),
        KeepError::Patrons => limit("report-kept-patrons", MOST_PATRONS),
    }
}

/// Who opens a kept result.
struct Reading {
    session: ActiveSession,
    operator: StaffId,
    can_export: bool,
    reader: Arc<dyn ReportReader>,
    report: i64,
    result: ResultId,
}

impl Reading {
    async fn new(
        state: &AppState,
        headers: &HeaderMap,
        (report, result): (i64, i64),
    ) -> Result<Self, Box<Response>> {
        let (session, account) = run_access(state, headers).await?;
        let reader = (state.reports.clone())
            .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
        Ok(Self {
            session,
            operator: account.id,
            can_export: account.permissions.contains(&Permission::ReportExport),
            reader,
            report,
            result: ResultId(result),
        })
    }

    async fn page(&self, state: &AppState, lines: (u64, u64)) -> Result<KeptPage, OpenError> {
        let reader = Arc::clone(&self.reader);
        let (operator, which) = (self.operator, (self.report, self.result));
        let today = crate::patrons::today(state);
        tokio::task::spawn_blocking(move || reader.kept_page(operator, which, today, lines))
            .await
            .unwrap_or_else(|error| Err(OpenError::Unavailable(error.to_string())))
    }

    /// The first lines of the result, for its chart, whatever the page. Empty when it has none.
    async fn drawn(
        &self,
        state: &AppState,
        report: &Checked,
        (skip, most): (u64, u64),
        content: &Content,
    ) -> Result<Vec<Vec<Option<Cell>>>, OpenError> {
        let points = chart_lines(report);
        let mut lines = if points == 0 {
            Vec::new()
        } else if skip == 0 && points <= most {
            content.lines.clone()
        } else {
            let first = self.page(state, (0, points)).await?;
            first.content.map_or_else(Vec::new, |content| content.lines)
        };
        lines.truncate(usize::try_from(points).unwrap_or(usize::MAX));
        Ok(lines)
    }

    /// Notes that the result was opened, with the personal fields in it. Nothing of it leaves
    /// before.
    async fn note(&self, page: &KeptPage, download: Option<Download>) -> bool {
        let Some(content) = &page.content else {
            // Nothing is left to be read.
            return true;
        };
        let run = Run {
            sql: false,
            unsaved: false,
            operation: Operation::Kept,
            download,
            saved: Some(RunRevision {
                report_id: self.report,
                revision: page.result.revision,
            }),
            patron_fields: content.personal.clone(),
        };
        let (reader, operator) = (Arc::clone(&self.reader), self.operator);
        let noted = tokio::task::spawn_blocking(move || reader.record_run(operator, run)).await;
        matches!(noted, Ok(Ok(())))
    }

    fn shown(
        &self,
        state: &AppState,
        page: &KeptPage,
        status: StatusCode,
        refusal: Option<&str>,
        lines: Option<ReportRunLines>,
    ) -> Response {
        let t = &state.inner.i18n;
        let KeptPage { result, .. } = page;
        let content = page.content.as_ref();
        let answered = content
            .map(|content| content.answered.clone())
            .unwrap_or_default();
        let texts = [
            ("when", &*moment(state, t, &result.ran_at)),
            ("who", &who(t, result)),
            ("until", &until(t, result)),
        ];
        let html = ReportKept {
            t,
            csrf: &self.session.csrf,
            name: content.map_or(&*page.report, |content| &*content.name),
            action: &address(self.report, self.result),
            run_again: &Saved::Own(self.report).address(),
            about: t.get_texts(
                match (result.emptied, result.until) {
                    (true, _) => "report-kept-emptied",
                    (false, Some(_)) => "report-kept-about",
                    (false, None) => "report-kept-about-no-limit",
                },
                &texts,
            ),
            answers: answered.shown,
            typed: answered.typed,
            refusal,
            result: lines,
            may_delete: page.may_delete,
        };
        (status, [(header::CACHE_CONTROL, "no-store")], render(&html)).into_response()
    }
}

async fn first_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(which): Path<(i64, i64)>,
) -> Response {
    match Reading::new(&state, &headers, which).await {
        Ok(reading) => answer(&state, &reading, &Vec::new()).await,
        Err(response) => *response,
    }
}

async fn other_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(which): Path<(i64, i64)>,
    Form(typed): Form<Typed>,
) -> Response {
    let reading = match Reading::new(&state, &headers, which).await {
        Ok(reading) => reading,
        Err(response) => return *response,
    };
    let token = values(&typed, "csrf").next().unwrap_or_default();
    if !tokens_match(&reading.session.csrf, token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    answer(&state, &reading, &typed).await
}

async fn answer(state: &AppState, reading: &Reading, typed: &Typed) -> Response {
    let t = &state.inner.i18n;
    // A kept result is in the order it was kept in.
    let view = View::read(|name| match name {
        "sort" | "sorted" => None,
        name => values(typed, name).next(),
    });
    if let Some(format) = values(typed, "format").next() {
        let Some(format) = files::Format::named(format, &files::csv_options(t, typed)) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        return reading.download(state, format).await;
    }
    let page = match reading.page(state, view.window()).await {
        Ok(page) => page,
        Err(error) => return not_open(state, reading, error),
    };
    let (view, page) = match view.within(page.result.lines) {
        // Only a form written by hand asks for a page past the end.
        Some(last) => match reading.page(state, last.window()).await {
            Ok(page) => (last, page),
            Err(error) => return not_open(state, reading, error),
        },
        None => (view, page),
    };
    if !reading.note(&page, None).await {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let lines = match &page.content {
        None => None,
        Some(content) => {
            let Some(report) = report_of(t, content) else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            let drawn = match reading.drawn(state, &report, view.window(), content).await {
                Ok(drawn) => drawn,
                Err(error) => return not_open(state, reading, error),
            };
            let file = reading.can_export.then(|| files::csv_options(t, typed));
            let whole = ReportPage {
                heads: content.heads.clone(),
                lines: content.lines.clone(),
                total: page.result.lines,
                totals: content.totals.clone(),
                drawn,
                branches: content.branches.clone(),
                personal: Vec::new(),
            };
            let mut lines = Runs::Blocks(Arc::new(report)).shown(t, view, whole, Vec::new(), file);
            for heading in &mut lines.headings {
                heading.sorts = None;
            }
            Some(lines)
        }
    };
    reading.shown(state, &page, StatusCode::OK, None, lines)
}

/// The report a result is of, which says what its columns are.
pub(super) fn report_of(t: &I18n, content: &Content) -> Option<Checked> {
    definition::open_in(&content.body, &|named| Some(t.get(word(named)))).ok()
}

/// Why a kept result does not open, on a page that says what the account lacks.
fn not_open(state: &AppState, reading: &Reading, error: OpenError) -> Response {
    let t = &state.inner.i18n;
    let (status, why) = match error {
        // Its validity may have ended since the list was shown.
        OpenError::Unknown => (StatusCode::NOT_FOUND, t.get("report-kept-gone")),
        OpenError::Refused(lacks) => refusal(t, &RunError::Refused(lacks)),
        OpenError::Branches(names) => (
            StatusCode::FORBIDDEN,
            t.get_with("report-kept-branches", "branches", &names.join(", ")),
        ),
        OpenError::Funds => (StatusCode::FORBIDDEN, t.get("report-kept-funds")),
        OpenError::Unavailable(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let html = ReportKept {
        t,
        csrf: &reading.session.csrf,
        name: &t.get("report-kept-title"),
        action: &address(reading.report, reading.result),
        run_again: &Saved::Own(reading.report).address(),
        about: String::new(),
        answers: Vec::new(),
        typed: Vec::new(),
        refusal: Some(&why),
        result: None,
        may_delete: false,
    };
    (status, [(header::CACHE_CONTROL, "no-store")], render(&html)).into_response()
}

impl Reading {
    async fn download(&self, state: &AppState, format: files::Format) -> Response {
        let t = &state.inner.i18n;
        let page = match self.page(state, (0, MOST_LINES as u64)).await {
            Ok(page) => page,
            Err(error) => return not_open(state, self, error),
        };
        if !self.can_export {
            let why = files::not_allowed(t);
            return self.shown(state, &page, StatusCode::FORBIDDEN, Some(&why), None);
        }
        let Some(content) = page.content.clone() else {
            return self.shown(state, &page, StatusCode::CONFLICT, None, None);
        };
        let Some(report) = report_of(t, &content) else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
            let why = t.get("studio-run-busy");
            return self.shown(
                state,
                &page,
                StatusCode::TOO_MANY_REQUESTS,
                Some(&why),
                None,
            );
        };
        if !self.note(&page, Some(format.noted)).await {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        match files::of_kept(state, &report, content, format, slot).await {
            Ok(file) => file,
            Err((status, why)) => self.shown(state, &page, status, Some(&why), None),
        }
    }
}

#[derive(serde::Deserialize)]
struct Deletion {
    csrf: String,
}

/// `POST …/guardados/{result}/apagar`.
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(which): Path<(i64, i64)>,
    Form(form): Form<Deletion>,
) -> Response {
    let reading = match Reading::new(&state, &headers, which).await {
        Ok(reading) => reading,
        Err(response) => return *response,
    };
    if !tokens_match(&reading.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let reader = Arc::clone(&reading.reader);
    let (operator, report, result) = (reading.operator, reading.report, reading.result);
    let deleted =
        tokio::task::spawn_blocking(move || reader.delete_result(operator, report, result)).await;
    match deleted {
        Ok(Ok(())) => {
            let back = format!("{}?apagado=1#guardados", Saved::Own(report).address());
            Redirect::to(&back).into_response()
        }
        Ok(Err(PreviewError::Refused | PreviewError::Told(_))) => {
            not_open(&state, &reading, OpenError::Unknown)
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
