// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/tarefas`: what the server does by itself, when it last did it, when it
//! does it again, and "Run now"; and `/equipe/admin/tarefas/{number}`, the runs of one task
//! (docs/specs/operations/tasks.md, items 14 to 20). Neither names a patron, nor a record but
//! the Items of item 19a.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::staff::Permission;
use elzevir_app::tasks::{
    AskedRun, BackupReminder, Behind, Cadence, CopyTrouble, IndexState, RUNS_PER_PAGE, RunsAsk,
    RunsPage, Task, TaskHistory, TaskOutcome, TaskPast, TaskReadError, TaskRun, TaskRunner,
    TaskSchedule, TaskSwitch, backup_reminder, behind, next_run,
};
use elzevir_app::unread_loans::{UnreadLoanDesk, UnreadLoans};
use elzevir_web_templates::{
    I18n, Notice, NoticeTab, PendingChip, RunLine, StaffTaskRuns, StaffTasks, TaskIndex, TaskRow,
};
use jiff::civil::Date;
use jiff::{Timestamp, Zoned};
use serde::Deserialize;

use crate::patrons::shown;
use crate::report_studio::schedules;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render, unread_loans};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/admin/tarefas";

/// Most pages asked for.
const MAX_PAGE: usize = 100_000;

/// The history of the tasks and the server that runs them.
#[derive(Clone)]
pub(crate) struct Ports {
    /// Reads the history.
    pub history: Arc<dyn TaskHistory>,
    /// Runs the tasks.
    pub runner: Arc<dyn TaskRunner>,
    /// The loans whose due date cannot be read.
    pub loans: Arc<dyn UnreadLoanDesk>,
}

/// The pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(list).post(run_now))
        .route(unread_loans::PATH, post(unread_loans::give))
        .route("/equipe/admin/tarefas/{number}", get(runs))
}

/// The address of a task's runs.
pub(crate) fn page_of(number: i64) -> String {
    format!("{PATH}/{number}")
}

/// Whether the operator sees and runs the tasks.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.server.tasks.is_some() && session.identity.can(Permission::Tasks)
}

/// The signed-in operator and the tasks, or the answer that ends the request.
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Ports), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(ports) = state.server.tasks.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Tasks) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Tasks])));
    }
    Ok((session, ports))
}

/// What the page knows of one task.
struct Known {
    task: Task,
    switch: TaskSwitch,
    schedule: TaskSchedule,
    past: TaskPast,
}

impl Known {
    fn read(ports: &Ports, task: Task) -> Result<Self, TaskReadError> {
        Ok(Self {
            task,
            switch: ports.runner.switch(task),
            schedule: ports.runner.schedule(task),
            past: ports.history.past(task)?,
        })
    }

    fn behind(&self, now: &Zoned) -> Option<Behind> {
        behind(self.task, self.switch, self.schedule, &self.past, now)
    }

    /// Whether the task is a daily one that was already done today.
    fn done_today(&self, now: &Zoned) -> bool {
        self.task.cadence() == Cadence::Daily && self.past.last_done == Some(now.date())
    }

    fn runs(&self) -> bool {
        self.past
            .last
            .as_ref()
            .is_some_and(|last| last.outcome.is_none())
    }
}

/// Every task, how the search index follows the database, and the loans nobody can read.
struct All {
    tasks: Vec<Known>,
    loans: UnreadLoans,
    index: Option<IndexState>,
}

impl All {
    fn read(ports: &Ports) -> Result<Self, TaskReadError> {
        let tasks = Task::ALL.iter().map(|task| Known::read(ports, *task));
        Ok(Self {
            tasks: tasks.collect::<Result<_, _>>()?,
            loans: ports
                .loans
                .unread_loans()
                .map_err(|error| TaskReadError(error.to_string()))?,
            index: ports.runner.index(),
        })
    }

    /// How many need attention (items 19, 19a and 22).
    fn behind(&self, now: &Zoned) -> u64 {
        let tasks = self.tasks.iter().filter(|one| one.behind(now).is_some());
        number(
            tasks.count()
                + usize::from(index_behind(self.index))
                + usize::from(self.loans.total > 0),
        )
    }
}

/// Whether the search index needs attention: the last try failed, or nothing is known.
fn index_behind(index: Option<IndexState>) -> bool {
    index.is_none_or(|index| index.failed)
}

pub(crate) fn now(state: &AppState) -> Zoned {
    Timestamp::now().to_zoned(state.inner.config.time_zone.clone())
}

/// `GET /equipe/admin/tarefas`.
///
/// Koha: `admin/background_jobs.pl`, for what a person asked; what cron runs has no page.
pub(crate) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, ports)) => show(&state, &session, ports, Asked::Nothing).await,
        Err(response) => *response,
    }
}

/// The posted form: the task to run now.
#[derive(Deserialize)]
pub(crate) struct RunNow {
    csrf: String,
    tarefa: i64,
}

/// `POST /equipe/admin/tarefas`: runs the task and shows the list anew under the result
/// (items 17 and 18).
pub(crate) async fn run_now(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RunNow>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(task) = Task::from_number(form.tarefa) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let staff = session.identity.id;
    let runner = Arc::clone(&ports.runner);
    let Ok(ran) = tokio::task::spawn_blocking(move || runner.run_now(task, staff)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    show(&state, &session, ports, Asked::Run(task, ran)).await
}

/// What the list answers.
pub(crate) enum Asked {
    /// Nothing: the page was opened.
    Nothing,
    /// A run.
    Run(Task, AskedRun),
    /// A due date for a loan: what came of it, and the row whose day is in doubt.
    DueDate(Notice, Option<unread_loans::Typed>),
}

/// The list, under the result of what was asked for.
pub(crate) async fn show(
    state: &AppState,
    session: &ActiveSession,
    ports: Ports,
    asked: Asked,
) -> Response {
    let now = now(state);
    let (from, at, operator) = (state.clone(), now.clone(), session.identity.id);
    let read = tokio::task::spawn_blocking(move || {
        let all = All::read(&ports).ok()?;
        Some((all, schedules::every(&from, operator, &at).ok()?))
    });
    let Ok(Some((all, schedules))) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let run = |task, ran| {
        let next = all
            .tasks
            .iter()
            .find(|known| known.task == task)
            .and_then(|known| next_run(task, known.schedule, &known.past, &now));
        answer(t, task, ran, next.as_ref())
    };
    let (notice, typed) = match asked {
        Asked::Nothing => (None, None),
        Asked::Run(task, ran) => (Some(run(task, ran)), None),
        Asked::DueDate(notice, typed) => (Some(notice), typed),
    };
    let refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = render(&StaffTasks {
        t,
        csrf: &session.csrf,
        notice,
        // The index is one more thing the server does by itself.
        total: number(all.tasks.len() + 1),
        behind: all.behind(&now),
        rows: all.tasks.iter().map(|known| row(t, known, &now)).collect(),
        index: index_row(t, all.index),
        loans: unread_loans::section(t, session, &all.loans, typed.as_ref()),
        schedules,
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The tasks that need attention, for the hub's "Pending" section (item 19); `None` when
/// the history could not be read.
pub(crate) async fn late_count(state: &AppState) -> Option<u64> {
    let ports = state.server.tasks.clone()?;
    let all = tokio::task::spawn_blocking(move || All::read(&ports))
        .await
        .ok()?
        .ok()?;
    Some(all.behind(&now(state)))
}

/// One of the copies, or the check of the database, for the page of the system's health.
pub(crate) struct CopyHealth {
    /// When it was last made, and with what result.
    pub last: String,
    /// Why it needs attention, and what to do.
    pub behind: Option<String>,
    /// Whether it was ever made.
    pub ever: bool,
    /// The library chose no place for it.
    pub off: bool,
}

/// The tasks, for the page of the system's health
/// (docs/specs/operations/system-health.md, items 6 and 7).
pub(crate) struct TasksHealth {
    /// How many there are, without the copies.
    pub total: u64,
    /// How many of them need attention.
    pub behind: u64,
    /// The backup.
    pub backup: CopyHealth,
    /// The copy that leaves the computer.
    pub remote: CopyHealth,
    /// The backup opened aside to prove that it can be restored.
    pub rehearsal: CopyHealth,
    /// The daily check of the database.
    pub database: CopyHealth,
}

/// How the tasks are; `None` when their history could not be read.
pub(crate) async fn health(state: &AppState, now: &Zoned) -> Option<TasksHealth> {
    let ports = state.server.tasks.clone()?;
    let all = tokio::task::spawn_blocking(move || All::read(&ports))
        .await
        .ok()?
        .ok()?;
    let copy = |task: Task| {
        let known = all.tasks.iter().find(|known| known.task == task)?;
        let row = row(&state.inner.i18n, known, now);
        Some(CopyHealth {
            last: row.last,
            behind: row.behind,
            ever: known.past.last_done.is_some(),
            off: known.switch == TaskSwitch::Off,
        })
    };
    let (backup, remote) = (copy(Task::Backup)?, copy(Task::RemoteCopy)?);
    let rehearsal = copy(Task::RestoreRehearsal)?;
    let database = copy(Task::DatabaseCheck)?;
    // What is of the backup, and of the database, is told in a row of its own.
    let own = || {
        let elsewhere = [Task::RestoreRehearsal, Task::DatabaseCheck];
        all.tasks
            .iter()
            .filter(move |known| known.task.has_runs() && !elsewhere.contains(&known.task))
    };
    Some(TasksHealth {
        total: number(own().count()),
        behind: number(own().filter(|known| known.behind(now).is_some()).count()),
        backup,
        remote,
        rehearsal,
        database,
    })
}

/// The day of the last backup in words: `None` when that cannot be read, and inside it
/// when none was made.
pub(crate) async fn last_backup(state: &AppState) -> Option<Option<Date>> {
    let ports = state.server.tasks.clone()?;
    let all = tokio::task::spawn_blocking(move || All::read(&ports))
        .await
        .ok()?
        .ok()?;
    let backup = all.tasks.iter().find(|known| known.task == Task::Backup)?;
    Some(backup.past.last_done)
}

/// The reminder of the backup on the staff home, for who opens the health of the system
/// (docs/specs/operations/system-health.md, item 7a).
pub(crate) async fn home_chip(state: &AppState, session: &ActiveSession) -> Option<PendingChip> {
    if !crate::system_health::offered(state, session) {
        return None;
    }
    let ports = state.server.tasks.clone()?;
    let known = tokio::task::spawn_blocking(move || Known::read(&ports, Task::Backup))
        .await
        .ok()?
        .ok()?;
    let reminder = backup_reminder(known.switch, known.schedule, &known.past, &now(state))?;
    let t = &state.inner.i18n;
    Some(PendingChip {
        module: "hub-administration",
        text: match reminder {
            BackupReminder::Never => t.get("home-backup-never"),
            BackupReminder::Days(days) => {
                t.get_numbers("home-backup-old", &[("count", days.unsigned_abs().into())])
            }
        },
        href: Some(crate::system_health::PATH.to_owned()),
    })
}

/// The filter and the page of a task's runs.
#[derive(Default, Deserialize)]
pub(crate) struct Filters {
    #[serde(default)]
    mostrar: String,
    #[serde(default)]
    pagina: String,
}

/// The value of the filter that leaves out the runs with nothing to do.
const EVENTFUL: &str = "com-trabalho";

impl Filters {
    /// What they ask for; `None` for a value the page never writes.
    fn ask(&self, task: Task) -> Option<RunsAsk> {
        Some(RunsAsk {
            task,
            eventful: match self.mostrar.trim() {
                "" => false,
                EVENTFUL => true,
                _ => return None,
            },
            page: match self.pagina.trim() {
                "" => 1,
                page => page.parse::<usize>().ok()?.clamp(1, MAX_PAGE),
            },
        })
    }
}

/// The address of `ask`.
fn url(ask: &RunsAsk) -> String {
    let mut parts = Vec::new();
    if ask.eventful {
        parts.push(format!("mostrar={EVENTFUL}"));
    }
    if ask.page > 1 {
        parts.push(format!("pagina={}", ask.page));
    }
    let page = page_of(ask.task.number());
    if parts.is_empty() {
        page
    } else {
        format!("{page}?{}", parts.join("&"))
    }
}

/// `GET /equipe/admin/tarefas/{number}`: the runs of one task (item 16).
pub(crate) async fn runs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(filters): Query<Filters>,
) -> Response {
    let ports = match open(&state, &headers) {
        Ok((_, ports)) => ports,
        Err(response) => return *response,
    };
    let Some(task) = Task::from_number(number) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(ask) = filters.ask(task) else {
        return (StatusCode::BAD_REQUEST, "bad filter").into_response();
    };
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, TaskReadError>((Known::read(&ports, task)?, ports.history.runs(&ask)?))
    });
    let Ok(Ok((known, page))) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let last = page.total(ask.eventful).div_ceil(RUNS_PER_PAGE).max(1);
    if ask.page > last {
        return Redirect::to(&url(&RunsAsk { page: last, ..ask })).into_response();
    }
    render(&runs_page(
        &state.inner.i18n,
        &known,
        &page,
        ask,
        &now(&state),
    ))
}

fn runs_page<'a>(
    t: &'a I18n,
    known: &Known,
    page: &RunsPage,
    ask: RunsAsk,
    now: &Zoned,
) -> StaffTaskRuns<'a> {
    let tab = |eventful, key: &str| NoticeTab {
        url: url(&RunsAsk {
            eventful,
            page: 1,
            ..ask
        }),
        label: t.get(key),
        count: page.total(eventful),
        current: ask.eventful == eventful,
    };
    let total = page.total(ask.eventful);
    let first = (ask.page - 1) * RUNS_PER_PAGE + 1;
    let at_page = |page| url(&RunsAsk { page, ..ask });
    StaffTaskRuns {
        t,
        task: row(t, known, now),
        history: format!("{}/historico", page_of(known.task.number())),
        tabs: vec![
            tab(false, "task-runs-every"),
            tab(true, "task-runs-eventful"),
        ],
        range: (!page.runs.is_empty()).then(|| {
            t.get_numbers(
                if known.task.has_runs() {
                    "task-runs-range"
                } else {
                    "task-runs-range-copies"
                },
                &[
                    ("first", number(first)),
                    ("last", number(first + page.runs.len() - 1)),
                    ("total", number(total)),
                ],
            )
        }),
        lines: page
            .runs
            .iter()
            .map(|run| line(t, known.task, run, now))
            .collect(),
        previous_url: (ask.page > 1).then(|| at_page(ask.page - 1)),
        next_url: (ask.page * RUNS_PER_PAGE < total).then(|| at_page(ask.page + 1)),
    }
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// `task` as the Fluent keys write it.
fn slug(task: Task) -> String {
    task.as_str().replace(['.', '_'], "-")
}

/// The name of a task.
pub(crate) fn name(t: &I18n, task: Task) -> String {
    t.get(&format!("task-name-{}", slug(task)))
}

/// A moment as the page shows it: the day and the time in the library's time zone.
pub(crate) fn moment(t: &I18n, at: Timestamp, now: &Zoned) -> String {
    let at = at.to_zoned(now.time_zone().clone());
    format!("{} {}", shown(t, at.date()), at.strftime("%H:%M"))
}

/// What a run did, in words.
fn did(t: &I18n, handled: u64, left_out: u64) -> String {
    let handled = t.get_numbers("task-handled", &[("count", handled)]);
    if left_out == 0 {
        handled
    } else {
        let left = t.get_numbers("task-left-out", &[("count", left_out)]);
        format!("{handled} {left}")
    }
}

/// What a run of `task` did, in words: the check of the database handles no records.
fn did_by(t: &I18n, task: Task, run: &TaskRun) -> String {
    match (task, run.left_out) {
        (Task::DatabaseCheck, 0) => t.get("task-database-whole"),
        (Task::DatabaseCheck, _) => t.get("task-database-damaged"),
        _ => did(t, run.handled, run.left_out),
    }
}

/// How a run ended, in words.
fn outcome(t: &I18n, run: &TaskRun) -> String {
    t.get(match run.outcome {
        Some(TaskOutcome::Done) => "task-done",
        Some(TaskOutcome::Failed) => "task-failed",
        Some(TaskOutcome::Interrupted) => "task-interrupted",
        None => "task-running",
    })
}

fn line(t: &I18n, task: Task, run: &TaskRun, now: &Zoned) -> RunLine {
    RunLine {
        started: moment(t, run.started, now),
        ended: run.ended.map(|at| moment(t, at, now)).unwrap_or_default(),
        outcome: outcome(t, run),
        did: match run.outcome {
            Some(TaskOutcome::Done) if task.has_runs() => did_by(t, task, run),
            _ => String::new(),
        },
        asked_by: run.asked_by.as_deref().map_or_else(
            || {
                t.get(if task.has_runs() {
                    "task-by-server"
                } else {
                    "task-by-unsaid"
                })
            },
            ToOwned::to_owned,
        ),
        attention: matches!(
            run.outcome,
            Some(TaskOutcome::Failed | TaskOutcome::Interrupted)
        ),
    }
}

/// Why a task is off, and who turns it on (item 11).
fn off_text(t: &I18n, task: Task) -> String {
    t.get(match task {
        Task::ExpiryNotices | Task::HoldReminders => "notice-center-run-off-choice",
        Task::AgeMoves => "task-off-age-moves",
        Task::LongOverdue => "task-off-long-overdue",
        Task::ReturnClaims => "task-off-return-claims",
        Task::BinPurge => "task-off-bin-purge",
        Task::Covers => "task-off-covers",
        Task::Harvests => "task-off-harvests",
        Task::EdiFiles => "task-off-edi-files",
        Task::Backup => "task-off-backup",
        Task::RemoteCopy => "task-off-remote-copy",
        Task::RestoreRehearsal => "task-off-restore-rehearsal",
        _ => "task-off",
    })
}

/// One task of the list.
fn row(t: &I18n, known: &Known, now: &Zoned) -> TaskRow {
    let next = next_run(known.task, known.schedule, &known.past, now)
        // A time that has just passed is the round going on.
        .filter(|next| next > now)
        .map(|next| moment(t, next.timestamp(), now));
    let off = matches!(known.switch, TaskSwitch::Off | TaskSwitch::OnlyAsked);
    let last = match (&known.past.last, known.past.last_done) {
        (Some(run), _) => {
            let when = moment(t, run.started, now);
            let mut said = t.get_texts(
                "task-last",
                &[("when", &when), ("outcome", &outcome(t, run))],
            );
            if run.outcome == Some(TaskOutcome::Done) && known.task.has_runs() {
                said = format!("{said} {}", did_by(t, known.task, run));
            }
            if let Some(login) = &run.asked_by {
                said = format!("{said} {}", t.get_with("task-asked-by", "login", login));
            }
            said
        }
        // Done before the history existed.
        (None, Some(day)) => t.get_with("task-last-day", "date", &shown(t, day)),
        (None, None) => t.get("task-never"),
    };
    let behind = known.behind(now).map(|behind| match behind {
        Behind::Failed => t.get(match known.task {
            Task::Backup => "task-behind-failed-backup",
            Task::RemoteCopy => copy_trouble(known.past.trouble),
            Task::RestoreRehearsal => "task-behind-failed-restore-rehearsal",
            Task::DatabaseCheck => "task-behind-failed-database-check",
            _ => "task-behind-failed",
        }),
        Behind::Damaged => t.get("task-behind-damaged"),
        Behind::Unread(left) => t.get_numbers("task-behind-unread", &[("count", left)]),
        Behind::Since(day) => t.get_with("task-behind-since", "date", &shown(t, day)),
        Behind::Never(day) => t.get_with("task-behind-never", "date", &shown(t, day)),
    });
    TaskRow {
        number: known.task.number(),
        url: page_of(known.task.number()),
        name: name(t, known.task),
        about: t.get(&format!("task-about-{}", slug(known.task))),
        last,
        behind,
        next: if off {
            off_text(t, known.task)
        } else {
            next.unwrap_or_else(|| {
                t.get(if known.task == Task::RemoteCopy {
                    "task-next-remote-copy"
                } else {
                    "task-next-soon"
                })
            })
        },
        cadence: (!off).then(|| {
            t.get(match known.task.cadence() {
                Cadence::EachMinute => "task-each-minute",
                Cadence::Hourly => "task-hourly",
                Cadence::Daily => "task-daily",
                Cadence::Scheduled => "task-scheduled",
                Cadence::Monthly => "task-monthly",
            })
        }),
        // No button that could only be refused.
        done_today: !off && known.done_today(now),
        can_run: known.switch != TaskSwitch::Off
            // It follows the backup, and has no run of its own to ask for.
            && known.task != Task::RemoteCopy
            && !known.done_today(now)
            && !known.runs()
            // Nor one that could only find what the last minute left.
            && known.task.cadence() != Cadence::EachMinute,
    }
}

/// How the search index follows the database, in words (item 22).
fn index_row(t: &I18n, index: Option<IndexState>) -> TaskIndex {
    TaskIndex {
        last: match index {
            Some(IndexState { waiting, .. }) => {
                t.get_numbers("task-index-waiting", &[("count", waiting)])
            }
            None => t.get("task-index-unread"),
        },
        behind: index_behind(index).then(|| t.get("task-index-behind")),
    }
}

/// What became of the run that was asked for, with the next step when nothing ran.
fn answer(t: &I18n, task: Task, ran: AskedRun, next: Option<&Zoned>) -> Notice {
    let name = name(t, task);
    let next = next.map_or_else(
        || t.get("task-next-soon"),
        |next| moment(t, next.timestamp(), next),
    );
    let (refused, text) = match ran {
        AskedRun::Ran(end) if end.done && !task.has_runs() => {
            (false, t.get_with("task-ran-copy", "task", &name))
        }
        AskedRun::Ran(end) if end.done => (
            false,
            t.get_texts(
                "task-ran",
                &[("task", &name), ("did", &did(t, end.handled, end.left_out))],
            ),
        ),
        AskedRun::GoesOn => (false, t.get_with("task-goes-on", "task", &name)),
        AskedRun::Ran(_) => (true, t.get_with("task-ran-and-failed", "task", &name)),
        AskedRun::DoneToday => (
            true,
            t.get_texts("task-refused-today", &[("task", &name), ("next", &next)]),
        ),
        AskedRun::Off => (
            true,
            t.get_texts(
                "task-refused-off",
                &[("task", &name), ("why", &off_text(t, task))],
            ),
        ),
        AskedRun::Held => (true, t.get_with("task-refused-clock", "task", &name)),
        AskedRun::Running => (true, t.get_with("task-refused-running", "task", &name)),
        AskedRun::NotBegun => (true, t.get_with("task-refused-busy", "task", &name)),
    };
    Notice { refused, text }
}

/// Why the copy did not leave, with its next step (tasks.md, item 21a).
const fn copy_trouble(cause: Option<CopyTrouble>) -> &'static str {
    match cause {
        Some(CopyTrouble::Key) => "task-copy-trouble-key",
        Some(CopyTrouble::Denied) => "task-copy-trouble-denied",
        Some(CopyTrouble::Full) => "task-copy-trouble-full",
        Some(CopyTrouble::Network) => "task-copy-trouble-network",
        Some(CopyTrouble::Missing) => "task-copy-trouble-missing",
        Some(CopyTrouble::Damaged) => "task-copy-trouble-damaged",
        None => "task-behind-failed-remote-copy",
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::tasks::TaskEnd;

    use super::*;

    #[test]
    fn every_cause_of_a_copy_that_did_not_leave_has_its_words() {
        for texts in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let said = [
                CopyTrouble::Key,
                CopyTrouble::Denied,
                CopyTrouble::Full,
                CopyTrouble::Network,
                CopyTrouble::Missing,
                CopyTrouble::Damaged,
            ]
            .map(|cause| texts.get(copy_trouble(Some(cause))));
            let different: std::collections::HashSet<_> = said.iter().collect();
            assert_eq!(different.len(), said.len());
            assert!(said.iter().all(|text| text.contains(". ")), "{said:?}");
        }
    }

    #[test]
    fn the_address_and_the_ask_say_the_same() {
        let ask = RunsAsk {
            task: Task::Fines,
            eventful: true,
            page: 3,
        };
        assert_eq!(url(&ask), format!("{PATH}/1?mostrar=com-trabalho&pagina=3"));
        let filters = Filters {
            mostrar: EVENTFUL.to_owned(),
            pagina: "3".to_owned(),
        };
        assert_eq!(filters.ask(Task::Fines), Some(ask));
        let every = Filters::default().ask(Task::Fines).map(|ask| url(&ask));
        assert_eq!(every.as_deref(), Some("/equipe/admin/tarefas/1"));
        let wrong = Filters {
            mostrar: "falhas".to_owned(),
            ..Filters::default()
        };
        assert_eq!(wrong.ask(Task::Fines), None);
    }

    #[test]
    fn every_task_and_every_answer_have_words() {
        let next: Zoned = "2026-12-24T00:20:00[America/Sao_Paulo]".parse().unwrap();
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for task in Task::ALL {
                for text in [
                    name(&t, *task),
                    t.get(&format!("task-about-{}", slug(*task))),
                    off_text(&t, *task),
                ] {
                    assert!(!text.starts_with("task-"), "{text}");
                }
            }
            for ran in [
                AskedRun::Ran(TaskEnd::done(2).leaving(1)),
                AskedRun::Ran(TaskEnd::FAILED),
                AskedRun::GoesOn,
                AskedRun::DoneToday,
                AskedRun::Off,
                AskedRun::Held,
                AskedRun::Running,
                AskedRun::NotBegun,
            ] {
                let said = answer(&t, Task::DueNotices, ran, Some(&next)).text;
                assert!(said.contains(&name(&t, Task::DueNotices)), "{said}");
                assert!(!said.contains("task-"), "{said}");
            }
        }
    }
}
