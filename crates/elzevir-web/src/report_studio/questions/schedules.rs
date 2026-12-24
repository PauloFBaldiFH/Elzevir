// SPDX-License-Identifier: GPL-3.0-or-later
//! The schedules of a report, on its page (docs/specs/operations/reports.md, "Reports on a
//! schedule"). Koha: `tools/scheduler.pl`.

use std::sync::Arc;

use axum::Router;
use axum::extract::rejection::FormRejection;
use axum::extract::{DefaultBodyLimit, Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::reports::ReportError;
use elzevir_app::reports::delivery::{
    Delivery, Destination, DestinationId, MOST_RECIPIENTS, Outcome, Recipients,
};
use elzevir_app::reports::schedule::{
    Days, Ended, LastRun, MOST_RESULTS, MOST_SCHEDULES, MonthDay, Place, Plan, SCHEDULE_NAME,
    Schedule, ScheduleChange, ScheduleId, Stopped, Weekdays, When,
};
use elzevir_app::reports::studio::PreviewError;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::{
    I18n, Notice, ReportAnswer, ReportQuestion, ReportSchedules, ScheduleForm, ScheduleRow,
    ScheduleSends,
};
use jiff::civil::{Time, Weekday};
use jiff::{Timestamp, Zoned};

use super::super::institution;
use super::scheduled::{naming, on, place_words, takes_a_place};
use super::{
    MAX_FORM, Mistake, Opened, Saved, Typed, explain, field_of, input, kept, label, open, values,
};
use crate::circulation::refused;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The schedules of a report, and a new one.
const LIST: &str = "/equipe/relatorios/estudio/{id}/agendas";
/// One of them.
const ONE: &str = "/equipe/relatorios/estudio/{id}/agendas/{schedule}";
/// Its pause and its return.
const PAUSE: &str = "/equipe/relatorios/estudio/{id}/agendas/{schedule}/pausar";
/// Its deletion.
const DELETE: &str = "/equipe/relatorios/estudio/{id}/agendas/{schedule}/apagar";

/// The days as the form lists them, from Monday.
const WEEK: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

pub(in crate::report_studio) fn routes() -> Router<AppState> {
    let written = || DefaultBodyLimit::max(MAX_FORM);
    Router::new()
        .route(LIST, get(list).post(make).layer(written()))
        .route(ONE, get(one).post(set).layer(written()))
        .route(PAUSE, post(pause))
        .route(DELETE, post(delete))
}

pub(super) fn list_of(report: i64) -> String {
    LIST.replace("{id}", &report.to_string())
}

fn day_name(t: &I18n, day: Weekday) -> String {
    t.get(&format!("calendar-weekday-{}", day.to_sunday_zero_offset()))
}

/// When a report runs, in words.
fn when(t: &I18n, when: When) -> String {
    let at = when.at.strftime("%H:%M").to_string();
    match when.days {
        Days::OfWeek(days) if WEEK.into_iter().all(|day| days.has(day)) => {
            t.get_with("report-schedule-daily", "time", &at)
        }
        Days::OfWeek(days) => {
            let days = WEEK.into_iter().filter(|day| days.has(*day));
            let days = days.map(|day| day_name(t, day)).collect::<Vec<_>>();
            let texts = [("days", &*days.join(", ")), ("time", &at)];
            t.get_texts("report-schedule-weekly", &texts)
        }
        Days::OfMonth(day) => {
            let texts = [("day", &*day.number().to_string()), ("time", &at)];
            t.get_texts("report-schedule-monthly", &texts)
        }
    }
}

fn moment(t: &I18n, at: &Zoned) -> String {
    let day = crate::patrons::shown(t, at.date());
    format!("{day} {}", at.strftime("%H:%M"))
}

/// Why a report gave no result, with what to do.
fn why(t: &I18n, stopped: &Stopped) -> String {
    t.get(&format!("report-schedule-stopped-{}", stopped.code()))
}

/// What became of a delivery, with what to do when it was refused.
pub(crate) fn outcome(t: &I18n, outcome: Outcome) -> String {
    t.get(&format!(
        "report-delivery-{}",
        outcome.code().replace('_', "-")
    ))
}

/// One schedule in words, for the account that looks.
fn row(t: &I18n, now: &Zoned, operator: StaffId, schedule: &Schedule) -> ScheduleRow {
    let report = schedule.report_id;
    let ended = |last: &LastRun| match &last.ended {
        Ended::Kept { result, lines } => (
            t.get_numbers("report-schedule-lines", &[("lines", *lines)]),
            result.map(|result| format!("{}/{}", kept::list_of(report), result.0)),
        ),
        Ended::Stopped(stopped) => (why(t, stopped), None),
        Ended::Unfinished => (t.get("report-schedule-unfinished"), None),
    };
    let zone = now.time_zone();
    ScheduleRow {
        address: format!("{}/{}", list_of(report), schedule.id.0),
        name: schedule.plan.name.clone(),
        when: when(t, schedule.plan.when),
        login: schedule.login.clone(),
        last: schedule.last.as_ref().map(|last| {
            let (ended, address) = ended(last);
            (moment(t, &last.at.to_zoned(zone.clone())), ended, address)
        }),
        deliveries: Vec::new(),
        next: schedule.next(now).map(|next| moment(t, &next)),
        paused: schedule.paused,
        mine: schedule.account == operator,
    }
}

/// The schedules of every report, for the page of what the server does by itself
/// (docs/specs/operations/tasks.md, item 24), each with the name of a report the account
/// opens. It blocks.
pub(crate) fn every(
    state: &AppState,
    operator: StaffId,
    now: &Zoned,
) -> Result<Vec<(Option<String>, ScheduleRow)>, ReportError> {
    let Some(reader) = &state.reports else {
        return Ok(Vec::new());
    };
    let t = &state.inner.i18n;
    let every = reader.every_schedule(operator)?.into_iter();
    Ok(every
        .map(|listed| (listed.report, row(t, now, operator, &listed.schedule)))
        .collect())
}

/// The fields of the form as they were typed.
#[derive(Default)]
struct Sent {
    typed: Typed,
    mistakes: Vec<Option<Mistake>>,
    /// What is wrong with the rest.
    notice: Option<Notice>,
}

impl Sent {
    fn field<'a>(&'a self, name: &'a str) -> &'a str {
        values(&self.typed, name).next().unwrap_or_default().trim()
    }

    /// The form of a schedule as it is.
    fn of(schedule: &Schedule) -> Self {
        let Plan {
            name,
            when,
            typed,
            to,
        } = &schedule.plan;
        let mut fields = vec![
            ("nome".to_owned(), name.clone()),
            ("hora".to_owned(), when.at.strftime("%H:%M").to_string()),
        ];
        match when.days {
            Days::OfWeek(days) => {
                fields.push(("quando".to_owned(), "semana".to_owned()));
                let days = WEEK.into_iter().filter(|day| days.has(*day));
                fields.extend(days.map(|day| ("dia".to_owned(), number(day))));
            }
            Days::OfMonth(day) => {
                fields.push(("quando".to_owned(), "mes".to_owned()));
                fields.push(("mes".to_owned(), day.number().to_string()));
            }
        }
        fields.extend(typed.iter().cloned());
        let accounts = to.accounts.iter().map(|it| ("conta", it.0));
        let destinations = to.destinations.iter().map(|it| ("destino", it.0));
        let named = accounts.chain(destinations);
        fields.extend(named.map(|(field, id)| (field.to_owned(), id.to_string())));
        if to.empty {
            fields.push(("vazio".to_owned(), "sim".to_owned()));
        }
        Self {
            typed: fields,
            ..Self::default()
        }
    }

    /// The days and the time, or the key of what is wrong with them.
    fn when(&self) -> Result<When, &'static str> {
        let days = if self.field("quando") == "mes" {
            (self.field("mes").parse().ok())
                .and_then(MonthDay::new)
                .map(Days::OfMonth)
        } else {
            let picked: Vec<_> = values(&self.typed, "dia")
                .filter_map(|picked| WEEK.into_iter().find(|day| number(*day) == picked))
                .collect();
            Weekdays::of(&picked).map(Days::OfWeek)
        };
        let days = days.ok_or("report-schedule-no-day")?;
        // The field of a browser writes the hour and the minute, some with the seconds.
        let at = (self.field("hora").get(..5))
            .and_then(|typed| Time::strptime("%H:%M", typed).ok())
            .ok_or("report-schedule-no-time")?;
        Ok(When { days, at })
    }

    /// Who the results go to.
    fn recipients(&self) -> Recipients {
        let numbers = |field| values(&self.typed, field).filter_map(|id| id.parse().ok());
        Recipients {
            accounts: numbers("conta").map(StaffId).collect(),
            destinations: numbers("destino").map(DestinationId).collect(),
            empty: self.field("vazio") == "sim",
        }
    }

    /// Whether this one is among those picked in a list.
    fn picked(&self, field: &str, id: i64) -> bool {
        values(&self.typed, field).any(|picked| picked == id.to_string())
    }

    /// The answers of the questions, with the day a place was not picked for.
    fn answers(&self, opened: &Opened) -> Typed {
        let mut answers = Vec::new();
        for (question, asked) in opened.running.report.questions() {
            let field = field_of(question);
            let day = format!("d.{}", question.name);
            let given = values(&self.typed, &field).filter(|value| !value.trim().is_empty());
            let before = answers.len();
            answers.extend(given.map(|value| (field.clone(), value.to_owned())));
            if answers.len() == before && takes_a_place(&asked) {
                let typed = values(&self.typed, &day).next().unwrap_or_default();
                answers.push((field, typed.to_owned()));
            }
        }
        answers
    }
}

fn number(day: Weekday) -> String {
    day.to_monday_one_offset().to_string()
}

/// What was just done, on the page it leads back to.
#[derive(serde::Deserialize)]
struct Told {
    feito: Option<Done>,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Done {
    Criada,
    Alterada,
    Pausada,
    Retomada,
    Apagada,
}

impl Done {
    const fn word(self) -> &'static str {
        match self {
            Self::Criada => "criada",
            Self::Alterada => "alterada",
            Self::Pausada => "pausada",
            Self::Retomada => "retomada",
            Self::Apagada => "apagada",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Criada => "report-schedule-made",
            Self::Alterada => "report-schedule-changed",
            Self::Pausada => "report-schedule-paused",
            Self::Retomada => "report-schedule-resumed",
            Self::Apagada => "report-schedule-deleted",
        }
    }
}

/// The report, with its schedules as this account sees them.
struct Page {
    opened: Opened,
    report: i64,
    schedules: Vec<Schedule>,
    /// What became of the last result of each.
    deliveries: Vec<Delivery>,
    /// The accounts that run the report.
    accounts: Vec<(StaffId, String)>,
    destinations: Vec<Destination>,
}

impl Page {
    async fn read(state: &AppState, headers: &HeaderMap, id: i64) -> Result<Self, Box<Response>> {
        let opened = open(state, headers, Saved::Own(id), None).await?;
        let reader = Arc::clone(&opened.running.reader);
        let operator = opened.running.operator;
        let read = tokio::task::spawn_blocking(move || {
            Ok::<_, ReportError>((
                reader.schedules(operator, id)?,
                reader.deliveries(operator, id)?,
                reader.delivery_accounts(operator, id)?,
                reader.destinations()?,
            ))
        });
        let Ok(Ok((schedules, deliveries, accounts, destinations))) = read.await else {
            return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
        };
        Ok(Self {
            opened,
            report: id,
            schedules,
            deliveries,
            accounts,
            destinations,
        })
    }

    fn sent(&self, token: &str) -> bool {
        tokens_match(&self.opened.session.csrf, token)
    }

    fn mine(&self, schedule: &Schedule) -> bool {
        schedule.account == self.opened.running.operator
    }

    /// To whom the last result of a schedule went, and what became of it.
    fn became(&self, t: &I18n, now: &Zoned, schedule: ScheduleId) -> Vec<String> {
        (self.deliveries.iter())
            .filter(|delivery| delivery.schedule == schedule)
            .map(|delivery| {
                let how = outcome(t, delivery.outcome);
                let at = moment(t, &delivery.at.to_zoned(now.time_zone().clone()));
                let texts = [("to", &*delivery.to), ("how", &how), ("when", &at)];
                t.get_texts("report-delivery-became", &texts)
            })
            .collect()
    }

    /// Who the results of a schedule can go to: whoever runs the report, and the destinations
    /// when a file can go to them. Those it already names stay in the list.
    fn sends(&self, state: &AppState, changed: Option<ScheduleId>, sent: &Sent) -> ScheduleSends {
        let t = &state.inner.i18n;
        let before = (self.schedules.iter()).find(|it| Some(it.id) == changed);
        let named = before.map(|it| it.plan.to.clone()).unwrap_or_default();
        let closed = if state.server.report_mail.is_none() {
            Some(t.get("report-delivery-no-mail"))
        } else if !self.opened.running.can_export {
            Some(t.get("report-delivery-no-export"))
        } else if self.destinations.is_empty() {
            Some(t.get("report-delivery-no-destination"))
        } else {
            None
        };
        let left = (named.accounts.iter())
            .filter(|named| !self.accounts.iter().any(|(id, _)| id == *named))
            .map(|named| (*named, t.get("report-delivery-account-lost")));
        ScheduleSends {
            accounts: (self.accounts.iter().cloned().chain(left))
                .map(|(id, login)| (id.0, login, sent.picked("conta", id.0)))
                .collect(),
            destinations: (self.destinations.iter())
                .filter(|it| closed.is_none() || named.destinations.contains(&it.id))
                .map(|it| {
                    let fields = &it.fields;
                    let picked = sent.picked("destino", it.id.0);
                    (it.id.0, fields.name.clone(), fields.personal, picked)
                })
                .collect(),
            closed,
            empty: sent.field("vazio") == "sim",
            administers: (self.opened.session.identity).can(Permission::System),
        }
    }

    /// The questions, as a schedule answers them.
    fn questions(&self, t: &I18n, sent: &Sent) -> Vec<ReportQuestion> {
        let first_wrong = sent.mistakes.iter().position(Option::is_some);
        let report = &self.opened.running.report;
        (report.questions().zip(&self.opened.offered).enumerate())
            .map(|(at, ((question, asked), offered))| {
                let field = field_of(question);
                let input = if takes_a_place(&asked) {
                    let typed = values(&sent.typed, &field).next().unwrap_or_default();
                    let picked = Place::of(typed);
                    // The day of a schedule that has it, or as it was typed beside the list.
                    let beside = format!("d.{}", question.name);
                    let day = values(&sent.typed, &beside).next();
                    let day = day.unwrap_or(if picked.is_none() { typed } else { "" });
                    ReportAnswer::Place {
                        places: (Place::ALL.iter())
                            .map(|&place| {
                                (place.word(), place_words(t, place), picked == Some(place))
                            })
                            .collect(),
                        by_day: picked.is_none() && !day.is_empty(),
                        day: day.to_owned(),
                    }
                } else {
                    input(t, asked, offered.as_deref(), &sent.typed, &field)
                };
                ReportQuestion {
                    name: question.name.clone(),
                    label: (question.title.clone()).unwrap_or_else(|| label(t, asked)),
                    input,
                    mistake: (sent.mistakes.get(at).copied().flatten())
                        .map(|wrong| explain(t, wrong)),
                    focus: first_wrong == Some(at),
                }
            })
            .collect()
    }

    /// The page, with the form of a new schedule or of the one that is changed.
    fn shown(
        &self,
        state: &AppState,
        status: StatusCode,
        changed: Option<ScheduleId>,
        (sent, told): (&Sent, Option<Notice>),
    ) -> Response {
        let t = &state.inner.i18n;
        let now = Timestamp::now().to_zoned(state.inner.config.time_zone.clone());
        let report = self.opened.running.report.blocks();
        let naming = report
            .and_then(naming)
            .map(|(question, asked)| (question.title.clone()).unwrap_or_else(|| label(t, asked)));
        let list = list_of(self.report);
        let unsaved = sent.notice.is_some() || sent.mistakes.iter().any(Option::is_some);
        let full = changed.is_none() && self.schedules.len() >= MOST_SCHEDULES;
        let monthly = sent.field("quando") == "mes";
        let picked: Vec<_> = values(&sent.typed, "dia").collect();
        let form = (report.is_some() && naming.is_none() && !full).then(|| ScheduleForm {
            action: changed.map_or_else(|| list.clone(), |id| format!("{list}/{}", id.0)),
            changes: changed.is_some(),
            name: sent.field("nome").to_owned(),
            monthly,
            weekdays: (WEEK.into_iter())
                .map(|day| {
                    let number = number(day);
                    let is_picked = picked.contains(&&*number);
                    (number, day_name(t, day), is_picked)
                })
                .collect(),
            month_days: (1..=31)
                .map(|day: i8| (day, sent.field("mes") == day.to_string()))
                .collect(),
            at: sent.field("hora").to_owned(),
            questions: self.questions(t, sent),
            sends: self.sends(state, changed, sent),
            unsaved,
        });
        let html = ReportSchedules {
            t,
            csrf: &self.opened.session.csrf,
            name: &self.opened.running.name,
            list: &list,
            run: &Saved::Own(self.report).address(),
            // The form of one is alone on its page.
            rows: if changed.is_some() {
                Vec::new()
            } else {
                let rows = self.schedules.iter();
                rows.map(|schedule| {
                    let operator = self.opened.running.operator;
                    ScheduleRow {
                        deliveries: self.became(t, &now, schedule.id),
                        ..row(t, &now, operator, schedule)
                    }
                })
                .collect()
            },
            limits: t.get_numbers(
                "report-schedule-about",
                &[("results", u64::try_from(MOST_RESULTS).unwrap_or(u64::MAX))],
            ),
            closed: match naming {
                Some(question) => {
                    Some(t.get_with("report-schedule-names-somebody", "question", &question))
                }
                None if report.is_none() => Some(t.get("report-schedule-sql")),
                None => full.then(|| {
                    t.get_with("report-schedule-many", "most", &MOST_SCHEDULES.to_string())
                }),
            },
            form,
            notice: sent.notice.as_ref().or(told.as_ref()),
        };
        (status, [(header::CACHE_CONTROL, "no-store")], render(&html)).into_response()
    }

    /// Writes a change and goes back to the list, or shows why it was refused.
    async fn change(
        &self,
        state: &AppState,
        change: ScheduleChange,
        done: Done,
        mut sent: Sent,
    ) -> Response {
        let t = &state.inner.i18n;
        let changed = match &change {
            ScheduleChange::Set(id, _) => Some(*id),
            _ => None,
        };
        let reader = Arc::clone(&self.opened.running.reader);
        let (operator, report) = (self.opened.running.operator, self.report);
        let written = tokio::task::spawn_blocking(move || {
            reader.change_schedule(operator, report, change, Timestamp::now())
        });
        let why = match written.await {
            Ok(Ok(())) => {
                let to = format!("{}?feito={}", list_of(report), done.word());
                return Redirect::to(&to).into_response();
            }
            Ok(Err(PreviewError::Told(why))) => institution::why(t, &why),
            // Changed or deleted in another window.
            Ok(Err(PreviewError::Refused)) => t.get("report-schedule-gone"),
            Ok(Err(PreviewError::Unavailable)) | Err(_) => {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        };
        sent.notice = Some(refused(why));
        self.shown(state, StatusCode::CONFLICT, changed, (&sent, None))
    }

    /// The schedule that the form describes, or what is wrong with it.
    fn plan(&self, state: &AppState, sent: &mut Sent) -> Option<Plan> {
        let t = &state.inner.i18n;
        let typed = sent.answers(&self.opened);
        let today = crate::patrons::today(state);
        let read = (self.opened.running.report.blocks())
            .and_then(|report| on(report, &typed, today))
            .map(|typed| self.opened.read(t, &typed));
        match read {
            Some(Ok(_)) => {}
            Some(Err(mistakes)) => sent.mistakes = mistakes,
            None => sent.notice = Some(refused(t.get("report-schedule-stopped-questions"))),
        }
        let name = Plan::name(sent.field("nome"));
        let when = sent.when();
        if name.is_none() {
            let most = SCHEDULE_NAME.to_string();
            sent.notice = Some(refused(t.get_with(
                "report-schedule-no-name",
                "most",
                &most,
            )));
        } else if let Err(why) = when {
            sent.notice = Some(refused(t.get(why)));
        }
        let to = sent.recipients();
        if sent.notice.is_none() && !to.fit() {
            let most = MOST_RECIPIENTS.to_string();
            let why = t.get_with("report-delivery-many", "most", &most);
            sent.notice = Some(refused(why));
        }
        if sent.notice.is_some() || !sent.mistakes.is_empty() {
            return None;
        }
        Some(Plan {
            name: name?,
            when: when.ok()?,
            typed,
            to,
        })
    }
}

/// `GET …/agendas`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(told): Query<Told>,
) -> Response {
    let page = match Page::read(&state, &headers, id).await {
        Ok(page) => page,
        Err(response) => return *response,
    };
    let told = told.feito.map(|done| Notice {
        text: state.inner.i18n.get(done.key()),
        refused: false,
    });
    page.shown(&state, StatusCode::OK, None, (&Sent::default(), told))
}

/// `GET …/agendas/{schedule}`: one's own, to change.
async fn one(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, schedule)): Path<(i64, i64)>,
) -> Response {
    let page = match Page::read(&state, &headers, id).await {
        Ok(page) => page,
        Err(response) => return *response,
    };
    let schedule = ScheduleId(schedule);
    let found = (page.schedules.iter()).find(|it| it.id == schedule && page.mine(it));
    let Some(found) = found else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let sent = Sent::of(found);
    page.shown(&state, StatusCode::OK, Some(schedule), (&sent, None))
}

/// The page of a form that was sent, and its fields.
async fn sent(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    form: Result<Form<Typed>, FormRejection>,
) -> Result<(Page, Sent), Box<Response>> {
    let page = Page::read(state, headers, id).await?;
    let Form(typed) = form.map_err(|rejection| Box::new(rejection.into_response()))?;
    let sent = Sent {
        typed,
        ..Sent::default()
    };
    if page.sent(sent.field("csrf")) {
        Ok((page, sent))
    } else {
        Err(Box::new(StatusCode::FORBIDDEN.into_response()))
    }
}

async fn write(
    state: &AppState,
    headers: &HeaderMap,
    (id, schedule): (i64, Option<ScheduleId>),
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    let (page, mut sent) = match sent(state, headers, id, form).await {
        Ok(sent) => sent,
        Err(response) => return *response,
    };
    let Some(plan) = page.plan(state, &mut sent) else {
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        return page.shown(state, status, schedule, (&sent, None));
    };
    let (change, done) = match schedule {
        Some(id) => (ScheduleChange::Set(id, plan), Done::Alterada),
        None => (ScheduleChange::Make(plan), Done::Criada),
    };
    page.change(state, change, done, sent).await
}

/// `POST …/agendas`.
async fn make(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    write(&state, &headers, (id, None), form).await
}

/// `POST …/agendas/{schedule}`.
async fn set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, schedule)): Path<(i64, i64)>,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    write(&state, &headers, (id, Some(ScheduleId(schedule))), form).await
}

/// `POST …/agendas/{schedule}/pausar`: with `retomar`, runs it again.
async fn pause(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, schedule)): Path<(i64, i64)>,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    let (page, sent) = match sent(&state, &headers, id, form).await {
        Ok(sent) => sent,
        Err(response) => return *response,
    };
    let id = ScheduleId(schedule);
    let (change, done) = if sent.field("retomar").is_empty() {
        (ScheduleChange::Pause(id), Done::Pausada)
    } else {
        (ScheduleChange::Resume(id), Done::Retomada)
    };
    page.change(&state, change, done, Sent::default()).await
}

/// `POST …/agendas/{schedule}/apagar`.
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, schedule)): Path<(i64, i64)>,
    form: Result<Form<Typed>, FormRejection>,
) -> Response {
    let (page, _) = match sent(&state, &headers, id, form).await {
        Ok(sent) => sent,
        Err(response) => return *response,
    };
    let change = ScheduleChange::Delete(ScheduleId(schedule));
    page.change(&state, change, Done::Apagada, Sent::default())
        .await
}
