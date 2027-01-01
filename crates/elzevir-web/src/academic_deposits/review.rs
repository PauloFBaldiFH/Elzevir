// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/repositorio/recebidos`: what the library decides about the works that were sent
//! (docs/specs/repository/academic-output.md, section 6).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse as _, Redirect, Response};
use elzevir_app::repository::{self as r, Operator};
use elzevir_app::staff::Permission;
use elzevir_app::submissions::review::{
    Approval, Decision, FileKeys, PER_PAGE, ReceivedRow, ReceivedWork, ReviewAction, ReviewCommand,
    ReviewError, ReviewRefusal, Verdict, record,
};
use elzevir_app::submissions::{
    SentWork, SubmissionDesk, SubmissionFileId, SubmissionId, WorkForm,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{
    AlikeRecord, I18n, Notice, OpacWorkFile, ReceivedWorkPage, ReceivedWorkRow, ReceivedWorksPage,
    WorkAnswer,
};
use serde::Deserialize;

use super::form::{lines, typed};
use super::{Works, failed, form, words};
use crate::circulation::{ok, refused};
use crate::duplicates::Created;
use crate::patron_login::no_store;
use crate::patrons::{now, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the worklist.
pub(crate) const LIST: &str = "/equipe/repositorio/recebidos";

/// Whether the operator decides about the works sent (item 23).
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.works().is_some() && session.identity.can(Permission::RepositoryReview)
}

/// Who decides, and what they decide with.
struct Reviewer {
    session: ActiveSession,
    actor: Operator,
    works: Works,
}

fn reviewer(state: &AppState, headers: &HeaderMap) -> Result<Reviewer, Box<Response>> {
    let Some(works) = state.modules.works().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let session = current_session(state, headers)
        .ok_or_else(|| Box::new(Redirect::to("/equipe/entrar").into_response()))?;
    let actor = Operator::reviewer(&session.identity)
        .map_err(|_| Box::new(StatusCode::FORBIDDEN.into_response()))?;
    Ok(Reviewer {
        session,
        actor,
        works,
    })
}

async fn with<T: Send + 'static>(
    works: &Works,
    what: impl FnOnce(&dyn SubmissionDesk) -> Result<T, ReviewError> + Send + 'static,
) -> Result<T, ReviewError> {
    let port = std::sync::Arc::clone(&works.port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(ReviewError::Unavailable(error.to_string())))
}

fn address(id: SubmissionId) -> String {
    format!("{LIST}/{}", id.0)
}

#[derive(Deserialize)]
pub(super) struct Asked {
    #[serde(default)]
    todos: Option<String>,
    #[serde(default)]
    pagina: Option<u32>,
    #[serde(default)]
    aviso: Option<String>,
}

/// `GET /equipe/repositorio/recebidos`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let reviewer = match reviewer(&state, &headers) {
        Ok(reviewer) => reviewer,
        Err(response) => return *response,
    };
    let all = asked.todos.is_some();
    let page = asked.pagina.unwrap_or(1).max(1);
    let Ok(found) = with(&reviewer.works, move |port| port.received(all, page - 1)).await else {
        return failed();
    };
    let t = &state.inner.i18n;
    let to = |page: u32| {
        let all = if all { "todos=1&" } else { "" };
        format!("{LIST}?{all}pagina={page}")
    };
    let more = u64::from(page) * u64::from(PER_PAGE) < found.total;
    let notice = match asked.aviso.as_deref() {
        Some("aprovado") => Some("received-work-approved"),
        Some("embargo") => Some("received-work-approved-embargo"),
        Some("corrigir") => Some("received-work-sent-back"),
        Some("recusado") => Some("received-work-refused"),
        _ => None,
    };
    no_store(render(&ReceivedWorksPage {
        t,
        url: LIST,
        notice: notice.map(|key| ok(t.get(key))),
        all,
        total: t.get_with(
            if all {
                "received-works-total"
            } else {
                "received-works-total-waiting"
            },
            "count",
            &found.total.to_string(),
        ),
        rows: found.rows.iter().map(|one| row(t, one)).collect(),
        previous: (page > 1).then(|| to(page - 1)),
        next: more.then(|| to(page + 1)),
    }))
}

fn row(t: &I18n, one: &ReceivedRow) -> ReceivedWorkRow {
    let (status, _) = words::state(t, one.state);
    let first = one.work.authors.first().cloned().unwrap_or_default();
    let others = one.work.authors.len().saturating_sub(1);
    ReceivedWorkRow {
        href: address(one.id),
        title: one.work.title.clone(),
        authors: if others == 0 {
            first
        } else {
            format!("{first} +{others}")
        },
        kind: words::kind(t, &one.work.kind),
        sent: shown(t, one.sent_on),
        embargo: (one.work.embargo.as_ref())
            .map_or_else(String::new, |asked| shown(t, asked.last_day)),
        status: if one.again && one.state == elzevir_app::submissions::SubmissionState::Waiting {
            t.get("received-works-again")
        } else {
            status
        },
    }
}

/// What was typed on the page of a work.
#[derive(Deserialize)]
pub(super) struct Decided {
    csrf: String,
    #[serde(default)]
    version: i64,
    #[serde(default)]
    acao: String,
    #[serde(default)]
    palavras: String,
    /// The number of a record of the catalog, or nothing for a new one.
    #[serde(default)]
    registro: String,
    #[serde(default)]
    mostra: String,
    #[serde(flatten)]
    form: WorkForm,
}

/// The answers as their readers see them; the record only `for_staff` or once it is public.
pub(super) fn answers(
    t: &I18n,
    state: &AppState,
    sent: &SentWork,
    decisions: &[Decision],
    record: impl Fn(&Decision) -> Option<String>,
) -> Vec<WorkAnswer> {
    let zone = &state.inner.config.time_zone;
    let one = |decision: &Decision| WorkAnswer {
        what: t.get(match decision.verdict {
            Verdict::Approved => "works-answer-approved",
            Verdict::ToCorrect => "works-answer-correct",
            Verdict::Refused => "works-answer-refused",
        }),
        day: shown(t, decision.at.to_zoned(zone.clone()).date()),
        words: decision.words.clone(),
        changed: (decision.changed.as_ref()).map_or_else(Vec::new, |changed| {
            let (before, after) = (all_lines(t, sent), all_lines(t, changed));
            (after.into_iter().zip(before))
                .filter(|(after, before)| after != before)
                .map(|(after, _)| after)
                .collect()
        }),
        record: record(decision),
    };
    decisions.iter().map(one).collect()
}

/// Every field, the abstract and the title too, so that two works compare line by line.
fn all_lines(t: &I18n, work: &SentWork) -> Vec<(String, String)> {
    let mut all = vec![
        (t.get("works-work-title"), work.title.clone()),
        (t.get("works-summary"), work.summary.clone()),
    ];
    all.extend(lines(t, work));
    all
}

/// What the form of the page holds.
struct Typed {
    form: WorkForm,
    words: String,
    record: String,
    shows: bool,
}

async fn page(
    state: &AppState,
    reviewer: &Reviewer,
    found: &ReceivedWork,
    (typed_now, notice): (Typed, Option<Notice>),
) -> Response {
    let t = &state.inner.i18n;
    let sent = &found.submission;
    let waits = elzevir_app::submissions::review::waits(sent.state).is_ok();
    let alike = if waits {
        alike(state, t, &sent.work).await
    } else {
        Vec::new()
    };
    let options = form::Options::of(t, &typed_now.form);
    let file = |file: &elzevir_app::submissions::SentFile| OpacWorkFile {
        href: format!("{}/arquivos/{}", address(sent.id), file.id.0),
        name: file.name.clone(),
        size: crate::opac::size_text(t, file.object.bytes),
        main: file.role == elzevir_app::submissions::SentRole::Main,
    };
    let sees_patrons = reviewer.session.identity.can(Permission::SeePatrons);
    let wrong = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut kinds: Vec<String> = words::FACTORY_KINDS.map(str::to_owned).into();
    if let Ok(rules) = super::rules(state).await {
        kinds = rules.kinds;
    }
    let mut response = no_store(render(&ReceivedWorkPage {
        t,
        csrf: &reviewer.session.csrf,
        list: LIST,
        url: address(sent.id),
        notice,
        title: &sent.work.title,
        status: words::state(t, sent.state).0,
        sender: format!("{} ({})", found.author_name, found.author_card),
        sender_href: sees_patrons.then(|| format!("/equipe/leitores/{}", found.author.0)),
        sent: sent.sent_on.map_or_else(String::new, |day| {
            t.get_with("works-sent-on", "day", &shown(t, day))
        }),
        declaration: (sent.declared.as_ref())
            .map_or_else(String::new, |declared| declared.text.clone()),
        files: sent.files.iter().map(file).collect(),
        answers: answers(t, state, &sent.work, &found.decisions, |record| {
            let record = record.record?;
            Some(format!("/equipe/acervo/instancia/{}/deposito", record.0))
        }),
        alike,
        decides: waits && !found.own,
        bar: found.own.then(|| t.get("received-work-own")),
        version: sent.version,
        warns: wrong,
        kinds: form::kinds(t, &kinds, &typed_now.form.kind),
        languages: options.languages,
        licences: options.licences,
        reasons: options.reasons,
        embargo: Some(t.get("received-work-embargo-hint")),
        today: today(state).to_string(),
        typed: typed(typed_now.form),
        record: typed_now.record,
        shows_record: typed_now.shows,
        words: typed_now.words,
    }));
    if wrong && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The records of the catalog with the title and the author of `work` (item 24).
async fn alike(state: &AppState, t: &I18n, work: &SentWork) -> Vec<AlikeRecord> {
    let Ok(record) = record(work, &words::kind(t, &work.kind)) else {
        return Vec::new();
    };
    crate::duplicates::look_up(state, Created::Family(Box::new(record)))
        .await
        .into_iter()
        .filter_map(|one| {
            let href = crate::duplicates::page(&one);
            let id = one.instance?.0;
            let name = [Some(one.title), one.work.agent, one.date];
            Some(AlikeRecord {
                id,
                href,
                name: name.into_iter().flatten().collect::<Vec<_>>().join(" · "),
            })
        })
        .collect()
}

/// The work `id`, whose opening is on record.
async fn opened(
    state: &AppState,
    reviewer: &Reviewer,
    id: SubmissionId,
) -> Result<ReceivedWork, Box<Response>> {
    let (actor, moment) = (reviewer.actor, now(state));
    let found = with(&reviewer.works, move |port| {
        port.open_received(actor, id, &moment)
    });
    match found.await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(ReviewError::Denied) => Err(Box::new(StatusCode::FORBIDDEN.into_response())),
        Err(_) => Err(Box::new(failed())),
    }
}

/// `GET /equipe/repositorio/recebidos/{work}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let reviewer = match reviewer(&state, &headers) {
        Ok(reviewer) => reviewer,
        Err(response) => return *response,
    };
    match opened(&state, &reviewer, SubmissionId(number)).await {
        Ok(found) => {
            let typed = Typed {
                form: found.submission.work.form(),
                words: String::new(),
                record: String::new(),
                shows: false,
            };
            page(&state, &reviewer, &found, (typed, None)).await
        }
        Err(response) => *response,
    }
}

/// The numbers the deposit and its files have there; `None` when the system gives no random
/// bytes.
fn numbers(found: &ReceivedWork) -> Option<(r::DepositId, Vec<FileKeys>)> {
    let fresh = || crate::repository_staff::new_deposit().map(|id| id.0);
    let files = found
        .submission
        .files
        .iter()
        .map(|file| {
            Some(FileKeys {
                of: file.id,
                file: r::FileId(fresh()?),
                operation: r::OperationId(fresh()?),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((r::DepositId(fresh()?), files))
}

/// `POST /equipe/repositorio/recebidos/{work}`.
pub(super) async fn decide(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(decided): Form<Decided>,
) -> Response {
    let reviewer = match reviewer(&state, &headers) {
        Ok(reviewer) => reviewer,
        Err(response) => return *response,
    };
    if !tokens_match(&reviewer.session.csrf, &decided.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = SubmissionId(number);
    let found = match opened(&state, &reviewer, id).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let (action, done) = match &*decided.acao {
        "aprovar" => match approval(t, &decided, &found) {
            Ok(approval) => {
                let waits = approval.work.embargo.is_some();
                let done = if waits { "embargo" } else { "aprovado" };
                (ReviewAction::Approve(Box::new(approval)), done)
            }
            Err(why) => return again(&state, &reviewer, &found, (decided, why)).await,
        },
        "corrigir" => (ReviewAction::Correct(decided.palavras.clone()), "corrigir"),
        "recusar" => (ReviewAction::Refuse(decided.palavras.clone()), "recusado"),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let moment = now(&state);
    let command = ReviewCommand {
        actor: reviewer.actor,
        id,
        author: found.author,
        version: decided.version,
        action,
        at: moment.timestamp(),
        today: moment.date(),
    };
    match with(&reviewer.works, move |port| port.decide(command)).await {
        Ok(_) => Redirect::to(&format!("{LIST}?aviso={done}")).into_response(),
        Err(ReviewError::Refused(ReviewRefusal::Unknown)) => StatusCode::NOT_FOUND.into_response(),
        Err(ReviewError::Refused(why)) => {
            // What happened meanwhile is on the page: who decided, and what they said.
            let found = match opened(&state, &reviewer, id).await {
                Ok(found) => found,
                Err(response) => return *response,
            };
            let why = words::review(t, &why, &found);
            again(&state, &reviewer, &found, (decided, why)).await
        }
        Err(ReviewError::Denied) => StatusCode::FORBIDDEN.into_response(),
        Err(ReviewError::Unavailable(_)) => failed(),
    }
}

/// The page again, with what was typed and why nothing was decided.
async fn again(
    state: &AppState,
    reviewer: &Reviewer,
    found: &ReceivedWork,
    (decided, why): (Decided, String),
) -> Response {
    let typed = Typed {
        form: decided.form,
        words: decided.palavras,
        record: decided.registro,
        shows: decided.mostra == "1",
    };
    page(state, reviewer, found, (typed, Some(refused(why)))).await
}

fn approval(t: &I18n, decided: &Decided, found: &ReceivedWork) -> Result<Approval, String> {
    let work = decided
        .form
        .read()
        .map_err(|wrong| words::problems(t, &wrong))?;
    let record = match decided.registro.trim() {
        "" => None,
        number => Some(InstanceId(
            number
                .parse()
                .map_err(|_| t.get("received-work-no-record"))?,
        )),
    };
    let (deposit, files) = numbers(found).ok_or_else(|| t.get("works-file-stopped"))?;
    Ok(Approval {
        kind: words::kind(t, &work.kind),
        shows_record: decided.mostra == "1",
        work,
        record,
        words: decided.palavras.clone(),
        deposit,
        files,
    })
}

/// `GET /equipe/repositorio/recebidos/{work}/arquivos/{file}`: a file of it, to save.
pub(super) async fn file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((number, file)): Path<(i64, i64)>,
    method: Method,
) -> Response {
    let reviewer = match reviewer(&state, &headers) {
        Ok(reviewer) => reviewer,
        Err(response) => return *response,
    };
    let Ok(permit) = std::sync::Arc::clone(&reviewer.works.uploads).try_acquire_owned() else {
        return failed();
    };
    let (actor, moment) = (reviewer.actor, now(&state));
    let (id, file) = (SubmissionId(number), SubmissionFileId(file));
    let read = with(&reviewer.works, move |port| {
        port.open_received_file(actor, (id, file), &moment)
    });
    let (file, reader) = match read.await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return failed(),
    };
    super::files::save((file, reader), permit, &method, headers.get(header::RANGE))
}
