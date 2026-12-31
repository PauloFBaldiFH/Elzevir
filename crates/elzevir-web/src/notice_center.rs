// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/central-de-avisos`: the patrons' notices by state and channel, why
//! one failed, sending one again, and whether the daily runs went through; and the
//! "Notices sent" section of the patron record (docs/specs/circulation/notices.md, items
//! 41 to 50).

use std::sync::Arc;

use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::notice_center::{
    DailyRun, FailedBecause, NOTICES_PER_PAGE, NoticeAsk, NoticeLine, NoticeState, NoticesPage,
    RunName,
};
use elzevir_app::notices::{NoticeFailure, NoticeId, NoticeQueue};
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronDeskError};
use elzevir_app::staff::StaffId;
use elzevir_app::system_health::NOTICE_DAYS;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, Notice, NoticeRow, NoticeTab, RunRow, StaffNoticeCenter};
use jiff::ToSpan as _;
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{ok, open};
use crate::patrons::{failed, full_name, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Whether the server sends the notices by e-mail.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NoticeMail {
    /// The library set up no mail server.
    #[default]
    Off,
    /// It did, and the password is not on this computer.
    NoPassword,
    /// It sends.
    On,
}

impl NoticeMail {
    /// Whether an e-mail goes out.
    #[must_use]
    pub const fn sends(self) -> bool {
        matches!(self, Self::On)
    }
}

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/central-de-avisos";

/// Most pages asked for.
const MAX_PAGE: usize = 100_000;

/// Notices the patron record shows (item 49).
const ON_THE_RECORD: usize = 5;

/// A state as the address names it.
const fn state_value(state: Option<NoticeState>) -> &'static str {
    match state {
        None => "",
        Some(NoticeState::ToSend) => "a-enviar",
        Some(NoticeState::ToPrint) => "a-imprimir",
        Some(NoticeState::Sent) => "enviados",
        Some(NoticeState::Failed) => "falharam",
        Some(NoticeState::Settled) => "resolvidos",
    }
}

/// A channel as the address names it.
const fn channel_value(channel: Transport) -> &'static str {
    match channel {
        Transport::Email => "email",
        Transport::Mobile => "telefone",
        Transport::Print => "papel",
    }
}

const CHANNELS: [Transport; 3] = [Transport::Email, Transport::Mobile, Transport::Print];

/// The filters and the page, from the address or posted back with an action.
#[derive(Default, Deserialize)]
pub(crate) struct Filters {
    #[serde(default)]
    estado: String,
    #[serde(default)]
    canal: String,
    #[serde(default)]
    leitor: String,
    #[serde(default)]
    pagina: String,
}

impl Filters {
    /// What they ask for; `None` for a value the page never writes. An empty field asks
    /// for everything.
    fn ask(&self) -> Option<NoticeAsk> {
        let state = match self.estado.trim() {
            "" => None,
            value => Some(
                NoticeState::ALL
                    .into_iter()
                    .find(|state| state_value(Some(*state)) == value)?,
            ),
        };
        let channel = match self.canal.trim() {
            "" => None,
            value => Some(
                CHANNELS
                    .into_iter()
                    .find(|channel| channel_value(*channel) == value)?,
            ),
        };
        let patron = match self.leitor.trim() {
            "" => None,
            id => Some(PatronId(id.parse().ok()?)),
        };
        let page = match self.pagina.trim() {
            "" => 1,
            page => page.parse::<usize>().ok()?.clamp(1, MAX_PAGE),
        };
        Some(NoticeAsk {
            state,
            channel,
            patron,
            page,
            per_page: NOTICES_PER_PAGE,
        })
    }
}

/// The address of `ask`.
fn url(ask: &NoticeAsk) -> String {
    let mut parts = Vec::new();
    if ask.state.is_some() {
        parts.push(format!("estado={}", state_value(ask.state)));
    }
    if let Some(channel) = ask.channel {
        parts.push(format!("canal={}", channel_value(channel)));
    }
    if let Some(patron) = ask.patron {
        parts.push(format!("leitor={}", patron.0));
    }
    if ask.page > 1 {
        parts.push(format!("pagina={}", ask.page));
    }
    if parts.is_empty() {
        PATH.to_owned()
    } else {
        format!("{PATH}?{}", parts.join("&"))
    }
}

/// `GET /equipe/circulacao/central-de-avisos`.
///
/// Koha: `members/notices.pl`, which shows one patron's.
pub(crate) async fn center(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filters): Query<Filters>,
) -> Response {
    let (session, patrons, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(ask) = filters.ask() else {
        return (StatusCode::BAD_REQUEST, "bad filter").into_response();
    };
    show(&state, &session, patrons, ask, Vec::new()).await
}

/// The posted form: the notice to send again and the page it was on.
#[derive(Deserialize)]
pub(crate) struct Resend {
    csrf: String,
    /// The notice, when it is one.
    aviso: Option<i64>,
    /// Every one that failed for what may be the library's own fault (item 45a).
    todos: Option<String>,
    #[serde(flatten)]
    filters: Filters,
}

/// `POST /equipe/circulacao/central-de-avisos`: the notice waits to go out again, and the
/// list is read anew under the result (items 45 and 46).
pub(crate) async fn resend(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Resend>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(ask) = form.filters.ask() else {
        return (StatusCode::BAD_REQUEST, "bad filter").into_response();
    };
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    if form.todos.is_some() {
        let Some(line) = resend_all(&state, actor, loans, ask).await else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        return show(&state, &session, patrons, ask, vec![line]).await;
    }
    let Some(notice) = form.aviso.map(NoticeId) else {
        return (StatusCode::BAD_REQUEST, "no notice").into_response();
    };
    let command = CirculationCommand::ResendNotice { notice };
    let line = match tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await {
        Ok(Ok(CirculationOutput::NoticeResent { .. })) => ok(t.get("notice-center-resent")),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Resend(refusal)))) => Notice {
            refused: true,
            text: t.get(refusal.message_key()),
        },
        Ok(Ok(_) | Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let refused = line.refused;
    let mut response = show(&state, &session, patrons, ask, vec![line]).await;
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The most notices one click sends again: a second click takes the next ones.
const RESENT_AT_ONCE: usize = 500;

/// What asks for the notices of `ask` that failed for what may be the library's own fault, in
/// the days the page of the system's health counts too.
fn by_the_library(ask: NoticeAsk, today: Date) -> (NoticeAsk, Date) {
    let ask = NoticeAsk {
        per_page: RESENT_AT_ONCE,
        ..ask
    };
    (ask, today.saturating_sub((NOTICE_DAYS - 1).days()))
}

/// Sends again every notice of the list that failed for what may be the library's own fault,
/// one command each, and what that did; `None` when the storage could not be reached.
async fn resend_all(
    state: &AppState,
    actor: StaffId,
    loans: Arc<dyn LoanDesk>,
    ask: NoticeAsk,
) -> Option<Notice> {
    let queue = state.notices.clone()?;
    let (ask, since) = by_the_library(ask, today(state));
    let (resent, kept) = tokio::task::spawn_blocking(move || {
        let (mut resent, mut kept) = (0_u64, 0_u64);
        for notice in queue.failed_by_the_library(actor, &ask, since).ok()? {
            match loans.circulate(actor, CirculationCommand::ResendNotice { notice }) {
                Ok(_) => resent += 1,
                Err(CirculationDeskError::Refused(_)) => kept += 1,
                Err(_) => return None,
            }
        }
        Some((resent, kept))
    })
    .await
    .ok()??;
    Some(ok(state.inner.i18n.get_numbers(
        "notice-center-resent-all",
        &[("count", resent), ("kept", kept)],
    )))
}

/// What the page read: the notices, the runs when every patron is listed, and how many
/// e-mail notices wait for a mail server the library does not have.
struct Read {
    ask: NoticeAsk,
    page: NoticesPage,
    runs: Vec<DailyRun>,
    waiting_for_mail: usize,
    /// How many of the failed ones may go once the library puts its side right.
    by_the_library: usize,
}

/// Reads the page asked for, or the last one when an action left the list shorter, and
/// logs who was named before anything leaves the server (item 50).
fn read(
    (queue, patrons): (&dyn NoticeQueue, &dyn PatronDesk),
    actor: StaffId,
    mut ask: NoticeAsk,
    (mailed, today): (bool, Date),
) -> Result<Read, PatronDeskError> {
    let unavailable = |error: elzevir_app::notices::NoticeQueueError| {
        PatronDeskError::Unavailable(error.to_string())
    };
    let mut page = queue.center(actor, &ask).map_err(unavailable)?;
    let pages = page.total(ask.state).div_ceil(ask.per_page).max(1);
    if ask.page > pages {
        ask.page = pages;
        page = queue.center(actor, &ask).map_err(unavailable)?;
    }
    if !page.lines.is_empty() {
        let patrons_shown = page.patrons();
        patrons.apply(
            actor,
            PatronCommand::ViewNotices {
                patrons: patrons_shown,
            },
        )?;
    }
    let runs = if ask.patron.is_none() {
        queue.runs().map_err(unavailable)?
    } else {
        Vec::new()
    };
    let waiting_for_mail = if mailed {
        0
    } else {
        let by_mail = NoticeAsk {
            channel: Some(Transport::Email),
            per_page: 0,
            ..ask
        };
        queue
            .center(actor, &by_mail)
            .map_err(unavailable)?
            .total(Some(NoticeState::ToSend))
    };
    let by_the_library = if ask.state == Some(NoticeState::Failed) {
        let (ask, since) = by_the_library(ask, today);
        let failed = queue.failed_by_the_library(actor, &ask, since);
        failed.map_err(unavailable)?.len()
    } else {
        0
    };
    Ok(Read {
        ask,
        page,
        runs,
        waiting_for_mail,
        by_the_library,
    })
}

/// The list `ask` wants, under the result line of an action.
async fn show(
    state: &AppState,
    session: &ActiveSession,
    patrons: Arc<dyn PatronDesk>,
    ask: NoticeAsk,
    notices: Vec<Notice>,
) -> Response {
    let Some(queue) = state.notices.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let actor = session.identity.id;
    let config = Arc::clone(&state.inner);
    let after_action = !notices.is_empty();
    let asked = ask.page;
    let day = today(state);
    let read = tokio::task::spawn_blocking(move || {
        read(
            (&*queue, &*patrons),
            actor,
            ask,
            (config.config.notice_mail.sends(), day),
        )
    })
    .await;
    let read = match read {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    if read.ask.page != asked && !after_action {
        return Redirect::to(&url(&read.ask)).into_response();
    }
    // The hourly run cancels the holds past their last pickup day (holds.md, item 18).
    let expires_holds = match crate::policy_in_force::read(state).await {
        Ok(policy) => policy.expire_waiting_holds().value,
        Err(status) => return status.into_response(),
    };
    let (tells_expiry, reminds_of_holds, _) = crate::due_notices::messages_chosen(state).await;
    let on = Running {
        mail: state.inner.config.notice_mail,
        expires_holds,
        tells_expiry,
        reminds_of_holds,
    };
    let t = &state.inner.i18n;
    render(&page_of(t, &session.csrf, read, day, on, notices))
}

/// What this library keeps on: a run that is off is never late (item 48).
#[derive(Debug, Clone, Copy)]
struct Running {
    /// Whether the server sends e-mail.
    mail: NoticeMail,
    /// Holds past their last day end by themselves.
    expires_holds: bool,
    /// Patrons are told that their enrolment is about to end.
    tells_expiry: bool,
    /// Patrons are reminded of a hold waiting for pickup.
    reminds_of_holds: bool,
}

fn page_of<'a>(
    t: &'a I18n,
    csrf: &'a str,
    read: Read,
    today: Date,
    on: Running,
    notices: Vec<Notice>,
) -> StaffNoticeCenter<'a> {
    let Read {
        ask,
        page,
        runs,
        waiting_for_mail,
        by_the_library,
    } = read;
    let total = page.total(ask.state);
    let first = (ask.page - 1) * ask.per_page + 1;
    let named = page
        .lines
        .first()
        .map(|line| full_name(&line.surname, line.first_name.as_deref()));
    let runs: Vec<RunRow> = runs
        .iter()
        .map(|run| {
            // This run always goes through: some holds end by themselves whatever the choice.
            let waiting_stay = run.name == RunName::ExpiredHolds && !on.expires_holds;
            let on = match run.name {
                RunName::ExpiryNotices => on.tells_expiry,
                RunName::HoldReminders => on.reminds_of_holds,
                _ => true,
            };
            run_row(t, run, (on, waiting_stay), today)
        })
        .collect();
    StaffNoticeCenter {
        t,
        csrf,
        notices,
        patron: ask
            .patron
            .map(|patron| (patron.0, named.unwrap_or_default())),
        late_runs: number(runs.iter().filter(|run| run.late.is_some()).count()),
        runs,
        no_mail: (!on.mail.sends() && waiting_for_mail > 0).then(|| {
            let why = if on.mail == NoticeMail::NoPassword {
                "notice-center-no-password"
            } else {
                "notice-center-no-mail"
            };
            t.get_numbers(why, &[("count", number(waiting_for_mail))])
        }),
        again_all: (by_the_library > 0).then(|| {
            t.get_numbers(
                "notice-center-again-all",
                &[("count", number(by_the_library))],
            )
        }),
        tabs: tabs(t, &ask, &page),
        state: state_value(ask.state),
        channels: CHANNELS
            .into_iter()
            .map(|channel| {
                (
                    channel_value(channel),
                    channel_name(t, channel),
                    ask.channel == Some(channel),
                )
            })
            .collect(),
        page: ask.page,
        range: (!page.lines.is_empty()).then(|| {
            t.get_numbers(
                "notice-center-range",
                &[
                    ("first", number(first)),
                    ("last", number(first + page.lines.len() - 1)),
                    ("total", number(total)),
                ],
            )
        }),
        previous_url: (ask.page > 1).then(|| {
            url(&NoticeAsk {
                page: ask.page - 1,
                ..ask
            })
        }),
        next_url: (ask.page * ask.per_page < total).then(|| {
            url(&NoticeAsk {
                page: ask.page + 1,
                ..ask
            })
        }),
        rows: page.lines.iter().map(|line| row(t, line)).collect(),
    }
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// Every state with its count, "every state" first.
fn tabs(t: &I18n, ask: &NoticeAsk, page: &NoticesPage) -> Vec<NoticeTab> {
    std::iter::once(None)
        .chain(NoticeState::ALL.into_iter().map(Some))
        .map(|state| NoticeTab {
            url: url(&NoticeAsk {
                state,
                page: 1,
                ..*ask
            }),
            label: t.get(match state {
                None => "notice-center-every-state",
                Some(NoticeState::ToSend) => "notice-center-to-send",
                Some(NoticeState::ToPrint) => "notice-center-to-print",
                Some(NoticeState::Sent) => "notice-center-sent",
                Some(NoticeState::Failed) => "notice-center-failed",
                Some(NoticeState::Settled) => "notice-center-settled",
            }),
            count: page.total(state),
            current: ask.state == state,
        })
        .collect()
}

pub(crate) fn channel_name(t: &I18n, channel: Transport) -> String {
    t.get(match channel {
        Transport::Email => "notice-center-by-email",
        Transport::Mobile => "notice-center-by-phone",
        Transport::Print => "notice-center-on-paper",
    })
}

/// The name of a notice's text, as the notices screen heads it (item 34).
pub(crate) fn kind_name(t: &I18n, kind: NoticeTextKind) -> String {
    t.get(&format!(
        "notices-text-{}",
        kind.as_str().to_ascii_lowercase().replace('_', "-")
    ))
}

fn state_text(t: &I18n, line: &NoticeLine) -> String {
    let (dated, plain) = match line.state {
        // It has a day only when it was refused for now (item 21b).
        NoticeState::ToSend => ("notice-center-is-postponed-on", "notice-center-is-to-send"),
        NoticeState::ToPrint => return t.get("notice-center-is-to-print"),
        NoticeState::Settled => return t.get("notice-center-is-settled"),
        NoticeState::Sent => ("notice-center-is-sent-on", "notice-center-is-sent"),
        NoticeState::Failed => ("notice-center-is-failed-on", "notice-center-is-failed"),
    };
    match line.done {
        Some(day) => t.get_with(dated, "date", &shown(t, day)),
        None => t.get(plain),
    }
}

/// Why a notice failed and the next step (item 44).
fn because_text(t: &I18n, line: &NoticeLine, because: FailedBecause) -> String {
    let to = line.to.as_deref().unwrap_or_default();
    match because {
        FailedBecause::NoAddress if line.channel == Transport::Mobile => {
            t.get("notice-center-because-no-number")
        }
        FailedBecause::NoAddress => t.get("notice-center-because-no-email"),
        FailedBecause::NotRecorded => t.get_with("notice-center-because-unknown", "to", to),
        FailedBecause::Said(NoticeFailure::BadAddress) => {
            t.get_with("notice-center-because-bad-address", "to", to)
        }
        FailedBecause::Said(NoticeFailure::NotWritten) => {
            t.get("notice-center-because-not-written")
        }
        FailedBecause::Said(NoticeFailure::Refused { code: Some(code) }) => t.get_texts(
            "notice-center-because-refused-code",
            &[("to", to), ("code", &code.to_string())],
        ),
        FailedBecause::Said(NoticeFailure::NotAccepted { code }) => t.get_texts(
            "notice-center-because-not-accepted",
            &[("to", to), ("code", &code.to_string())],
        ),
        FailedBecause::Said(NoticeFailure::Refused { code: None }) => {
            t.get_with("notice-center-because-refused", "to", to)
        }
        FailedBecause::Said(NoticeFailure::GaveUp { code }) => {
            let code = code.map_or_else(|| "none".to_owned(), |code| code.to_string());
            t.get_texts(
                "notice-center-because-gave-up",
                &[("to", to), ("code", &code)],
            )
        }
        FailedBecause::Said(NoticeFailure::NoChannel) => t.get("notice-center-because-no-channel"),
        FailedBecause::Said(NoticeFailure::NotTaken) => {
            t.get_with("notice-center-because-not-taken", "to", to)
        }
    }
}

fn row(t: &I18n, line: &NoticeLine) -> NoticeRow {
    NoticeRow {
        id: line.id.0,
        day: shown(t, line.day),
        patron: full_name(&line.surname, line.first_name.as_deref()),
        patron_url: format!("/equipe/leitores/{}", line.patron.0),
        what: kind_name(t, line.kind),
        branch: line.branch.clone(),
        channel: channel_name(t, line.channel),
        state: state_text(t, line),
        because: line
            .because
            .map(|because| because_text(t, line, because))
            .or_else(|| {
                (line.state == NoticeState::ToSend && line.done.is_some())
                    .then(|| t.get("notice-center-because-postponed"))
            })
            .or_else(|| {
                (line.guarantors > 0).then(|| {
                    t.get_numbers(
                        "notice-center-to-guarantors",
                        &[("guarantors", u64::from(line.guarantors))],
                    )
                })
            }),
        again: match line.state {
            NoticeState::ToSend | NoticeState::ToPrint | NoticeState::Settled => None,
            NoticeState::Sent | NoticeState::Failed => {
                Some(t.get(if line.channel == Transport::Print {
                    "notice-center-print-again"
                } else {
                    "notice-center-again"
                }))
            }
        },
    }
}

/// Whether a daily run went through today, and what it queued (item 48). A run the library
/// keeps off says so and is never late.
///
/// `on` is whether the library keeps the run on, and `waiting_stay` whether the run of the
/// holds leaves those waiting for pickup.
fn run_row(t: &I18n, run: &DailyRun, (on, waiting_stay): (bool, bool), today: Date) -> RunRow {
    let mut said = match (run.day, run.queued) {
        _ if !on => t.get("notice-center-run-off-choice"),
        (None, _) => t.get("notice-center-run-never"),
        (Some(day), None) => t.get_with("notice-center-run-on", "date", &shown(t, day)),
        (Some(day), Some(queued)) => t.get_count_and_texts(
            "notice-center-run-queued",
            ("count", number(queued)),
            &[("date", &shown(t, day))],
        ),
    };
    if waiting_stay {
        said = format!("{said} {}", t.get("notice-center-run-waiting-stay"));
    }
    RunRow {
        name: crate::tasks::name(t, run.name.task()),
        said,
        late: (on && run.day != Some(today)).then(|| t.get("notice-center-run-late")),
    }
}

/// The patron's latest notices, for the record; none when they cannot be read, so the
/// record still opens (item 49).
pub(crate) async fn patron_rows(
    state: &AppState,
    actor: StaffId,
    patron: PatronId,
) -> Vec<NoticeRow> {
    let Some(queue) = state.notices.clone() else {
        return Vec::new();
    };
    let ask = NoticeAsk {
        patron: Some(patron),
        page: 1,
        per_page: ON_THE_RECORD,
        ..NoticeAsk::default()
    };
    let Ok(Ok(page)) = tokio::task::spawn_blocking(move || queue.center(actor, &ask)).await else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    page.lines.iter().map(|line| row(t, line)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_and_the_ask_say_the_same() {
        let ask = NoticeAsk {
            state: Some(NoticeState::Failed),
            channel: Some(Transport::Mobile),
            patron: Some(PatronId(7)),
            page: 3,
            per_page: NOTICES_PER_PAGE,
        };
        assert_eq!(
            url(&ask),
            format!("{PATH}?estado=falharam&canal=telefone&leitor=7&pagina=3")
        );
        let filters = Filters {
            estado: "falharam".to_owned(),
            canal: "telefone".to_owned(),
            leitor: "7".to_owned(),
            pagina: "3".to_owned(),
        };
        assert_eq!(filters.ask(), Some(ask));
        assert_eq!(
            Filters::default().ask().map(|ask| url(&ask)).as_deref(),
            Some(PATH)
        );
        let wrong = Filters {
            estado: "pendentes".to_owned(),
            ..Filters::default()
        };
        assert_eq!(wrong.ask(), None);
    }

    #[test]
    fn every_notice_every_reason_and_every_run_have_words() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for kind in NoticeTextKind::ALL {
                let name = kind_name(&t, kind);
                assert!(!name.starts_with("notices-text-"), "{name}");
            }
            let line = |because| NoticeLine {
                id: NoticeId(1),
                patron: PatronId(1),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                kind: NoticeTextKind::Hold,
                branch: "Central".to_owned(),
                channel: Transport::Email,
                day: jiff::civil::date(2026, 12, 21),
                state: NoticeState::Failed,
                done: None,
                because: Some(because),
                to: Some("ana@example.org".to_owned()),
                guarantors: 0,
            };
            for because in [
                FailedBecause::NoAddress,
                FailedBecause::NotRecorded,
                FailedBecause::Said(NoticeFailure::BadAddress),
                FailedBecause::Said(NoticeFailure::NotWritten),
                FailedBecause::Said(NoticeFailure::Refused { code: Some(550) }),
                FailedBecause::Said(NoticeFailure::Refused { code: None }),
                FailedBecause::Said(NoticeFailure::NoChannel),
                FailedBecause::Said(NoticeFailure::NotTaken),
            ] {
                let row = row(&t, &line(because));
                let said = row.because.unwrap();
                assert!(!said.starts_with("notice-center-"), "{said}");
                assert!(!row.state.starts_with("notice-center-"), "{}", row.state);
            }
            for name in RunName::ALL {
                let run = DailyRun {
                    name,
                    day: None,
                    queued: None,
                };
                let today = jiff::civil::date(2026, 12, 21);
                let row = run_row(&t, &run, (true, false), today);
                assert!(!row.name.starts_with("notice-center-"), "{}", row.name);
                assert!(row.late.is_some());
                // A run the library keeps off is not one that failed to run.
                let off = run_row(&t, &run, (false, false), today);
                assert_eq!(off.late, None);
                assert_ne!(off.said, row.said);
                // The run that leaves the holds waiting for pickup says so, and still runs.
                let stay = run_row(&t, &run, (true, true), today);
                assert!(stay.late.is_some());
                assert!(stay.said.starts_with(&row.said) && stay.said != row.said);
            }
        }
    }
}
