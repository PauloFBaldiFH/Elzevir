// SPDX-License-Identifier: GPL-3.0-or-later
//! Asks the questions of a saved report and runs it on the report engine
//! (docs/specs/operations/reports.md, "Report questions" and "Report run").

pub(crate) mod address;
pub(super) mod deliver;
pub(super) mod files;
pub(super) mod kept;
pub(crate) mod scheduled;
pub(crate) mod schedules;

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::rejection::FormRejection;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::compiler::{CompileError, Filled, Given};
use elzevir_app::reports::definition::{self, Answer, Asked, Checked, Choice, Named, Question};
use elzevir_app::reports::kept::KeptResult;
use elzevir_app::reports::model::CodeList;
use elzevir_app::reports::questions::{MAX_VALUES, Mistake, read};
use elzevir_app::reports::run::{self, Narrow, ReportPage, RunError};
use elzevir_app::reports::sql::{self, SqlError};
use elzevir_app::reports::studio::{
    Cell, Download, Draft, Operation, PreviewError, Run, RunRevision,
};
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::amount::DecimalMark;
use elzevir_web_templates::{
    CsvOptions, I18n, KeptList, ReportAnswer, ReportQuestion, ReportRun, ReportRunLines,
};

use super::lines::View;
use super::{lines, run_access, statement};
use crate::budgets::decimal_mark;
use crate::refusal::lacks;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where the page of the editor runs its blocks.
pub(super) const TRY: &str = "/equipe/relatorios/estudio/montar/rodar";

/// Room for a list at its limit of values, as a form writes them.
pub(super) const MAX_FORM: usize = 512 * 1024;

/// Which report: one of the operator's own or of the institution, a revision shared with them,
/// or the blocks as they are on the page of the editor, saved or not.
#[derive(Clone, Copy)]
pub(super) enum Saved {
    Own(i64),
    Received(i64, i64),
    Unsaved,
}

impl Saved {
    pub(super) fn address(self) -> String {
        match self {
            Self::Own(id) => format!("/equipe/relatorios/estudio/{id}/rodar"),
            Self::Received(id, revision) => {
                format!("/equipe/relatorios/estudio/recebido/{id}/{revision}")
            }
            Self::Unsaved => TRY.to_owned(),
        }
    }

    /// The report, when `by` may still open one of its kind. Without the Studio (`writes`), only
    /// one of the institution.
    fn load(
        self,
        reader: &dyn ReportReader,
        by: StaffId,
        writes: bool,
        sql: bool,
    ) -> Result<Option<Draft>, ReportError> {
        match self {
            Self::Own(id) if writes => reader.draft(by, id, sql),
            Self::Own(id) => Ok(reader
                .history(by, id, None, sql)?
                .filter(|history| history.of_institution)
                .map(|history| history.selected)),
            Self::Received(..) if !writes => Ok(None),
            Self::Received(id, revision) => reader.received_draft(by, id, revision),
            Self::Unsaved => Ok(None),
        }
    }
}

/// Whether this report opens on the page that asks its questions and runs it.
pub(super) fn runs_here(draft: &Draft) -> bool {
    match draft.mode.as_str() {
        "blocks" => definition::open(&draft.body).is_ok(),
        mode => mode == "sql" && !sql::reads_sample(&draft.body),
    }
}

/// The values of a list, each a number with its name.
pub(super) type Offer = Vec<(i64, String)>;

/// What was answered: the values of each field of the form.
type Typed = Vec<(String, String)>;

/// What was just done to a report, on the page it leads back to.
#[derive(serde::Deserialize)]
pub(super) struct Told {
    /// One of its kept results was deleted.
    apagado: Option<String>,
}

pub(super) async fn own(
    state: State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(told): Query<Told>,
) -> Response {
    match open(&state, &headers, Saved::Own(id), None).await {
        Ok(mut opened) => {
            opened.deleted = told.apagado.is_some();
            opened.page(&state, StatusCode::OK, &Vec::new(), Outcome::NotAsked)
        }
        Err(response) => *response,
    }
}

pub(super) async fn run_own(
    state: State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    answer(state, headers, Saved::Own(id), form).await
}

pub(super) async fn run_received(
    state: State<AppState>,
    headers: HeaderMap,
    Path((id, revision)): Path<(i64, i64)>,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    answer(state, headers, Saved::Received(id, revision), form).await
}

/// Runs the blocks as they are, and answers with the part of the page that goes beside them.
pub(super) async fn run_unsaved(
    state: State<AppState>,
    headers: HeaderMap,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    answer(state, headers, Saved::Unsaved, form).await
}

/// A report, and who runs it.
pub(super) struct Running {
    pub(super) operator: StaffId,
    pub(super) can_export: bool,
    pub(super) reader: Arc<dyn ReportReader>,
    pub(super) report: Runs,
    /// Its title, which a file is named after.
    pub(super) name: String,
}

/// What a report is written in, ready to run.
#[derive(Clone)]
pub(super) enum Runs {
    Blocks(Arc<Checked>),
    /// A statement over the relations of the report model.
    Sql(Arc<str>),
}

impl Runs {
    fn questions(&self) -> impl Iterator<Item = (&Question, Asked)> {
        (self.blocks()).into_iter().flat_map(Checked::questions)
    }

    /// The blocks, of a report written in them.
    fn blocks(&self) -> Option<&Checked> {
        match self {
            Self::Blocks(report) => Some(report),
            Self::Sql(_) => None,
        }
    }

    /// The headings of its columns, given what the run says of them.
    fn headings(&self, t: &I18n, heads: run::Heads) -> Vec<lines::Heading> {
        match self {
            Self::Blocks(report) => lines::headings(t, report, heads),
            Self::Sql(_) => lines::as_written(heads),
        }
    }

    /// A page of it as the person reads it.
    pub(super) fn shown(
        &self,
        t: &I18n,
        view: View,
        mut page: ReportPage,
        answers: Vec<(String, String)>,
        file: Option<CsvOptions>,
    ) -> ReportRunLines {
        let headings = self.headings(t, std::mem::take(&mut page.heads));
        let sortable = match self {
            Self::Blocks(report) => lines::sortable(report),
            // The statement has its own order.
            Self::Sql(_) => 0,
        };
        let chart = match self {
            Self::Blocks(report) => lines::chart(t, report, &headings, &mut page),
            Self::Sql(_) => None,
        };
        ReportRunLines {
            chart,
            ..lines::shown(t, (headings, sortable), view, page, answers, file)
        }
    }
}

/// The names a statement gives its columns, as a report of blocks gives its values across.
fn answered(page: sql::SqlPage) -> ReportPage {
    ReportPage {
        heads: (page.headings.into_iter())
            .map(|name| Some(Cell::Text(name)))
            .collect(),
        lines: page.lines,
        total: page.total,
        totals: None,
        drawn: Vec::new(),
        branches: page.branches,
        personal: page.personal,
    }
}

/// Why a report did not run.
pub(super) enum Stopped {
    /// Two are running already.
    Busy,
    Failed,
    Blocks(RunError),
    Sql(SqlError),
}

impl Stopped {
    pub(super) fn words(&self, t: &I18n) -> Refused {
        match self {
            Self::Busy => (StatusCode::TOO_MANY_REQUESTS, t.get("studio-run-busy")),
            Self::Failed => (StatusCode::SERVICE_UNAVAILABLE, t.get("studio-run-failed")),
            Self::Blocks(error) => refusal(t, error),
            Self::Sql(error) => statement::refusal(t, error),
        }
    }
}

/// Why there is nothing to show, in the words of the page.
pub(super) type Refused = (StatusCode, String);

/// A report found in the library, with what its questions offer.
struct Opened {
    session: ActiveSession,
    running: Running,
    saved: Saved,
    revision: i64,
    /// Its text.
    body: String,
    /// What is kept of it today.
    kept: Vec<KeptResult>,
    /// Whether one of those was just deleted.
    deleted: bool,
    /// Whether the account writes reports, and does not only run them.
    writes: bool,
    /// For each question, the values to pick from, when it has a list.
    offered: Vec<Option<Offer>>,
}

/// The key of what a report of version 1 calls something the names of its lists do not say.
pub(super) const fn word(named: Named) -> &'static str {
    match named {
        Named::Column(field) => field.dictionary_entry().1,
        Named::From => "studio-ready-from",
        Named::To => "studio-ready-to",
        Named::Since => "studio-ready-since",
    }
}

async fn open(
    state: &AppState,
    headers: &HeaderMap,
    saved: Saved,
    unsaved: Option<Draft>,
) -> Result<Opened, Box<Response>> {
    let refuse = |status: StatusCode| Box::new(status.into_response());
    let (session, account) = run_access(state, headers).await?;
    let writes = account.permissions.contains(&Permission::ReportStudio);
    if matches!(saved, Saved::Unsaved) && !writes {
        return Err(Box::new(lacks(&[Permission::ReportStudio])));
    }
    let reader = (state.reports.clone()).ok_or_else(|| refuse(StatusCode::NOT_FOUND))?;
    let from = Arc::clone(&reader);
    let operator = account.id;
    let words = state.clone();
    let permissions = account.permissions.clone();
    let sql = account.permissions.contains(&Permission::ReportSql);
    let today = crate::patrons::today(state);
    let loaded = tokio::task::spawn_blocking(move || {
        let draft = match unsaved {
            Some(draft) => Some(draft),
            None => saved.load(from.as_ref(), operator, writes, sql)?,
        };
        let Some(draft) = draft else {
            return Ok(None);
        };
        let report = match draft.mode.as_str() {
            "sql" if runs_here(&draft) => Runs::Sql(draft.body.as_str().into()),
            "blocks" => match definition::open_in(&draft.body, &|named| {
                Some(words.inner.i18n.get(word(named)))
            }) {
                Ok(report) => Runs::Blocks(Arc::new(report)),
                Err(_) => return Ok(Some((draft, None))),
            },
            _ => return Ok(Some((draft, None))),
        };
        let lists = match &report {
            Runs::Blocks(report) => from.list_choices(lists_of(report, &permissions))?,
            Runs::Sql(_) => Vec::new(),
        };
        let kept = match saved {
            Saved::Own(id) => from.kept_results(operator, id, today)?,
            // A copy of one's own keeps its results.
            Saved::Received(..) | Saved::Unsaved => Vec::new(),
        };
        Ok::<_, ReportError>(Some((draft, Some((report, lists, kept)))))
    })
    .await;
    let (draft, report) = match loaded {
        Ok(Ok(Some(loaded))) => loaded,
        Ok(Ok(None)) => return Err(refuse(StatusCode::NOT_FOUND)),
        _ => return Err(refuse(StatusCode::SERVICE_UNAVAILABLE)),
    };
    let Some((report, lists, kept)) = report else {
        // It adds up loans, patrons, or funds, or is a statement over a source of before, and
        // still runs in the form.
        let editor = format!("/equipe/relatorios/estudio?id={}", draft.id);
        return Err(match saved {
            Saved::Own(_) if !writes => Box::new(lacks(&[Permission::ReportStudio])),
            Saved::Own(_) => Box::new(Redirect::to(&editor).into_response()),
            Saved::Received(..) => refuse(StatusCode::NOT_FOUND),
            Saved::Unsaved => refuse(StatusCode::UNPROCESSABLE_ENTITY),
        });
    };
    let t = &state.inner.i18n;
    let offered = match &report {
        Runs::Blocks(report) => offers(t, report, lists, &account.permissions),
        Runs::Sql(_) => Vec::new(),
    };
    Ok(Opened {
        session,
        running: Running {
            operator,
            can_export: account.permissions.contains(&Permission::ReportExport),
            reader,
            report,
            name: draft.name,
        },
        saved,
        revision: draft.revision,
        body: draft.body,
        kept,
        deleted: false,
        writes,
        offered,
    })
}

/// Whether an account sees the names of a list. Where the field is not for it, the list is not
/// shown to it, and the report is refused when it runs.
fn named(asked: &Asked, permissions: &BTreeSet<Permission>) -> bool {
    asked.field.exposure.open_to(permissions)
}

/// The lists of the library that the questions pick from, in order, of those the account sees.
pub(super) fn lists_of(report: &Checked, permissions: &BTreeSet<Permission>) -> Vec<CodeList> {
    (report.questions())
        .filter_map(|(_, asked)| match asked.choice {
            Some(Choice::Named(list)) if named(&asked, permissions) => Some(list),
            _ => None,
        })
        .collect()
}

/// What each question offers to pick from, with what the lists of [`lists_of`] have.
pub(super) fn offers(
    t: &I18n,
    report: &Checked,
    lists: Vec<Offer>,
    permissions: &BTreeSet<Permission>,
) -> Vec<Option<Offer>> {
    let mut lists = lists.into_iter();
    report
        .questions()
        .map(|(_, asked)| match asked.choice? {
            Choice::Named(_) if named(&asked, permissions) => lists.next(),
            Choice::Named(_) => None,
            Choice::Fixed(list) => Some(lines::fixed(t, list)),
            Choice::YesNo => Some(lines::yes_or_no(t)),
        })
        .collect()
}

/// Every answer, or what is wrong with each one that is.
fn given<'a>(
    questions: impl Iterator<Item = (&'a Question, Asked)>,
    offered: &[Option<Offer>],
    typed: &Typed,
    mark: DecimalMark,
) -> Result<Vec<Vec<Given>>, Vec<Option<Mistake>>> {
    let read: Vec<_> = (questions.zip(offered))
        .map(|((question, asked), offered)| {
            let field = field_of(question);
            let typed: Vec<_> = values(typed, &field).collect();
            let numbers = offered.as_ref().map(|offered| {
                let numbers = offered.iter().map(|(number, _)| *number);
                numbers.collect::<Vec<_>>()
            });
            read(asked, &typed, numbers.as_deref(), mark)
        })
        .collect();
    if read.iter().all(Result::is_ok) {
        Ok(read.into_iter().flatten().collect())
    } else {
        Err(read.into_iter().map(Result::err).collect())
    }
}

/// The page before anything is answered.
pub(super) async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    saved: Saved,
) -> Response {
    match open(&state, &headers, saved, None).await {
        Ok(opened) => opened.page(&state, StatusCode::OK, &Vec::new(), Outcome::NotAsked),
        Err(response) => *response,
    }
}

/// What came of the answers.
enum Outcome {
    NotAsked,
    /// What is wrong with each answer, when any is.
    Mistaken(Vec<Option<Mistake>>),
    Refused(String),
    Ran(View, ReportPage),
}

async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    saved: Saved,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    let unsaved = match (saved, &form) {
        (Saved::Unsaved, Ok(Form(typed))) => Some(written(&state.inner.i18n, typed)),
        // The definition is in the form that could not be read.
        (Saved::Unsaved, Err(rejection)) => return rejection.status().into_response(),
        _ => None,
    };
    let opened = match open(&state, &headers, saved, unsaved).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let typed = match form {
        Ok(Form(typed)) => typed,
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            let refusal = Outcome::Refused(t.get("studio-run-too-long"));
            return opened.page(&state, rejection.status(), &Vec::new(), refusal);
        }
        Err(rejection) => return rejection.into_response(),
    };
    let token = values(&typed, "csrf").next().unwrap_or_default();
    if !tokens_match(&opened.session.csrf, token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // The answers come from elsewhere, for the person to check before anything runs.
    if values(&typed, "fill").next().is_some() {
        return opened.page(&state, StatusCode::OK, &typed, Outcome::NotAsked);
    }
    // The page of the editor asks for the questions the first time, with nothing to answer yet.
    if matches!(saved, Saved::Unsaved)
        && !opened.offered.is_empty()
        && values(&typed, "asked").next().is_none()
    {
        return opened.page(&state, StatusCode::OK, &typed, Outcome::NotAsked);
    }
    let answers = match opened.read(t, &typed) {
        Ok(answers) => answers,
        Err(mistakes) => {
            let outcome = Outcome::Mistaken(mistakes);
            return opened.page(&state, StatusCode::UNPROCESSABLE_ENTITY, &typed, outcome);
        }
    };
    let field = |name| values(&typed, name).next();
    let view = View::read(field);
    let refuse = |(status, why)| opened.page(&state, status, &typed, Outcome::Refused(why));
    if let Some(format) = field("format").filter(|_| !matches!(saved, Saved::Unsaved)) {
        let Some(format) = files::Format::named(format, &files::csv_options(t, &typed)) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let noted = Some(format.noted);
        let (file, personal) = match opened.running.download(&state, answers, view, format).await {
            Ok(file) => file,
            Err(stopped) => return refuse(stopped.words(t)),
        };
        if !opened.record(Operation::Full, noted, &personal).await {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        return file;
    }
    match opened.running.run(&state, answers, view).await {
        Ok((_, page)) if !opened.record(Operation::Browse, None, &page.personal).await => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
        Ok((view, page)) => opened.page(&state, StatusCode::OK, &typed, Outcome::Ran(view, page)),
        Err(stopped) => refuse(stopped.words(t)),
    }
}

/// The report the page of the editor sends with the form.
fn written(t: &I18n, typed: &Typed) -> Draft {
    let field = |name| values(typed, name).next().unwrap_or_default().trim();
    let name = match field("name") {
        "" => t.get("studio-editor-title"),
        name => name.to_owned(),
    };
    Draft {
        id: 0,
        revision: 0,
        name,
        mode: "blocks".into(),
        body: field("definition").to_owned(),
    }
}

/// The values of one field of the form.
fn values<'a>(typed: &'a Typed, field: &'a str) -> impl Iterator<Item = &'a str> {
    typed
        .iter()
        .filter(move |(name, _)| name == field)
        .map(|(_, value)| value.as_str())
}

pub(super) fn field_of(question: &Question) -> String {
    format!("q.{}", question.name)
}

impl Opened {
    /// Every answer, or what is wrong with each one that is.
    fn read(&self, t: &I18n, typed: &Typed) -> Result<Vec<Vec<Given>>, Vec<Option<Mistake>>> {
        given(
            self.running.report.questions(),
            &self.offered,
            typed,
            decimal_mark(t),
        )
    }

    /// Notes that the report ran, with the personal fields it read and without its answers. Its
    /// lines leave only once it is noted.
    async fn record(
        &self,
        operation: Operation,
        download: Option<Download>,
        personal: &[&'static str],
    ) -> bool {
        let reader = Arc::clone(&self.running.reader);
        let operator = self.running.operator;
        let run = Run {
            sql: matches!(self.running.report, Runs::Sql(_)),
            operation,
            download,
            saved: match self.saved {
                Saved::Own(report_id) => Some(RunRevision {
                    report_id,
                    revision: self.revision,
                }),
                Saved::Received(..) | Saved::Unsaved => None,
            },
            unsaved: matches!(self.saved, Saved::Unsaved),
            patron_fields: personal.iter().map(|&name| name.to_owned()).collect(),
        };
        let recorded: Result<Result<(), PreviewError>, _> =
            tokio::task::spawn_blocking(move || reader.record_run(operator, run)).await;
        matches!(recorded, Ok(Ok(())))
    }

    /// Whether what it gives can be kept.
    fn keeps(&self) -> bool {
        self.running.report.blocks().is_some()
    }

    fn page(
        &self,
        state: &AppState,
        status: StatusCode,
        typed: &Typed,
        outcome: Outcome,
    ) -> Response {
        let t = &state.inner.i18n;
        let part = matches!(self.saved, Saved::Unsaved);
        let (mistakes, refusal, result) = match outcome {
            Outcome::NotAsked => (Vec::new(), None, None),
            Outcome::Mistaken(mistakes) => (mistakes, None, None),
            Outcome::Refused(why) => (Vec::new(), Some(why), None),
            Outcome::Ran(view, page) => {
                // A file is of a report that is saved.
                let file = (self.running.can_export && !part).then(|| files::csv_options(t, typed));
                let answers = typed
                    .iter()
                    .filter(|(name, _)| name.starts_with("q."))
                    .cloned()
                    .collect();
                let mut shown = (self.running.report).shown(t, view, page, answers, file);
                shown.keep = match (self.saved, &self.running.report) {
                    (Saved::Own(id), Runs::Blocks(_)) => Some(kept::list_of(id)),
                    // Whose data a statement read is not known, so it could not leave with them.
                    _ => None,
                };
                (Vec::new(), None, Some(shown))
            }
        };
        let first_wrong = mistakes.iter().position(Option::is_some);
        let focused = match (&refusal, &result) {
            (None, None) if !self.deleted => Some(first_wrong.unwrap_or(0)),
            _ => None,
        };
        let questions = self
            .running
            .report
            .questions()
            .zip(&self.offered)
            .enumerate()
            .map(|(at, ((question, asked), offered))| ReportQuestion {
                name: question.name.clone(),
                label: (question.title.clone()).unwrap_or_else(|| label(t, asked)),
                input: input(t, asked, offered.as_deref(), typed, &field_of(question)),
                mistake: (mistakes.get(at).copied().flatten()).map(|wrong| explain(t, wrong)),
                focus: focused == Some(at),
            })
            .collect();
        let page = ReportRun {
            t,
            csrf: &self.session.csrf,
            name: &self.running.name,
            action: &self.saved.address(),
            writes: self.writes,
            changes: match self.saved {
                Saved::Own(id) if self.writes => {
                    Some((id, matches!(self.running.report, Runs::Sql(_))))
                }
                _ => None,
            },
            received: matches!(self.saved, Saved::Received(..)),
            part,
            questions,
            refusal,
            result,
            schedules: match self.saved {
                Saved::Own(id) if self.keeps() => Some(schedules::list_of(id)),
                _ => None,
            },
            kept: match self.saved {
                // A statement keeps nothing, though the report may have been of blocks before.
                Saved::Own(id) if self.keeps() || !self.kept.is_empty() => Some(KeptList {
                    rows: kept::rows(state, id, &self.kept),
                    deleted: self.deleted,
                }),
                _ => None,
            },
        };
        let head = [(header::CACHE_CONTROL, "no-store")];
        if part {
            (status, head, render(&page.as_asked())).into_response()
        } else {
            (status, head, render(&page)).into_response()
        }
    }
}

impl Running {
    /// The report in the order asked for, and the view without an order it does not take.
    fn sorted(&self, mut view: View) -> (View, Runs) {
        let sorted = match &self.report {
            Runs::Blocks(report) => view.sorted(report),
            Runs::Sql(_) => view.unsorted(),
        };
        let sorted = sorted.map(|report| Runs::Blocks(Arc::new(report)));
        (view, sorted.unwrap_or_else(|| self.report.clone()))
    }

    /// One page of the report, the last one when the page asked for is past the end.
    pub(super) async fn run(
        &self,
        state: &AppState,
        answers: Vec<Vec<Given>>,
        view: View,
    ) -> Result<(View, ReportPage), Stopped> {
        let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
            return Err(Stopped::Busy);
        };
        let (view, report) = self.sorted(view);
        let reader = Arc::clone(&self.reader);
        let operator = self.operator;
        let today = crate::patrons::today(state);
        let funds = state.inner.config.fund_values;
        let ran = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let page = |view: View| {
                let (skip, most) = view.window();
                match &report {
                    Runs::Blocks(report) => {
                        let filled = Filled {
                            report,
                            answers: &answers,
                            today,
                            funds,
                        };
                        let asked = run::Asked { filled, skip, most };
                        (reader.run_report(operator, asked)).map_err(Stopped::Blocks)
                    }
                    Runs::Sql(statement) => {
                        let asked = sql::Asked {
                            statement,
                            today,
                            funds,
                            skip,
                            most,
                        };
                        (reader.run_sql(operator, asked))
                            .map(answered)
                            .map_err(Stopped::Sql)
                    }
                }
            };
            let first = page(view)?;
            match view.within(first.total) {
                Some(last) => Ok((last, page(last)?)),
                None => Ok((view, first)),
            }
        })
        .await;
        ran.unwrap_or(Err(Stopped::Failed))
    }
}

/// The words of a question whose author gave none.
pub(super) fn label(t: &I18n, asked: Asked) -> String {
    match (asked.choice, asked.through) {
        // A branch is asked for by what it is to the Item, not by its number.
        (Some(Choice::Named(_)), Some(relation)) if asked.field.name == "id" => {
            t.get(relation.label)
        }
        (_, through) => {
            let name = lines::heading(t, through, asked.field, asked.part);
            match asked.measure {
                Some(of) => lines::measuring(t, &of, &name),
                None => name,
            }
        }
    }
}

fn input(
    t: &I18n,
    asked: Asked,
    offered: Option<&[(i64, String)]>,
    typed: &Typed,
    field: &str,
) -> ReportAnswer {
    if let Some(offered) = offered {
        let picked: Vec<_> = values(typed, field).collect();
        let options = offered
            .iter()
            .map(|(number, name)| {
                let is_picked = picked.contains(&number.to_string().as_str());
                (*number, name.clone(), is_picked)
            })
            .collect();
        return if asked.several {
            ReportAnswer::Any(options)
        } else {
            ReportAnswer::One(options)
        };
    }
    let value = values(typed, field).next().unwrap_or_default().to_owned();
    if asked.several {
        let hint = match asked.answer {
            Answer::Day => "studio-ask-list-days",
            Answer::Text | Answer::Number | Answer::Amount => "studio-ask-list",
        };
        return ReportAnswer::List {
            value,
            hint: t.get(hint),
        };
    }
    let keyboard = match asked.answer {
        Answer::Day => return ReportAnswer::Day(value),
        Answer::Text => "text",
        Answer::Number => "numeric",
        Answer::Amount => "decimal",
    };
    ReportAnswer::Line { value, keyboard }
}

fn explain(t: &I18n, mistake: Mistake) -> String {
    match mistake {
        Mistake::Missing => t.get("studio-ask-missing"),
        Mistake::NotOffered => t.get("studio-ask-not-offered"),
        Mistake::Several => t.get("studio-ask-several"),
        Mistake::TooMany { given } => t.get_numbers(
            "studio-ask-too-many",
            &[("given", given as u64), ("most", MAX_VALUES as u64)],
        ),
        Mistake::NotOne { expected, line } => {
            let why = t.get(match expected {
                Answer::Text => "studio-ask-missing",
                Answer::Number => "studio-ask-number",
                Answer::Day => "studio-ask-day",
                Answer::Amount => "studio-ask-amount",
            });
            match line {
                Some(line) => t.get_count_and_texts(
                    "studio-ask-line",
                    ("line", line as u64),
                    &[("why", &why)],
                ),
                None => why,
            }
        }
    }
}

pub(super) fn refusal(t: &I18n, error: &RunError) -> (StatusCode, String) {
    match error {
        RunError::NotAllowed => (StatusCode::FORBIDDEN, t.get("studio-run-not-allowed")),
        RunError::Refused(CompileError::Forbidden { field, permission }) => {
            let permission = t.get(&format!("staff-permission-{}", permission.as_str()));
            let texts = [("field", &*t.get(field)), ("permission", &permission)];
            (
                StatusCode::FORBIDDEN,
                t.get_texts("studio-run-forbidden", &texts),
            )
        }
        RunError::Refused(CompileError::Closed { entity, permission }) => {
            let permission = t.get(&format!("staff-permission-{}", permission.as_str()));
            let texts = [("entity", &*t.get(entity)), ("permission", &permission)];
            (
                StatusCode::FORBIDDEN,
                t.get_texts("studio-run-closed", &texts),
            )
        }
        // The answers were read against the same questions a moment ago.
        RunError::Refused(CompileError::Answers { .. } | CompileError::WrongAnswer(_)) => {
            (StatusCode::CONFLICT, t.get("studio-run-changed"))
        }
        RunError::TooSlow { limit, advice } => {
            let key = match advice {
                Narrow::AddFilter => "studio-run-slow-no-filter",
                Narrow::TightenFilter => "studio-run-slow",
            };
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                t.get_numbers(key, &[("seconds", limit.as_secs())]),
            )
        }
        RunError::TooWide { most } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get_numbers(
                "studio-run-too-wide",
                &[("most", u64::try_from(*most).unwrap_or(u64::MAX))],
            ),
        ),
        RunError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, t.get("studio-run-failed")),
    }
}
