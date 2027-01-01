// SPDX-License-Identifier: GPL-3.0-or-later
//! The repositories the library harvests by OAI-PMH, under the import
//! (docs/specs/catalog/oai-harvesting.md, section 3).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::authority_search::AuthorityClass;
use elzevir_app::harvest_sources::{
    AuthorityThere, DELETED_SHOWN, DeletedThere, HarvestCounts, HarvestMail, HarvestProblem,
    HarvestRun, HarvestSource, HarvestSourceCommand, HarvestSourceError, HarvestSourceFields,
    HarvestSourceId, HarvestSourceRefusal, HarvestSources, HarvestState, Holds, MAX_SOURCE_NAME,
    MAX_SOURCES,
};
use elzevir_app::import::batches::{BatchCommand, BatchReply, BatchState};
use elzevir_app::import::harvest::{HarvestError, LeftOut, Limit, PageError, RequestProblem};
use elzevir_app::import::independent::Class;
use elzevir_app::reports::delivery::ReportMessage;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    AuthorityThereRow, DeletedThereRow, HarvestLine, I18n, PendingChip, RepositoriesPage,
    RepositoryField, RepositoryForm, RepositoryPage, RepositoryRow, RepositoryView,
};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::patrons::{moment_text, shown};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render, staff_bar};

/// The address of the list.
pub(crate) const LIST: &str = "/equipe/acervo/importar/repositorios";

/// The addresses of this module; the History is with the others.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list))
        .route(
            "/equipe/acervo/importar/repositorios/novo",
            get(new).post(add),
        )
        .route(
            "/equipe/acervo/importar/repositorios/{id}",
            get(show).post(change),
        )
}

/// Whether the operator harvests: whoever imports records does.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.protocols.sources.is_some() && staff_bar::imports(state, session)
}

/// Whether the operator keeps the list too.
pub(crate) fn kept_by(state: &AppState, session: &ActiveSession) -> bool {
    offered(state, session) && keeps(session)
}

fn keeps(session: &ActiveSession) -> bool {
    session.identity.can(Permission::CatalogServers)
}

type Port = Arc<dyn HarvestSources>;

/// The signed-in operator and the repositories, or the answer that ends the request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.protocols.sources.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Cataloguing) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])));
    }
    Ok((session, port))
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
    )
        .into_response()
}

/// The page of a repository.
fn page_of(id: HarvestSourceId) -> String {
    format!("{LIST}/{}", id.0)
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn counted(t: &I18n, key: &str, count: usize) -> String {
    t.get_numbers(key, &[("count", number(count))])
}

/// `at` in the library's time zone, as it writes a day and a time.
fn moment(state: &AppState, at: Timestamp) -> String {
    let at = at.to_zoned(state.inner.config.time_zone.clone());
    moment_text(&state.inner.i18n, at.datetime())
}

/// How a harvest is or how it ended, in words.
fn state_text(t: &I18n, run: &HarvestRun) -> String {
    match (run.state, &run.problem) {
        (HarvestState::Waiting, _) => t.get("repositories-run-waiting"),
        (HarvestState::Running, _) => t.get("repositories-run-running"),
        (HarvestState::Done, _) => t.get("repositories-run-done"),
        (HarvestState::Stopped, _) => t.get("repositories-run-stopped"),
        (HarvestState::Failed, None) => t.get("repositories-run-failed"),
        (HarvestState::Failed, Some(problem)) => problem_text(t, problem),
    }
}

/// Why a harvest stopped by itself, with what to do.
fn problem_text(t: &I18n, problem: &HarvestProblem) -> String {
    let error = match problem {
        HarvestProblem::Harvest(error) => error,
        HarvestProblem::Request => return t.get("repositories-problem-request"),
        HarvestProblem::Batch => return t.get("repositories-problem-batch"),
        HarvestProblem::Operator => return t.get("repositories-problem-operator"),
    };
    match error {
        HarvestError::Page { page, source } => {
            let page = page.to_string();
            match source {
                PageError::Refused { code, message } => t.get_texts(
                    "repositories-problem-refused",
                    &[("code", code), ("message", message)],
                ),
                PageError::Status(status) => t.get_texts(
                    "repositories-problem-status",
                    &[("status", &status.to_string()), ("page", &page)],
                ),
                PageError::NotOai => t.get("repositories-problem-not-oai"),
                PageError::NoResponse(_) => {
                    t.get_with("repositories-problem-silent", "page", &page)
                }
            }
        }
        HarvestError::Loop { .. } => t.get("repositories-problem-loop"),
        HarvestError::TooLarge(Limit::Records | Limit::Pages | Limit::Bytes) => {
            t.get("repositories-problem-large")
        }
        HarvestError::Stopped => t.get("repositories-run-stopped"),
    }
}

/// The numbers of a harvest that ended well, without the ones that are zero.
fn counts_text(t: &I18n, holds: Holds, counts: &HarvestCounts) -> Vec<String> {
    let brought = match holds {
        Holds::Records => "repositories-count-brought",
        Holds::Authorities => "repositories-count-brought-authorities",
    };
    let brought = Some(counted(t, brought, counts.brought));
    let others = [
        ("repositories-count-unchanged", counts.unchanged),
        ("repositories-count-changed", counts.changed),
        ("repositories-count-deleted", counts.deleted),
        ("repositories-count-refused", counts.refused),
        ("repositories-count-repeated", counts.repeated),
    ];
    brought
        .into_iter()
        .chain(
            others
                .into_iter()
                .filter(|(_, count)| *count > 0)
                .map(|(key, count)| counted(t, key, count)),
        )
        .collect()
}

/// The message that says how a daily harvest of `source` went (item 20): its numbers, never
/// a title, and what to do.
#[must_use]
pub fn harvest_message(
    (t, zone): (&I18n, &TimeZone),
    source: &HarvestSource,
    run: &HarvestRun,
    to: &str,
) -> ReportMessage {
    let name = &source.fields.name;
    let asked = moment_text(t, run.asked.to_zoned(zone.clone()).datetime());
    let done = run.state == HarvestState::Done;
    let mut lines = vec![
        t.get_texts(
            "repositories-mail-about",
            &[("name", name), ("when", &asked)],
        ),
        state_text(t, run),
    ];
    if done {
        lines.extend(
            counts_text(t, run.holds, &run.counts)
                .into_iter()
                .map(|count| format!("- {count}")),
        );
    }
    let next = match (&run.batch, &run.login) {
        (Some(_), Some(login)) => Some(t.get_with("repositories-mail-review", "login", login)),
        (Some(_), None) => Some(t.get("repositories-mail-review-gone")),
        (None, _) if done => None,
        (None, _) => Some(t.get("repositories-mail-look")),
    };
    lines.extend(next);
    let subject = if done {
        "repositories-mail-done"
    } else {
        "repositories-mail-failed"
    };
    ReportMessage {
        to: to.to_owned(),
        subject: t.get_with(subject, "name", name),
        body: lines.join("\n"),
        file: None,
    }
}

/// What the daily harvests left for the operator, on the Catalog card of the staff home
/// (item 19): the batches that wait for them, and the repositories whose last harvest failed.
pub(crate) async fn home_chips(state: &AppState, session: &ActiveSession) -> Vec<PendingChip> {
    if !offered(state, session) {
        return Vec::new();
    }
    let (Some(port), operator) = (state.protocols.sources.clone(), session.identity.id) else {
        return Vec::new();
    };
    let read = tokio::task::spawn_blocking(move || port.daily_results(operator)).await;
    let Ok(Ok(left)) = read else {
        return Vec::new();
    };
    let waiting = open_batches(state, session, BatchCommand::List, &left.batches).await
        + open_batches(
            state,
            session,
            BatchCommand::ClassList(Class::Authorities),
            &left.authorities,
        )
        .await;
    [
        ("home-pending-harvests", waiting),
        ("home-pending-harvests-failed", left.failed),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(key, count)| PendingChip {
        module: "hub-catalog",
        text: counted(&state.inner.i18n, key, count),
        href: Some(LIST.to_owned()),
    })
    .collect()
}

/// How many of the batches `asked` for are still open in the ones `command` lists.
async fn open_batches(
    state: &AppState,
    session: &ActiveSession,
    command: BatchCommand,
    asked: &[String],
) -> usize {
    if asked.is_empty() {
        return 0;
    }
    match super::batch_reply(state, session, command).await {
        Some(BatchReply::List(batches)) => batches
            .iter()
            .filter(|batch| batch.state != BatchState::Closed && asked.contains(&batch.id))
            .count(),
        _ => 0,
    }
}

const fn reason_key(reason: LeftOut) -> &'static str {
    match reason {
        LeftOut::Deleted => "repositories-reason-deleted",
        LeftOut::Unknown => "repositories-reason-unknown",
        LeftOut::NoTitle => "repositories-reason-title",
        LeftOut::NotText => "repositories-reason-text",
        LeftOut::NotAuthority => "repositories-reason-authority",
        LeftOut::SameNumber => "repositories-reason-number",
        LeftOut::Unresolved => "repositories-reason-unresolved",
    }
}

fn line(state: &AppState, session: &ActiveSession, run: HarvestRun) -> HarvestLine {
    let t = &state.inner.i18n;
    let own = run.operator == session.identity.id;
    let named = run.refused.len();
    HarvestLine {
        asked: moment(state, run.asked),
        from: run.from.map_or_else(
            || t.get("repositories-from-start"),
            |day| t.get_with("repositories-from-day", "day", &shown(t, day)),
        ),
        state: state_text(t, &run),
        counts: if run.state == HarvestState::Done {
            counts_text(t, run.holds, &run.counts)
        } else {
            Vec::new()
        },
        batch_of_another: run.batch.is_some() && !own,
        batch: run.batch.filter(|_| own).map(|batch| {
            let root = match run.holds {
                Holds::Records => super::ROOT,
                Holds::Authorities => super::scoped::root(Class::Authorities),
            };
            format!("{root}/{batch}")
        }),
        refused: run
            .refused
            .into_iter()
            .map(|(identifier, reason)| (identifier, t.get(reason_key(reason))))
            .collect(),
        refused_more: (run.counts.refused > named).then(|| {
            t.get_numbers(
                "repositories-refused-more",
                &[
                    ("shown", number(named)),
                    ("total", number(run.counts.refused)),
                ],
            )
        }),
        operator: if run.automatic {
            t.get("repositories-run-daily")
        } else {
            run.login.unwrap_or_else(|| t.get("import-library-gone"))
        },
        not_told: run.mail == Some(HarvestMail::NotSent),
    }
}

/// Query string: what the last command did.
#[derive(Default, Deserialize)]
struct Done {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/acervo/importar/repositorios`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = tokio::task::spawn_blocking(move || {
        port.harvest_sources()?
            .into_iter()
            .map(|source| {
                let last = port.harvest_runs(source.id)?.into_iter().next();
                Ok((source, last))
            })
            .collect::<Result<Vec<_>, HarvestSourceError>>()
    })
    .await;
    let Ok(Ok(sources)) = read else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let rows: Vec<RepositoryRow> = sources
        .into_iter()
        .map(|(source, last)| RepositoryRow {
            url: page_of(source.id),
            name: source.fields.name,
            address: source.fields.address,
            set: source.fields.set,
            state: t.get(if source.fields.paused {
                "repositories-state-paused"
            } else if source.fields.daily {
                "repositories-state-daily"
            } else {
                "repositories-state-used"
            }),
            last: last.map_or_else(
                || t.get("repositories-never"),
                |run| format!("{}: {}", moment(&state, run.asked), state_text(t, &run)),
            ),
        })
        .collect();
    let notice = match done.feito.as_deref() {
        Some("apagado") => Some((t.get("repositories-deleted-done"), false)),
        Some("sumiu") => Some((t.get("repositories-error-gone"), true)),
        _ => None,
    };
    render(&RepositoriesPage {
        t,
        keeps: keeps(&session),
        total: counted(t, "repositories-total", rows.len()),
        rows,
        notice,
    })
    .into_response()
}

/// What a page says above its forms.
#[derive(Default)]
struct Said {
    notice: Option<String>,
    refused: Option<(String, Option<RepositoryField>)>,
    conflict: bool,
    typed: Option<HarvestSourceFields>,
}

/// The form over `kept`, holding what was typed when it was refused.
fn form_of(kept: Option<&HarvestSource>, typed: Option<HarvestSourceFields>) -> RepositoryForm {
    let unsaved = typed
        .as_ref()
        .is_some_and(|typed| kept.is_none_or(|kept| kept.fields != *typed));
    let fields = typed.or_else(|| kept.map(|kept| kept.fields.clone()));
    let fields = fields.unwrap_or_else(|| HarvestSourceFields {
        name: String::new(),
        address: String::new(),
        holds: Holds::Records,
        format: "marcxml".to_owned(),
        set: None,
        own_network: false,
        paused: false,
        daily: false,
        report_to: None,
    });
    RepositoryForm {
        row_version: kept.map(|kept| kept.row_version),
        name: fields.name,
        address: fields.address,
        authorities: fields.holds == Holds::Authorities,
        format: fields.format,
        set: fields.set.unwrap_or_default(),
        own_network: fields.own_network,
        paused: fields.paused,
        daily: fields.daily,
        report_to: fields.report_to.unwrap_or_default(),
        unsaved,
    }
}

fn authority_row(state: &AppState, authority: AuthorityThere) -> AuthorityThereRow {
    let t = &state.inner.i18n;
    let zone = state.inner.config.time_zone.clone();
    let class = if authority.agent {
        AuthorityClass::Agent
    } else {
        AuthorityClass::Subject
    };
    AuthorityThereRow {
        url: crate::authority_list::address(&authority.heading, class, 1),
        heading: authority.heading,
        there: authority
            .there
            .unwrap_or_else(|| t.get("repositories-authority-deleted")),
        works: counted(t, "authority-list-works", authority.works),
        since: shown(t, authority.since.to_zoned(zone).date()),
        identifier: authority.identifier,
    }
}

fn deleted_row(state: &AppState, record: DeletedThere) -> DeletedThereRow {
    let t = &state.inner.i18n;
    let zone = state.inner.config.time_zone.clone();
    DeletedThereRow {
        url: format!("/equipe/acervo/instancia/{}", record.instance.0),
        title: record.title,
        copies: counted(t, "repositories-copies", record.copies),
        since: shown(t, record.since.to_zoned(zone).date()),
        identifier: record.identifier,
    }
}

/// How many lines there are, saying it when the page shows only the first ones. The texts
/// are `{texts}-total` and `{texts}-first`.
fn listed(t: &I18n, texts: &str, shown: usize, total: usize) -> String {
    if total > DELETED_SHOWN {
        t.get_numbers(
            &format!("{texts}-first"),
            &[("shown", number(shown)), ("total", number(total))],
        )
    } else {
        counted(t, &format!("{texts}-total"), total)
    }
}

/// The harvests of a repository and what they left.
struct Reading {
    runs: Vec<HarvestRun>,
    /// The first day the next harvest proposes.
    proposed: Option<Date>,
    deleted: (Vec<DeletedThere>, usize),
    authorities: (Vec<AuthorityThere>, usize),
}

impl Reading {
    /// The harvests are read first: one can end meanwhile, and a page that says so has to
    /// show what it left. The other way round would propose to ask for everything again.
    fn of(
        port: &dyn HarvestSources,
        id: HarvestSourceId,
        origin: &str,
    ) -> Result<Self, HarvestSourceError> {
        let runs = port.harvest_runs(id)?;
        let sources = port.harvest_sources()?;
        Ok(Self {
            runs,
            proposed: sources
                .iter()
                .find(|source| source.id == id)
                .and_then(HarvestSource::proposed_day),
            deleted: port.deleted_there(id)?,
            authorities: port.authorities_there(id, origin)?,
        })
    }
}

/// The page of `kept`, or of a new repository.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: Port,
    kept: Option<HarvestSource>,
    said: Said,
) -> Response {
    let t = &state.inner.i18n;
    let read = match &kept {
        None => None,
        Some(kept) => {
            let id = kept.id;
            // One kept from before a rule changed may not be asked; then nothing came of it.
            let origin = kept.fields.request(None).map(|request| request.host());
            let read = tokio::task::spawn_blocking(move || {
                Reading::of(port.as_ref(), id, &origin.unwrap_or_default())
            });
            let Ok(Ok(read)) = read.await else {
                return unavailable();
            };
            Some(read)
        }
    };
    let view = kept.as_ref().zip(read).map(
        |(
            kept,
            Reading {
                runs,
                proposed,
                deleted: (deleted, total),
                authorities: (authorities, all),
            },
        )| RepositoryView {
            authorities: kept.fields.holds == Holds::Authorities,
            authorities_total: listed(t, "repositories-authorities", authorities.len(), all),
            authorities_there: authorities
                .into_iter()
                .map(|authority| authority_row(state, authority))
                .collect(),
            name: kept.fields.name.clone(),
            address: kept.fields.address.clone(),
            format: kept.fields.format.clone(),
            set: kept.fields.set.clone(),
            paused: kept.fields.paused,
            daily: kept.daily_by.as_ref().map(|by| match &by.login {
                Some(login) => t.get_with("repositories-daily-by", "login", login),
                None => t.get("repositories-daily-gone"),
            }),
            report_to: kept.fields.report_to.clone(),
            going_on: runs
                .iter()
                .find(|run| run.state.is_open())
                .map(|run| match run.state {
                    HarvestState::Running if run.counts.pages > 0 => t.get_numbers(
                        "repositories-going-on",
                        &[
                            ("pages", number(run.counts.pages)),
                            ("records", number(run.counts.brought)),
                        ],
                    ),
                    _ => state_text(t, run),
                }),
            proposed: proposed.map(|day| day.to_string()).unwrap_or_default(),
            runs: runs
                .into_iter()
                .map(|run| line(state, session, run))
                .collect(),
            deleted_total: listed(t, "repositories-deleted", deleted.len(), total),
            deleted: deleted
                .into_iter()
                .map(|record| deleted_row(state, record))
                .collect(),
        },
    );
    let status = if said.refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&RepositoryPage {
        t,
        csrf: &session.csrf,
        heading: kept.as_ref().map_or_else(
            || t.get("repositories-new"),
            |kept| t.get_with("repositories-one", "name", &kept.fields.name),
        ),
        action: kept
            .as_ref()
            .map_or_else(|| format!("{LIST}/novo"), |kept| page_of(kept.id)),
        view,
        form: keeps(session).then(|| form_of(kept.as_ref(), said.typed)),
        notice: said.notice,
        refused: said.refused,
        conflict: said.conflict,
    });
    (status, body).into_response()
}

/// `GET /equipe/acervo/importar/repositorios/novo`.
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !keeps(&session) {
        return crate::refusal::lacks(&[Permission::CatalogServers]);
    }
    page(&state, &session, port, None, Said::default()).await
}

/// The repository of that number; `None` when there is none.
async fn find(port: &Port, id: i64) -> Result<Option<HarvestSource>, Box<Response>> {
    let port = Arc::clone(port);
    match tokio::task::spawn_blocking(move || port.harvest_sources()).await {
        Ok(Ok(sources)) => Ok(sources.into_iter().find(|source| source.id.0 == id)),
        _ => Err(Box::new(unavailable())),
    }
}

/// `GET /equipe/acervo/importar/repositorios/{id}`.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(done): Query<Done>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notice = match done.feito.as_deref() {
        Some("salvo") => Some("repositories-saved"),
        Some("coleta") => Some("repositories-started"),
        Some("parada") => Some("repositories-stopped"),
        Some("mantido") => Some("repositories-kept"),
        _ => None,
    };
    match find(&port, id).await {
        Ok(Some(source)) => {
            let said = Said {
                notice: notice.map(|key| state.inner.i18n.get(key)),
                ..Said::default()
            };
            page(&state, &session, port, Some(source), said).await
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(response) => *response,
    }
}

/// What the buttons ask.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Asked {
    Coletar,
    Parar,
    Manter,
    Salvar,
    Apagar,
}

/// A posted form; each button posts only its fields.
#[derive(Deserialize)]
struct Posted {
    csrf: String,
    acao: Asked,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    endereco: String,
    #[serde(default)]
    guarda: String,
    #[serde(default)]
    formato: String,
    #[serde(default)]
    conjunto: String,
    #[serde(default)]
    rede: String,
    #[serde(default)]
    pausado: String,
    #[serde(default)]
    diaria: String,
    #[serde(default)]
    aviso: String,
    #[serde(default)]
    desde: String,
    #[serde(default)]
    tudo: String,
    #[serde(default)]
    registro: String,
}

impl Posted {
    fn fields(&self) -> HarvestSourceFields {
        let set = self.conjunto.trim();
        let aviso = self.aviso.trim();
        HarvestSourceFields {
            name: self.nome.trim().to_owned(),
            address: self.endereco.trim().to_owned(),
            holds: Holds::from_name(&self.guarda),
            format: self.formato.trim().to_owned(),
            set: (!set.is_empty()).then(|| set.to_owned()),
            own_network: self.rede == "sim",
            paused: self.pausado == "sim",
            daily: self.diaria == "sim",
            report_to: (!aviso.is_empty()).then(|| aviso.to_owned()),
        }
    }
}

/// `POST /equipe/acervo/importar/repositorios/novo`.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if posted.acao != Asked::Salvar {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let command = HarvestSourceCommand::Add(posted.fields());
    write(&state, &session, port, None, (&posted, command)).await
}

/// `POST /equipe/acervo/importar/repositorios/{id}`: harvests, stops, keeps a deleted
/// record, saves or deletes.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let kept = match find(&port, id).await {
        Ok(Some(kept)) => kept,
        Ok(None) => return gone(),
        Err(response) => return *response,
    };
    let (source, name) = (kept.id, kept.fields.name.clone());
    let command = match posted.acao {
        Asked::Coletar => {
            let day = posted.desde.trim();
            let from = if day.is_empty() {
                None
            } else if let Ok(day) = day.parse::<Date>() {
                Some(day)
            } else {
                let said = Said {
                    refused: Some((state.inner.i18n.get("repositories-error-day"), None)),
                    ..Said::default()
                };
                return page(&state, &session, port, Some(kept), said).await;
            };
            HarvestSourceCommand::Start {
                source,
                name,
                from,
                again: posted.tudo == "sim",
                at: Timestamp::now(),
            }
        }
        Asked::Parar => HarvestSourceCommand::Stop {
            source,
            name,
            at: Timestamp::now(),
        },
        Asked::Manter => HarvestSourceCommand::Keep {
            source,
            name,
            identifier: posted.registro.clone(),
        },
        Asked::Salvar => HarvestSourceCommand::Change {
            source,
            row_version: posted.row_version,
            fields: posted.fields(),
        },
        Asked::Apagar => HarvestSourceCommand::Delete {
            source,
            row_version: posted.row_version,
            name,
        },
    };
    write(&state, &session, port, Some(kept), (&posted, command)).await
}

/// The answer to a change of a repository somebody deleted.
fn gone() -> Response {
    Redirect::to(&format!("{LIST}?feito=sumiu")).into_response()
}

async fn write(
    state: &AppState,
    session: &ActiveSession,
    port: Port,
    kept: Option<HarvestSource>,
    (posted, command): (&Posted, HarvestSourceCommand),
) -> Response {
    let needed = if command.changes_list() {
        Permission::CatalogServers
    } else {
        Permission::Cataloguing
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&port);
    let changed =
        tokio::task::spawn_blocking(move || writer.change_harvest(Some(actor), command)).await;
    let done = match posted.acao {
        Asked::Salvar => "salvo",
        Asked::Coletar => "coleta",
        Asked::Parar => "parada",
        Asked::Manter => "mantido",
        Asked::Apagar => "apagado",
    };
    match changed {
        Ok(Ok(_)) if posted.acao == Asked::Apagar => {
            Redirect::to(&format!("{LIST}?feito={done}")).into_response()
        }
        Ok(Ok(source)) => {
            Redirect::to(&format!("{}?feito={done}", page_of(source))).into_response()
        }
        Ok(Err(HarvestSourceError::Refused(HarvestSourceRefusal::Unknown))) => gone(),
        // It ended by itself, or somebody else decided first: the page shows how it is now.
        Ok(Err(HarvestSourceError::Refused(HarvestSourceRefusal::Nothing))) => {
            kept.map_or_else(gone, |kept| Redirect::to(&page_of(kept.id)).into_response())
        }
        Ok(Err(HarvestSourceError::Refused(refusal))) => {
            // What was typed stays, over the version kept now: saving again is a decision.
            let said = Said {
                refused: Some(refused_text(&state.inner.i18n, refusal)),
                conflict: refusal == HarvestSourceRefusal::Stale,
                typed: (posted.acao == Asked::Salvar).then(|| posted.fields()),
                notice: None,
            };
            page(state, session, port, kept, said).await
        }
        Ok(Err(HarvestSourceError::Denied)) => crate::refusal::lacks(&[needed]),
        _ => unavailable(),
    }
}

/// Why a change was refused, and the field to correct.
fn refused_text(t: &I18n, refusal: HarvestSourceRefusal) -> (String, Option<RepositoryField>) {
    let limited = |key: &str, limit: usize| t.get_numbers(key, &[("limit", number(limit))]);
    match refusal {
        HarvestSourceRefusal::BadName => (
            limited("repositories-error-name", MAX_SOURCE_NAME),
            Some(RepositoryField::Name),
        ),
        HarvestSourceRefusal::BadMail => (
            t.get("repositories-error-mail"),
            Some(RepositoryField::Mail),
        ),
        HarvestSourceRefusal::NoAuthorities => (
            t.get("repositories-error-authorities"),
            Some(RepositoryField::Format),
        ),
        HarvestSourceRefusal::NameTaken => (
            t.get("repositories-error-taken"),
            Some(RepositoryField::Name),
        ),
        HarvestSourceRefusal::Request(RequestProblem::Address(_)) => (
            t.get("repositories-error-address"),
            Some(RepositoryField::Address),
        ),
        HarvestSourceRefusal::Request(RequestProblem::Query) => (
            t.get("repositories-error-query"),
            Some(RepositoryField::Address),
        ),
        HarvestSourceRefusal::Request(RequestProblem::Format) => (
            t.get("repositories-error-format"),
            Some(RepositoryField::Format),
        ),
        HarvestSourceRefusal::Request(RequestProblem::Set) => {
            (t.get("repositories-error-set"), Some(RepositoryField::Set))
        }
        HarvestSourceRefusal::TooMany => (limited("repositories-error-many", MAX_SOURCES), None),
        HarvestSourceRefusal::Unknown | HarvestSourceRefusal::Nothing => {
            (t.get("repositories-error-gone"), None)
        }
        HarvestSourceRefusal::Stale => (t.get("repositories-error-stale"), None),
        HarvestSourceRefusal::Paused => (t.get("repositories-error-paused"), None),
        HarvestSourceRefusal::GoingOn => (t.get("repositories-error-going"), None),
    }
}

#[cfg(test)]
#[path = "repositories_tests.rs"]
mod tests;
