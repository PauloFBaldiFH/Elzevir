// SPDX-License-Identifier: GPL-3.0-or-later
//! Asks the questions of a saved report and runs it on the report engine
//! (docs/specs/operations/reports.md, "Report questions" and "Report run").

pub(super) mod files;
mod numbers;
mod sending;

use std::sync::Arc;

use axum::extract::rejection::FormRejection;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::compiler::{CompileError, Filled, Given};
use elzevir_app::reports::definition::{self, Answer, Asked, Checked, Choice, Question};
use elzevir_app::reports::model::CodeList;
use elzevir_app::reports::questions::{MAX_VALUES, Mistake, read};
use elzevir_app::reports::run::{self, Narrow, ReportPage, RunError};
use elzevir_app::reports::sql::{self, SqlError};
use elzevir_app::reports::studio::{
    Cell, Download, Draft, Operation, PreviewError, Run, RunRevision,
};
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::{
    CsvOptions, I18n, ReportAnswer, ReportQuestion, ReportRun, ReportRunLines,
};

pub(super) use numbers::{LIST, open as open_number};

use super::lines::View;
use super::{access, lines, statement};
use crate::budgets::decimal_mark;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where the page of the editor runs its blocks.
pub(super) const TRY: &str = "/equipe/relatorios/estudio/montar/rodar";

/// Room for a list at its limit of values, as a form writes them.
pub(super) const MAX_FORM: usize = 512 * 1024;

/// Which report: one of the operator's own, a revision shared with them, or the blocks as they
/// are on the page of the editor, saved or not.
#[derive(Clone, Copy)]
pub(super) enum Saved {
    Own(i64),
    Received(i64, i64),
    Unsaved,
    /// The rows of a number of another report.
    List,
}

impl Saved {
    pub(super) fn address(self) -> String {
        match self {
            Self::Own(id) => format!("/equipe/relatorios/estudio/{id}/rodar"),
            Self::Received(id, revision) => {
                format!("/equipe/relatorios/estudio/recebido/{id}/{revision}")
            }
            Self::Unsaved => TRY.to_owned(),
            Self::List => LIST.to_owned(),
        }
    }

    /// Whether it comes in the form, and not from the library.
    const fn is_sent(self) -> bool {
        matches!(self, Self::Unsaved | Self::List)
    }

    /// The report, when the account may still open one of its kind.
    fn load(
        self,
        reader: &dyn ReportReader,
        by: StaffId,
        sql: bool,
    ) -> Result<Option<Draft>, ReportError> {
        match self {
            Self::Own(id) => reader.draft(by, id, sql),
            Self::Received(id, revision) => reader.received_draft(by, id, revision),
            Self::Unsaved | Self::List => Ok(None),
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

pub(super) async fn own(
    state: State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    ask(state, headers, Saved::Own(id)).await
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
    /// It as the page of the blocks has it. Nothing for a statement.
    pub(super) blocks: Option<String>,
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
        let blocks = match self {
            Self::Blocks(report) => Some(report),
            Self::Sql(_) => None,
        };
        blocks.into_iter().flat_map(|report| report.questions())
    }

    /// The headings of its columns, given what the run says of them.
    fn headings(&self, t: &I18n, heads: run::Heads) -> Vec<lines::Heading> {
        match self {
            Self::Blocks(report) => lines::headings(t, report, &heads),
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
        let across = match self {
            Self::Blocks(report) => lines::values_across(t, report, &page.heads),
            Self::Sql(_) => None,
        };
        let headings = self.headings(t, std::mem::take(&mut page.heads));
        let sortable = match self {
            Self::Blocks(report) => lines::sortable(report),
            // The statement has its own order.
            Self::Sql(_) => 0,
        };
        let chart = match self {
            Self::Blocks(report) => lines::chart(t, report, &headings, across, &mut page),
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
        keys: run::Keys::default(),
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
    /// For each question, the values to pick from, when it has a list.
    offered: Vec<Option<Offer>>,
}

async fn open(
    state: &AppState,
    headers: &HeaderMap,
    saved: Saved,
    unsaved: Option<Draft>,
) -> Result<Opened, Box<Response>> {
    let refuse = |status: StatusCode| Box::new(status.into_response());
    let (session, account) = access(state, headers).await?;
    let reader = (state.reports.clone()).ok_or_else(|| refuse(StatusCode::NOT_FOUND))?;
    let from = Arc::clone(&reader);
    let operator = account.id;
    let sql = account.permissions.contains(&Permission::ReportSql);
    let loaded = tokio::task::spawn_blocking(move || {
        let draft = match unsaved {
            Some(draft) => Some(draft),
            None => saved.load(from.as_ref(), operator, sql)?,
        };
        let Some(draft) = draft else {
            return Ok(None);
        };
        let report = match draft.mode.as_str() {
            "sql" if runs_here(&draft) => Runs::Sql(draft.body.as_str().into()),
            "blocks" => match definition::open(&draft.body) {
                Ok(report) => Runs::Blocks(Arc::new(report)),
                Err(_) => return Ok(Some((draft, None))),
            },
            _ => return Ok(Some((draft, None))),
        };
        let lists = match &report {
            Runs::Blocks(report) => from.list_choices(lists_of(report))?,
            Runs::Sql(_) => Vec::new(),
        };
        Ok::<_, ReportError>(Some((draft, Some((report, lists)))))
    })
    .await;
    let (draft, report) = match loaded {
        Ok(Ok(Some(loaded))) => loaded,
        Ok(Ok(None)) => return Err(refuse(StatusCode::NOT_FOUND)),
        _ => return Err(refuse(StatusCode::SERVICE_UNAVAILABLE)),
    };
    let Some((report, lists)) = report else {
        // It adds up loans, patrons, or funds, or is a statement over a source of before, and
        // still runs in the form.
        let editor = format!("/equipe/relatorios/estudio?id={}", draft.id);
        return Err(match saved {
            Saved::Own(_) => Box::new(Redirect::to(&editor).into_response()),
            Saved::Received(..) => refuse(StatusCode::NOT_FOUND),
            Saved::Unsaved | Saved::List => refuse(StatusCode::UNPROCESSABLE_ENTITY),
        });
    };
    let t = &state.inner.i18n;
    let offered = match &report {
        Runs::Blocks(report) => offers(t, report, lists),
        Runs::Sql(_) => Vec::new(),
    };
    Ok(Opened {
        session,
        running: Running {
            operator,
            can_export: account.permissions.contains(&Permission::ReportExport),
            reader,
            report,
            blocks: super::editor::in_blocks(&draft.mode, &draft.body),
            name: draft.name,
        },
        saved,
        revision: draft.revision,
        offered,
    })
}

/// The lists of the library that the questions pick from, in order.
pub(super) fn lists_of(report: &Checked) -> Vec<CodeList> {
    (report.questions())
        .filter_map(|(_, asked)| match asked.choice {
            Some(Choice::Named(list)) => Some(list),
            _ => None,
        })
        .collect()
}

/// What each question offers to pick from, with what the lists of [`lists_of`] have.
pub(super) fn offers(t: &I18n, report: &Checked, lists: Vec<Offer>) -> Vec<Option<Offer>> {
    let mut lists = lists.into_iter();
    report
        .questions()
        .map(|(_, asked)| match asked.choice? {
            Choice::Named(_) => lists.next(),
            Choice::Fixed(list) => Some(lines::fixed(t, list)),
            Choice::YesNo => Some(lines::yes_or_no(t)),
        })
        .collect()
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
    Ran(View, Box<ReportPage>),
}

async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    saved: Saved,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    let unsaved = match (saved, &form) {
        (Saved::Unsaved | Saved::List, Ok(Form(typed))) => Some(written(&state.inner.i18n, typed)),
        // The definition is in the form that could not be read.
        (Saved::Unsaved | Saved::List, Err(rejection)) => {
            return rejection.status().into_response();
        }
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
    if matches!(saved, Saved::List)
        && let Some(why) = values(&typed, numbers::REFUSED).next()
    {
        let refusal = Outcome::Refused(why.to_owned());
        return opened.page(&state, StatusCode::UNPROCESSABLE_ENTITY, &typed, refusal);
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
    if let Some(format) = field("format").filter(|_| !saved.is_sent()) {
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
    if let Some(to) = field(sending::TO).filter(|_| matches!(saved, Saved::List)) {
        let to = match opened.destination(&state, to) {
            Ok(to) => to,
            Err(refused) => return refuse(refused),
        };
        let listed = match opened.running.listed(&state, answers, view).await {
            Ok(listed) => listed,
            Err(stopped) => return refuse(stopped.words(t)),
        };
        if !(opened.record(Operation::Browse, None, &listed.personal)).await {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        return opened.sent(&state, to, &listed);
    }
    match opened.running.run(&state, answers, view).await {
        Ok((_, page)) if !opened.record(Operation::Browse, None, &page.personal).await => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
        Ok((view, page)) => opened.page(
            &state,
            StatusCode::OK,
            &typed,
            Outcome::Ran(view, Box::new(page)),
        ),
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
        let read: Vec<_> = self
            .running
            .report
            .questions()
            .zip(&self.offered)
            .map(|((question, asked), offered)| {
                let field = field_of(question);
                let typed: Vec<_> = values(typed, &field).collect();
                let numbers = offered.as_ref().map(|offered| {
                    let numbers = offered.iter().map(|(number, _)| *number);
                    numbers.collect::<Vec<_>>()
                });
                read(asked, &typed, numbers.as_deref(), decimal_mark(t))
            })
            .collect();
        if read.iter().all(Result::is_ok) {
            Ok(read.into_iter().flatten().collect())
        } else {
            Err(read.into_iter().map(Result::err).collect())
        }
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
                Saved::Received(..) | Saved::Unsaved | Saved::List => None,
            },
            unsaved: self.saved.is_sent(),
            patron_fields: personal.iter().map(|&name| name.to_owned()).collect(),
        };
        let recorded: Result<Result<(), PreviewError>, _> =
            tokio::task::spawn_blocking(move || reader.record_run(operator, run)).await;
        matches!(recorded, Ok(Ok(())))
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
        let carried = if matches!(self.saved, Saved::List) {
            numbers::carried(typed)
        } else {
            Vec::new()
        };
        let (mistakes, refusal, result) = match outcome {
            Outcome::NotAsked => (Vec::new(), None, None),
            Outcome::Mistaken(mistakes) => (mistakes, None, None),
            Outcome::Refused(why) => (Vec::new(), Some(why), None),
            Outcome::Ran(view, mut page) => {
                // A file is of a report that is saved.
                let file = (self.running.can_export && !self.saved.is_sent())
                    .then(|| files::csv_options(t, typed));
                let answers = (typed.iter())
                    .filter(|(name, _)| name.starts_with("q."))
                    .cloned()
                    .collect();
                let numbers = match &self.running.report {
                    Runs::Blocks(report) => numbers::Numbers::of(report, &mut page),
                    Runs::Sql(_) => None,
                };
                let mut shown = self.running.report.shown(t, view, *page, answers, file);
                shown.carried.clone_from(&carried);
                self.offer(state, &mut shown);
                if let (Some(numbers), Some(blocks)) = (numbers, &self.running.blocks) {
                    numbers.place(t, &self.running.name, blocks, &mut shown);
                }
                (Vec::new(), None, Some(shown))
            }
        };
        let first_wrong = mistakes.iter().position(Option::is_some);
        let focused = match (&refusal, &result) {
            (None, None) => Some(first_wrong.unwrap_or(0)),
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
            history: match self.saved {
                Saved::Own(id) => Some(id),
                Saved::Received(..) | Saved::Unsaved | Saved::List => None,
            },
            sql: matches!(self.running.report, Runs::Sql(_)),
            received: matches!(self.saved, Saved::Received(..)),
            part,
            about: matches!(self.saved, Saved::List)
                .then(|| values(typed, numbers::ABOUT).next().unwrap_or_default()),
            carried,
            questions,
            refusal,
            result,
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
                        };
                        let asked = run::Asked { filled, skip, most };
                        (reader.run_report(operator, asked)).map_err(Stopped::Blocks)
                    }
                    Runs::Sql(statement) => {
                        let asked = sql::Asked {
                            statement,
                            today,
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
