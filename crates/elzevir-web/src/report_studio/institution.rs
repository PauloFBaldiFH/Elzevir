// SPDX-License-Identifier: GPL-3.0-or-later
//! The screens of the reports of the institution (docs/specs/operations/reports.md, "Reports
//! of the institution"): the list, one report's page, the groups, and giving one's own.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::address::{Marked, NotPublic, Validity, not_public};
use elzevir_app::reports::definition;
use elzevir_app::reports::institution::{
    Group, GroupChange, GroupId, InstitutionReport, ReportRefusal, Shelf, group_name,
};
use elzevir_app::reports::studio::{History, LibraryChange, PreviewError, Revision};
use elzevir_app::reports::{ReportError, search_text};
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_web_templates::{
    I18n, InstitutionReportRow, Notice, ReportAddress, ReportGive, ReportGroupRow, ReportGroups,
    ReportOfAll, ReportShelf, ReportsOfAll,
};
use serde::{Deserialize, Serialize};

use super::{access, questions, run_access};
use crate::circulation::refused;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where the reports of the institution are.
pub(crate) const LIST: &str = "/equipe/relatorios/instituicao";
/// Where their groups are.
const GROUPS: &str = "/equipe/relatorios/instituicao/grupos";
/// How many reports a page of the list has.
const PER_PAGE: usize = 50;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list).post(favorite))
        .route(GROUPS, get(groups).post(change_group))
        .route("/equipe/relatorios/instituicao/{id}", get(one).post(change))
        .route(
            "/equipe/relatorios/estudio/{id}/instituicao",
            get(offer).post(give),
        )
}

pub(super) fn page_of(id: i64) -> String {
    format!("{LIST}/{id}")
}

/// Who asks, and what answers.
pub(super) struct Opened {
    pub(super) session: ActiveSession,
    pub(super) account: StaffAccount,
    pub(super) reader: Arc<dyn ReportReader>,
}

impl Opened {
    async fn new(state: &AppState, headers: &HeaderMap) -> Result<Self, Response> {
        let who = access(state, headers).await;
        who.and_then(|who| Self::with(state, who))
            .map_err(|refused| *refused)
    }

    fn with(
        state: &AppState,
        (session, account): (ActiveSession, StaffAccount),
    ) -> Result<Self, Box<Response>> {
        let reader = (state.reports.clone())
            .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
        Ok(Self {
            session,
            account,
            reader,
        })
    }

    /// The same, for the list, which an account that only runs reports opens as well.
    pub(super) async fn to_run(state: &AppState, headers: &HeaderMap) -> Result<Self, Response> {
        let who = run_access(state, headers).await;
        who.and_then(|who| Self::with(state, who))
            .map_err(|refused| *refused)
    }

    /// The same, for whoever keeps the destinations of the institution.
    pub(super) async fn to_administer(
        state: &AppState,
        headers: &HeaderMap,
    ) -> Result<Self, Response> {
        let who = super::super::reports::staff_access(state, headers).await;
        let who = who.map_err(|refused| *refused)?;
        if !who.1.permissions.contains(&Permission::System) {
            return Err(StatusCode::FORBIDDEN.into_response());
        }
        Self::with(state, who).map_err(|refused| *refused)
    }

    /// The same, for a form that carries the token of the session.
    pub(super) async fn to_change(
        state: &AppState,
        headers: &HeaderMap,
        csrf: &str,
    ) -> Result<Self, Response> {
        let opened = Self::new(state, headers).await?;
        if !opened.sent(csrf) {
            return Err(StatusCode::FORBIDDEN.into_response());
        }
        Ok(opened)
    }

    /// Whether a form came from the session's own page.
    pub(super) fn sent(&self, csrf: &str) -> bool {
        tokens_match(&self.session.csrf, csrf)
    }

    /// Whether the account writes reports, and does not only run them.
    fn writes(&self) -> bool {
        (self.account.permissions).contains(&Permission::ReportStudio)
    }

    fn sql(&self) -> bool {
        self.account.permissions.contains(&Permission::ReportSql)
    }

    pub(super) async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&dyn ReportReader) -> Result<T, ReportError> + Send + 'static,
    ) -> Result<T, Response> {
        let reader = Arc::clone(&self.reader);
        match tokio::task::spawn_blocking(move || read(&*reader)).await {
            Ok(Ok(read)) => Ok(read),
            _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
        }
    }

    /// The report as this account may open it, when it is of the institution or, with `own`,
    /// of the account.
    async fn report(&self, id: i64, own: bool) -> Result<History, Response> {
        let (account, sql) = (self.account.id, self.sql());
        self.read(move |reader| reader.history(account, id, None, sql))
            .await?
            .filter(|history| history.of_institution != own)
            .ok_or_else(|| StatusCode::NOT_FOUND.into_response())
    }

    async fn change(&self, id: i64, change: LibraryChange) -> Result<(), PreviewError> {
        let (reader, account) = (Arc::clone(&self.reader), self.account.id);
        tokio::task::spawn_blocking(move || reader.change_library(account, id, change))
            .await
            .unwrap_or(Err(PreviewError::Unavailable))
    }
}

/// Whether this account may read the History of a report: of its own, of one of the
/// institution it opens, or of one that is gone.
pub(crate) async fn may_read(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
) -> Result<(), Response> {
    let opened = Opened::new(state, headers).await?;
    let trail = (state.trail.clone()).ok_or_else(|| StatusCode::NOT_FOUND.into_response())?;
    let gone = tokio::task::spawn_blocking(move || trail.name(AuditEntity::Report, id)).await;
    let Ok(Ok(name)) = gone else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    if name.is_none() {
        return Ok(());
    }
    let (account, sql) = (opened.account.id, opened.sql());
    let open = opened
        .read(move |reader| reader.draft(account, id, sql))
        .await?;
    open.map(|_| ())
        .ok_or_else(|| StatusCode::NOT_FOUND.into_response())
}

/// What to say of a change that was not made, or the answer when there is nothing to say.
pub(super) fn told(t: &I18n, failed: PreviewError) -> Result<Notice, Box<Response>> {
    match failed {
        PreviewError::Told(refusal) => Ok(refused(why(t, &refusal))),
        PreviewError::Refused => Ok(refused(t.get("report-all-refused"))),
        PreviewError::Unavailable => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Why a report was not saved or moved, with what the person can do.
pub(super) fn why(t: &I18n, refusal: &ReportRefusal) -> String {
    match refusal {
        ReportRefusal::Behind { by, at } => {
            let nobody = t.get("trail-no-account");
            let by = by.as_deref().unwrap_or(&nobody);
            t.get_texts("report-all-behind", &[("who", by), ("when", at)])
        }
        ReportRefusal::Taken => t.get("report-all-taken"),
        ReportRefusal::Stale => t.get("form-stale"),
        ReportRefusal::ManyKept { most } => {
            t.get_with("report-kept-many", "most", &most.to_string())
        }
        ReportRefusal::ManySchedules { most } => {
            t.get_with("report-schedule-many", "most", &most.to_string())
        }
        ReportRefusal::ManyKeys { most } => {
            t.get_with("report-key-many", "most", &most.to_string())
        }
        ReportRefusal::TakenDestination => t.get("report-destination-taken"),
        ReportRefusal::ManyDestinations { most } => {
            t.get_with("report-destination-many", "most", &most.to_string())
        }
        ReportRefusal::NotPublic(why) => why_not_public(t, *why),
        ReportRefusal::Full { most } => t.get_with("report-all-full", "most", &most.to_string()),
    }
}

pub(super) fn shown(status: StatusCode, html: Response) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], html).into_response()
}

/// What a page with a notice answers: a refusal is one for the browser as well.
pub(super) fn status_of(notice: Option<&Notice>) -> StatusCode {
    match notice {
        Some(notice) if notice.refused => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::OK,
    }
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Asked {
    q: String,
    /// The number of a group or a subgroup. Empty, as the list sends "any group", asks for all.
    grupo: String,
    favoritos: bool,
    ordem: Order,
    pagina: usize,
}

/// How the list is sorted: as the shelves stand, unless asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Order {
    #[default]
    Grupo,
    Titulo,
    Recentes,
}

impl Asked {
    /// The address of the list as it was asked, at another page.
    fn at(&self, page: usize) -> String {
        let asked = Self {
            q: self.q.clone(),
            grupo: self.grupo.clone(),
            favoritos: self.favoritos,
            ordem: self.ordem,
            pagina: page,
        };
        let query = serde_urlencoded::to_string(asked).unwrap_or_default();
        format!("{LIST}?{query}")
    }
}

/// The shelf a group is: its name, after that of the group it is in.
fn shelf_of(groups: &[Group], id: i64) -> Option<Shelf> {
    let group = groups.iter().find(|group| group.id.0 == id)?;
    let above = group
        .parent
        .and_then(|parent| groups.iter().find(|group| group.id == parent));
    Some(match above {
        Some(above) => Shelf {
            group: above.name.clone(),
            subgroup: Some(group.name.clone()),
        },
        None => Shelf {
            group: group.name.clone(),
            subgroup: None,
        },
    })
}

/// Whether a report stands in a group or, for the group itself, in one of its subgroups.
fn stands_in(shelf: Option<&Shelf>, asked: &Shelf) -> bool {
    shelf.is_some_and(|shelf| {
        shelf.group == asked.group && (asked.subgroup.is_none() || shelf.subgroup == asked.subgroup)
    })
}

fn said(shelf: &Shelf) -> String {
    match &shelf.subgroup {
        Some(subgroup) => format!("{} › {subgroup}", shelf.group),
        None => shelf.group.clone(),
    }
}

/// `GET /equipe/relatorios/instituicao`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let opened = match Opened::to_run(&state, &headers).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let (account, sql) = (opened.account.id, opened.sql());
    let read = opened
        .read(move |reader| {
            Ok((
                reader.institution_reports(account, sql)?,
                reader.report_groups()?,
            ))
        })
        .await;
    let (mut reports, groups) = match read {
        Ok(read) => read,
        Err(response) => return response,
    };
    let group_asked = asked.grupo.parse::<i64>().ok();
    let shelf = group_asked.and_then(|id| shelf_of(&groups, id));
    if !asked.grupo.is_empty() && shelf.is_none() {
        // The group was deleted, or joined to another, since the list was shown.
        return Redirect::to(LIST).into_response();
    }
    let words = search_text(&asked.q);
    if !opened.writes() {
        // The others open in the Studio.
        reports.retain(|report| !report.saved.7);
    }
    let any = !reports.is_empty();
    reports.retain(|report| {
        (words.is_empty() || search_text(&report.saved.1).contains(&words))
            && (!asked.favoritos || report.saved.5)
            && shelf
                .as_ref()
                .is_none_or(|asked| stands_in(report.shelf.as_ref(), asked))
    });
    match asked.ordem {
        // As the store gives them.
        Order::Grupo => {}
        Order::Titulo => reports.sort_by_cached_key(|report| search_text(&report.saved.1)),
        Order::Recentes => reports.sort_by(|a, b| b.saved.4.cmp(&a.saved.4)),
    }
    let total = reports.len();
    let pages = total.div_ceil(PER_PAGE).max(1);
    let page = asked.pagina.clamp(1, pages);
    let rows = reports
        .into_iter()
        .skip((page - 1) * PER_PAGE)
        .take(PER_PAGE)
        .map(row)
        .collect();
    let t = &state.inner.i18n;
    let list = ReportsOfAll {
        t,
        csrf: &opened.session.csrf,
        any,
        writes: opened.writes(),
        rows,
        count: t.get_numbers(
            "report-all-count",
            &[
                ("total", total as u64),
                ("page", page as u64),
                ("pages", pages as u64),
            ],
        ),
        groups: groups
            .iter()
            .filter(|group| group.reports > 0 || Some(group.id.0) == group_asked)
            .filter_map(|group| {
                let shelf = said(&shelf_of(&groups, group.id.0)?);
                Some((group.id.0, shelf, group_asked == Some(group.id.0)))
            })
            .collect(),
        search: &asked.q,
        favorites: asked.favoritos,
        order: match asked.ordem {
            Order::Grupo => "grupo",
            Order::Titulo => "titulo",
            Order::Recentes => "recentes",
        },
        narrowed: !asked.q.is_empty() || asked.favoritos || shelf.is_some(),
        back: asked.at(page),
        previous: (page > 1).then(|| asked.at(page - 1)),
        next: (page < pages).then(|| asked.at(page + 1)),
    };
    shown(StatusCode::OK, render(&list).into_response())
}

fn row(report: InstitutionReport) -> InstitutionReportRow {
    let (id, name, revision, mode, saved_at, favorite, _, edited_here) = report.saved;
    InstitutionReportRow {
        id,
        name,
        shelf: report.shelf.as_ref().map(said),
        sql: mode == "sql",
        revision,
        saved_at,
        favorite,
        runs: !edited_here,
    }
}

#[derive(Deserialize)]
struct Mark {
    csrf: String,
    report_id: i64,
    favorite: bool,
    #[serde(default)]
    volta: String,
}

/// `POST /equipe/relatorios/instituicao`: the mark this account gives a report.
async fn favorite(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Mark>,
) -> Response {
    let opened = match Opened::to_run(&state, &headers).await {
        Ok(opened) if opened.sent(&form.csrf) => opened,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return response,
    };
    let change = LibraryChange::Favorite(form.favorite);
    match opened.change(form.report_id, change).await {
        Ok(()) => {
            // Only the list itself is a way back.
            let query = (form.volta.strip_prefix(LIST))
                .filter(|query| query.starts_with('?'))
                .unwrap_or_default();
            Redirect::to(&format!("{LIST}{query}#relatorio-{}", form.report_id)).into_response()
        }
        Err(PreviewError::Unavailable) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /equipe/relatorios/instituicao/{id}`.
async fn one(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let opened = match Opened::new(&state, &headers).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    show_one(&state, &opened, id, None, None).await
}

/// The page of a report, with what was typed when a change was refused.
pub(super) async fn show_one(
    state: &AppState,
    opened: &Opened,
    id: i64,
    typed: Option<(String, String)>,
    notice: Option<Notice>,
) -> Response {
    let history = match opened.report(id, false).await {
        Ok(history) => history,
        Err(response) => return response,
    };
    let (account, sql) = (opened.account.id, opened.sql());
    let today = crate::patrons::today(state);
    let read = opened
        .read(move |reader| {
            let reports = reader.institution_reports(account, sql)?;
            let shelf = (reports.into_iter())
                .find(|report| report.saved.0 == id)
                .and_then(|report| report.shelf);
            let kept = reader.kept_results(account, id, today)?.len();
            let schedules = reader.schedules(account, id)?.len();
            let marked = reader.marked(id)?;
            Ok((shelf, reader.report_groups()?, (kept, schedules), marked))
        })
        .await;
    let (shelf, groups, (kept, schedules), marked) = match read {
        Ok(read) => read,
        Err(response) => return response,
    };
    let unsaved = typed.is_some();
    let (group, subgroup) = typed.unwrap_or_else(|| {
        shelf.map_or_else(Default::default, |shelf| {
            (shelf.group, shelf.subgroup.unwrap_or_default())
        })
    });
    let last = history.revisions.first();
    let page = ReportOfAll {
        t: &state.inner.i18n,
        csrf: &opened.session.csrf,
        id,
        name: &history.selected.name,
        revision: history.selected.revision,
        saved: last.map_or_else(String::new, |last| saved(&state.inner.i18n, last)),
        runs: questions::runs_here(&history.selected),
        goes: [
            (kept, "report-all-delete-kept", "kept"),
            (schedules, "report-all-delete-schedules", "schedules"),
        ]
        .into_iter()
        .filter(|(count, ..)| *count > 0)
        .map(|(count, key, name)| state.inner.i18n.get_numbers(key, &[(name, count as u64)]))
        .collect(),
        shelf: ReportShelf::new(group, subgroup, &names(&groups), unsaved),
        address: address_of(&state.inner.i18n, opened, &history, marked),
        notice: notice.as_ref(),
    };
    shown(status_of(notice.as_ref()), render(&page).into_response())
}

/// What the page of a report says of its address, when the engine reads the report.
fn address_of(
    t: &I18n,
    opened: &Opened,
    history: &History,
    marked: Option<Marked>,
) -> Option<ReportAddress> {
    if history.selected.mode != "blocks" {
        return None;
    }
    let report = definition::open_in(&history.selected.body, &|named| {
        Some(t.get(questions::word(named)))
    })
    .ok()?;
    let administers = (opened.account.permissions).contains(&Permission::System);
    Some(ReportAddress {
        validities: (Validity::ALL.into_iter())
            .map(|validity| {
                let minutes = validity.minutes();
                let chosen = marked
                    .as_ref()
                    .is_some_and(|marked| marked.validity == validity);
                (minutes, t.get(&format!("report-address-{minutes}")), chosen)
            })
            .collect(),
        parameters: (report.questions())
            .map(|(question, asked)| {
                let label = question.title.clone();
                let label = label.unwrap_or_else(|| questions::label(t, asked));
                (questions::field_of(question), label)
            })
            .collect(),
        marked: marked.is_some(),
        public_by: marked.and_then(|marked| marked.public_by),
        closed: not_public(&report).map(|why| why_not_public(t, why)),
        administers,
    })
}

/// Why a report stays closed to the public.
fn why_not_public(t: &I18n, why: NotPublic) -> String {
    match why {
        NotPublic::Field(field) => t.get_with("report-address-personal", "field", &t.get(field)),
        NotPublic::Lines(entity) => t.get_with("report-address-lines", "entity", &t.get(entity)),
    }
}

/// Who saved a revision, and when.
fn saved(t: &I18n, revision: &Revision) -> String {
    let number = revision.number.to_string();
    let told = [("number", &*number), ("when", &*revision.saved_at)];
    match &revision.saved_by {
        Some(who) => t.get_texts("report-all-saved-by", &[told[0], told[1], ("who", who)]),
        None => t.get_texts("report-all-saved", &told),
    }
}

/// The names of the groups, each with whether it is a subgroup.
fn names(groups: &[Group]) -> Vec<(&str, bool)> {
    groups
        .iter()
        .map(|group| (group.name.as_str(), group.parent.is_some()))
        .collect()
}

#[derive(Deserialize)]
struct Change {
    csrf: String,
    acao: Action,
    #[serde(default)]
    grupo: String,
    #[serde(default)]
    subgrupo: String,
    #[serde(default)]
    revision: i64,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Guardar,
    Apagar,
}

/// `POST /equipe/relatorios/instituicao/{id}`: another shelf, or the end of the report.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Change>,
) -> Response {
    let opened = match Opened::to_change(&state, &headers, &form.csrf).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (change, done, typed) = match form.acao {
        Action::Guardar => {
            let typed = Some((form.grupo.clone(), form.subgrupo.clone()));
            let Some(shelf) = Shelf::written(&form.grupo, &form.subgrupo) else {
                let notice = refused(t.get("report-group-invalid"));
                return show_one(&state, &opened, id, typed, Some(notice)).await;
            };
            (LibraryChange::Shelve(shelf), page_of(id), typed)
        }
        Action::Apagar => {
            let change = LibraryChange::Remove {
                revision: form.revision,
                name: form.name,
            };
            (change, LIST.to_owned(), None)
        }
    };
    match opened.change(id, change).await {
        Ok(()) => Redirect::to(&done).into_response(),
        Err(failed) => match told(t, failed) {
            Ok(notice) => show_one(&state, &opened, id, typed, Some(notice)).await,
            Err(response) => *response,
        },
    }
}

/// `GET /equipe/relatorios/instituicao/grupos`.
async fn groups(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match Opened::new(&state, &headers).await {
        Ok(opened) => show_groups(&state, &opened, None).await,
        Err(response) => response,
    }
}

/// The groups, with the name that was refused in its place.
async fn show_groups(
    state: &AppState,
    opened: &Opened,
    refusal: Option<(i64, String, Notice)>,
) -> Response {
    let groups = match opened.read(|reader| reader.report_groups()).await {
        Ok(groups) => groups,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (typed, notice) = refusal.map_or((None, None), |(id, name, notice)| {
        (Some((id, name)), Some(notice))
    });
    let page = ReportGroups {
        t,
        csrf: &opened.session.csrf,
        rows: groups
            .iter()
            .map(|group| {
                let id = group.id.0;
                let typed = (typed.as_ref())
                    .filter(|(typed, _)| *typed == id)
                    .map(|(_, name)| name.clone());
                ReportGroupRow {
                    id,
                    inside: group.parent.is_some(),
                    refused: typed.is_some(),
                    typed: typed.unwrap_or_else(|| group.name.clone()),
                    name: group.name.clone(),
                    reports: t.get_numbers("report-group-count", &[("count", group.reports)]),
                }
            })
            .collect(),
        notice: notice.as_ref(),
    };
    shown(status_of(notice.as_ref()), render(&page).into_response())
}

#[derive(Deserialize)]
struct GroupForm {
    csrf: String,
    acao: Action,
    group: i64,
    #[serde(default)]
    name: String,
}

/// `POST /equipe/relatorios/instituicao/grupos`: another name, or the end of the group.
async fn change_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<GroupForm>,
) -> Response {
    let opened = match Opened::to_change(&state, &headers, &form.csrf).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let change = match form.acao {
        Action::Apagar => GroupChange::Remove,
        Action::Guardar => {
            if group_name(&form.name).is_none() {
                let notice = refused(t.get("report-group-invalid"));
                return show_groups(&state, &opened, Some((form.group, form.name, notice))).await;
            }
            GroupChange::Rename(form.name.clone())
        }
    };
    let (reader, account) = (Arc::clone(&opened.reader), opened.account.id);
    let group = GroupId(form.group);
    let done =
        tokio::task::spawn_blocking(move || reader.change_report_group(account, group, change));
    match done.await.unwrap_or(Err(PreviewError::Unavailable)) {
        Ok(()) => Redirect::to(GROUPS).into_response(),
        Err(failed) => match told(t, failed) {
            Ok(notice) => show_groups(&state, &opened, Some((form.group, form.name, notice))).await,
            Err(response) => *response,
        },
    }
}

/// `GET /equipe/relatorios/estudio/{id}/instituicao`: a report of one's own, to give.
async fn offer(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    match Opened::new(&state, &headers).await {
        Ok(opened) => show_offer(&state, &opened, id, None).await,
        Err(response) => response,
    }
}

#[derive(Deserialize)]
struct Given {
    csrf: String,
    revision: i64,
    name: String,
    grupo: String,
    subgrupo: String,
}

async fn show_offer(
    state: &AppState,
    opened: &Opened,
    id: i64,
    refusal: Option<(Given, Notice)>,
) -> Response {
    let history = match opened.report(id, true).await {
        Ok(history) => history,
        Err(response) => return response,
    };
    let groups = match opened.read(|reader| reader.report_groups()).await {
        Ok(groups) => groups,
        Err(response) => return response,
    };
    let unsaved = refusal.is_some();
    let (name, group, subgroup, notice) = match refusal {
        Some((typed, notice)) => (typed.name, typed.grupo, typed.subgrupo, Some(notice)),
        None => (
            history.selected.name.clone(),
            String::new(),
            String::new(),
            None,
        ),
    };
    let page = ReportGive {
        t: &state.inner.i18n,
        csrf: &opened.session.csrf,
        id,
        own_name: &history.selected.name,
        revision: history.selected.revision,
        name: &name,
        shelf: ReportShelf::new(group, subgroup, &names(&groups), unsaved),
        notice: notice.as_ref(),
    };
    shown(status_of(notice.as_ref()), render(&page).into_response())
}

/// `POST /equipe/relatorios/estudio/{id}/instituicao`.
async fn give(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Given>,
) -> Response {
    let opened = match Opened::to_change(&state, &headers, &form.csrf).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let name = form.name.trim().to_owned();
    let refusal = if name.is_empty() || name.chars().count() > 100 {
        Some(refused(t.get("report-give-name")))
    } else {
        match Shelf::written(&form.grupo, &form.subgrupo) {
            None => Some(refused(t.get("report-group-invalid"))),
            Some(shelf) => {
                let change = LibraryChange::Give {
                    revision: form.revision,
                    name,
                    shelf,
                };
                match opened.change(id, change).await {
                    Ok(()) => return Redirect::to(&page_of(id)).into_response(),
                    Err(failed) => match told(t, failed) {
                        Ok(notice) => Some(notice),
                        Err(response) => return *response,
                    },
                }
            }
        }
    };
    show_offer(&state, &opened, id, refusal.map(|notice| (form, notice))).await
}
