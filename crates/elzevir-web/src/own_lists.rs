// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's own lists in their account (docs/specs/opac/lists.md, items 15, 17, 18 and
//! 22 to 25): "My lists", one list's page, the owner's forms, their invitation links and
//! the people they share with. A list the patron neither owns nor shares answers 404, so
//! its existence is not told to strangers.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::opac_lists::{OwnListPage, own_list, own_lists};
use elzevir_app::password_recovery::key_hash;
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::patron_lists::{
    ListSharee, PatronListChange, PatronListCommand, PatronListOutput, PatronListRefusal,
    PatronLists, PatronListsError,
};
use elzevir_app::record_lists::ListId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::record_list::{
    ListAct, ListName, ListRefusal, ListSort, ListStanding, WhoMayChange, may,
};
use elzevir_web_templates::{
    I18n, Notice, OpacOwnList, OpacOwnLists, OwnListForms, OwnListRow, OwnListSharing,
    PickedTitles, RemovableTitle, ResultLine, SharedWith,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::library_lists::{sort_choices, titles};
use crate::opac::BesideRows;
use crate::opac::result_line;
use crate::opac_lists::{beside, page_links};
use crate::patron_login::{current_patron, no_store};
use crate::security::{random_token, tokens_match};
use crate::session::Live;
use crate::{AppState, render};

/// Where the patron's lists are.
pub(crate) const LISTS: &str = "/conta/listas";

/// The account pages of a patron's lists (items 15, 17 and 18).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LISTS, get(lists).post(create))
        .route("/conta/listas/{id}", get(show).post(change))
        .route("/conta/listas/{id}/apagar", post(delete))
}

/// The page of list `id`.
pub(crate) fn page_of(id: ListId) -> String {
    format!("{LISTS}/{}", id.0)
}

/// The signed-in patron and the lists.
pub(crate) type Opened = (Live<PatronIdentity>, Arc<dyn PatronLists>);

/// The signed-in patron and the lists, or the answer that ends the request: 404 while the
/// library keeps no lists, the sign-in page without a session (item 15).
pub(crate) fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(lists) = state.patron_lists.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let Some(session) = current_patron(state, headers) else {
        return Err(Box::new(Redirect::to("/conta/entrar").into_response()));
    };
    Ok((session, lists))
}

/// Sends `change` for the patron, at the server's clock (item 20).
pub(crate) async fn send(
    lists: Arc<dyn PatronLists>,
    session: &Live<PatronIdentity>,
    change: PatronListChange,
) -> Result<PatronListOutput, PatronListsError> {
    let command = PatronListCommand {
        patron: session.identity.id,
        change,
        at: Timestamp::now(),
    };
    tokio::task::spawn_blocking(move || lists.change_patron_list(command))
        .await
        .unwrap_or_else(|error| Err(PatronListsError::Unavailable(error.to_string())))
}

/// "Shared by …", when the owner has a given name.
pub(crate) fn shared_by(t: &I18n, owner: Option<&str>) -> Option<String> {
    owner.map(|name| t.get_with("opac-own-lists-shared-by", "name", name))
}

/// Whether `notice` is a refusal, which answers the page with 422.
pub(crate) fn is_refusal(notice: Option<&Notice>) -> bool {
    notice.is_some_and(|notice| notice.refused)
}

/// The page, answered with 422 when it shows a refusal.
pub(crate) fn answered(mut response: Response, refusal: bool) -> Response {
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    no_store(response)
}

/// Query string of "My lists".
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListsParams {
    /// The name of the list just deleted.
    #[serde(default)]
    apagada: Option<String>,
    /// The name of the shared list just left.
    #[serde(default)]
    saiu: Option<String>,
}

/// `GET /conta/listas`: the patron's lists, then those shared with them (item 15).
pub(crate) async fn lists(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListsParams>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match (params.apagada, params.saiu) {
        (Some(name), _) => Some(ok(t.get_with("opac-own-list-deleted", "name", &name))),
        (None, Some(name)) => Some(ok(t.get_with("opac-own-list-left", "name", &name))),
        (None, None) => None,
    };
    lists_page(
        &state,
        &session,
        lists,
        notice,
        String::new(),
        ListSort::Title,
    )
    .await
}

/// "My lists" with `notice` and the new list's form as typed.
async fn lists_page(
    state: &AppState,
    session: &Live<PatronIdentity>,
    lists: Arc<dyn PatronLists>,
    notice: Option<Notice>,
    name: String,
    sort: ListSort,
) -> Response {
    let patron = session.identity.id;
    let index = Arc::clone(&state.inner.opac.index);
    let read = tokio::task::spawn_blocking(move || own_lists(&*lists, &*index, patron)).await;
    let Ok(Ok(lines)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let refusal = is_refusal(notice.as_ref());
    let (own, shared): (Vec<_>, Vec<_>) = lines
        .into_iter()
        .partition(|line| line.standing == ListStanding::Owner);
    let row = |line: elzevir_app::opac_lists::OwnListLine| OwnListRow {
        href: page_of(line.id),
        owner: shared_by(t, line.owner_name.as_deref()),
        name: line.name,
        titles: titles(t, line.titles),
    };
    let page = render(&OpacOwnLists {
        t,
        csrf: &session.csrf,
        own: own.into_iter().map(row).collect(),
        shared: shared.into_iter().map(row).collect(),
        name,
        sorts: sort_choices(t, sort),
        notice,
    });
    answered(page, refusal)
}

/// The form of a new list.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct NewList {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    ordem: String,
}

/// `POST /conta/listas`: a new list of the patron's, only they may change (items 15 and
/// 18).
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<NewList>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&posted.csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(sort) = ListSort::from_code(&posted.ordem) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let t = &state.inner.i18n;
    let refusal = match ListName::parse(&posted.nome) {
        Ok(name) => {
            let change = PatronListChange::Create {
                name,
                sort,
                instances: Vec::new(),
            };
            match send(Arc::clone(&lists), &session, change).await {
                Ok(PatronListOutput::Saved(list)) => {
                    return Redirect::to(&format!("{}?aviso=criada", page_of(list)))
                        .into_response();
                }
                Err(PatronListsError::Refused(refusal)) => t.get(refusal.message_key()),
                Ok(PatronListOutput::Deleted(_))
                | Err(PatronListsError::Busy | PatronListsError::Unavailable(_)) => {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
        Err(refusal) => t.get(refusal.message_key()),
    };
    lists_page(
        &state,
        &session,
        lists,
        Some(refused(refusal)),
        posted.nome,
        sort,
    )
    .await
}

/// Query string of a list's page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    ordem: Option<String>,
    #[serde(default)]
    pagina: Option<usize>,
    /// What the last action did: `criada`, `salva`, `removidos` or `adicionados`.
    #[serde(default)]
    aviso: Option<String>,
}

/// A page of a list as read, with what is shown beside its rows and, for its owner while patrons share
/// lists, how many of its links wait.
struct Shown {
    list: OwnListPage,
    beside: BesideRows,
    waiting: Option<usize>,
    /// Whether holds are placed on several of its titles at once.
    holding: bool,
}

/// Page `page` of list `id` as the patron sees it, with what is shown beside its rows; `Ok(None)` when they
/// neither own nor share it or the page is past the last.
async fn read_page(
    state: &AppState,
    lists: Arc<dyn PatronLists>,
    session: &Live<PatronIdentity>,
    id: ListId,
    (sort, page): (Option<ListSort>, usize),
) -> Result<Option<Shown>, Response> {
    let holding = crate::opac_several_holds::offered(state).await;
    let patron = session.identity.id;
    let index = Arc::clone(&state.inner.opac.index);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let worker_state = state.clone();
    let sharing = sharing_address(state).is_some();
    let read = tokio::task::spawn_blocking(move || {
        let shown = own_list(&*lists, &*index, &*catalog, (patron, id), sort, page)?;
        let beside = beside(&worker_state, shown.as_ref().map(|shown| &shown.page));
        let owned = shown
            .as_ref()
            .is_some_and(|shown| shown.standing == ListStanding::Owner);
        let waiting = if sharing && owned {
            Some(lists.waiting_links(patron, id, Timestamp::now())?)
        } else {
            None
        };
        Ok::<_, elzevir_app::opac_lists::OpacListError>((shown, beside, waiting))
    })
    .await;
    let Ok(Ok((shown, beside, waiting))) = read else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    Ok(shown
        .filter(|shown| page == 1 || !shown.page.rows.is_empty())
        .map(|list| Shown {
            list,
            beside,
            waiting,
            holding,
        }))
}

/// `GET /conta/listas/{id}`: one page of a list the patron owns or shares, in its sort or
/// theirs (items 17 and 18); 404 for anyone else.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // An unknown sort shows the list's own.
    let sort = params.ordem.as_deref().and_then(ListSort::from_code);
    let page = params.pagina.unwrap_or(1).max(1);
    let shown = match read_page(&state, lists, &session, ListId(id), (sort, page)).await {
        Ok(Some(shown)) => shown,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let notice = match params.aviso.as_deref() {
        Some("criada") => Some(ok(t.get("opac-own-list-created"))),
        Some("salva") => Some(ok(t.get("opac-own-list-saved"))),
        Some("removidos") => Some(ok(t.get("opac-own-list-removed"))),
        Some("adicionados") => Some(ok(t.get("opac-own-list-added"))),
        Some("aceita") => Some(ok(t.get("opac-own-list-accepted"))),
        Some("convites_cancelados") => Some(ok(t.get("opac-own-list-links-cancelled"))),
        Some("pessoa_removida") => Some(ok(t.get("opac-own-list-sharee-removed"))),
        Some("passada") => Some(ok(t.get("opac-own-list-passed"))),
        _ => None,
    };
    list_page(&state, &session, &shown, (notice, None), None)
}

/// The page of `shown` with `notice` and the link just made, and the owner's name as typed
/// when a form came back.
fn list_page(
    state: &AppState,
    session: &Live<PatronIdentity>,
    Shown {
        list: shown,
        beside,
        waiting,
        holding,
    }: &Shown,
    (notice, link): (Option<Notice>, Option<String>),
    typed: Option<String>,
) -> Response {
    let t = &state.inner.i18n;
    let sharing = waiting.map(|waiting| OwnListSharing {
        link,
        waiting: (waiting > 0).then(|| {
            t.get_numbers(
                "opac-own-list-links-waiting",
                &[("count", u64::try_from(waiting).unwrap_or(u64::MAX))],
            )
        }),
        sharees: shared_with(state, &shown.sharees),
    });
    let leave = sharing_address(state).is_some() && shown.standing == ListStanding::Sharee;
    let href = page_of(shown.page.id);
    let (previous, next) = page_links(&href, &shown.page);
    let rows: Vec<_> = shown
        .page
        .rows
        .iter()
        .map(|row| ResultLine {
            picking: *holding,
            ..result_line(row, beside)
        })
        .collect();
    let changes_entries = may(shown.standing, shown.who_may_change, ListAct::ChangeEntries);
    let removable = if changes_entries {
        rows.iter()
            .map(|row| RemovableTitle {
                instance: row.instance,
                title: row.title.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };
    let forms = may(shown.standing, shown.who_may_change, ListAct::Manage).then(|| OwnListForms {
        name: typed.unwrap_or_else(|| shown.page.name.clone()),
        sorts: sort_choices(t, shown.page.own_sort),
        sharees_change: shown.who_may_change.sharees_change(),
    });
    let refusal = is_refusal(notice.as_ref());
    let page = render(&OpacOwnList {
        picked: PickedTitles {
            saving: false,
            holding: *holding,
        },
        t,
        csrf: &session.csrf,
        notice,
        name: shown.page.name.clone(),
        owner: shared_by(t, shown.owner_name.as_deref()),
        count: titles(t, shown.page.total),
        sorts: sort_choices(t, shown.page.sort),
        rows,
        previous,
        next,
        forms,
        removable,
        href,
        sharing,
        leave,
    });
    answered(page, refusal)
}

/// The people a list is shared with, as its owner sees them (item 24).
fn shared_with(state: &AppState, sharees: &[ListSharee]) -> Vec<SharedWith> {
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    sharees
        .iter()
        .map(|sharee| {
            let name = sharee
                .name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| t.get("opac-own-list-sharee-unnamed"));
            let day = crate::patrons::shown(t, sharee.accepted_at.to_zoned(zone.clone()).date());
            SharedWith {
                patron: sharee.patron.0,
                since: t.get_with("opac-own-list-sharee-since", "date", &day),
                passing: t.get_with("opac-own-list-pass-warning", "name", &name),
                name,
            }
        })
        .collect()
}

/// What a posted form of a list's page asks, once read.
enum Asked {
    /// Name, sort and who may change, each sent only when it changed.
    Details {
        name: String,
        sort: ListSort,
        who: WhoMayChange,
    },
    /// Take these Instances out.
    Remove(Vec<InstanceId>),
    /// A new invitation link (item 22).
    Invite,
    /// The links waiting stop working (item 22).
    CancelInvitations,
    /// The list is no longer shared with this patron (item 24).
    RemoveSharee(PatronId),
    /// The patron stops sharing the list (item 24).
    Leave,
    /// The list passes to this sharee (item 25).
    Transfer(PatronId),
}

impl Asked {
    /// Whether it belongs to sharing, which answers 404 while the library keeps it off
    /// (item 21).
    fn shares(&self) -> bool {
        !matches!(self, Self::Details { .. } | Self::Remove(_))
    }

    /// The notice after it is done, in the page's query.
    fn notice(&self) -> &'static str {
        match self {
            Self::Remove(_) => "removidos",
            Self::CancelInvitations => "convites_cancelados",
            Self::RemoveSharee(_) => "pessoa_removida",
            Self::Transfer(_) => "passada",
            Self::Details { .. } | Self::Invite | Self::Leave => "salva",
        }
    }
}

/// Reads the posted pairs; `None` for a form no page sends.
fn asked(pairs: &[(String, String)]) -> Option<Asked> {
    let value = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    match value("acao")? {
        "dados" => Some(Asked::Details {
            name: value("nome")?.to_owned(),
            sort: ListSort::from_code(value("ordem")?)?,
            who: match value("quem")? {
                "dono" => WhoMayChange::OnlyOwner,
                "todos" => WhoMayChange::OwnerAndSharees,
                _ => return None,
            },
        }),
        "remover" => pairs
            .iter()
            .filter(|(name, _)| name == "registro")
            .map(|(_, value)| value.parse().ok().map(InstanceId))
            .collect::<Option<Vec<_>>>()
            .map(Asked::Remove),
        "compartilhar" => Some(Asked::Invite),
        "cancelar_convites" => Some(Asked::CancelInvitations),
        "remover_pessoa" => Some(Asked::RemoveSharee(PatronId(
            value("leitor")?.parse().ok()?,
        ))),
        "passar" => Some(Asked::Transfer(PatronId(value("leitor")?.parse().ok()?))),
        "sair" => Some(Asked::Leave),
        _ => None,
    }
}

/// The changes `asked` makes to the list on `shown`, or why its name cannot be taken.
fn planned(shown: &OwnListPage, asked: Asked) -> Result<Vec<PatronListChange>, PatronListRefusal> {
    let list = shown.page.id;
    let mut changes = Vec::new();
    match asked {
        Asked::Details { name, sort, who } => {
            if name.trim() != shown.page.name {
                let name = ListName::parse(&name).map_err(PatronListRefusal::Invalid)?;
                changes.push(PatronListChange::Rename { list, name });
            }
            if sort != shown.page.own_sort {
                changes.push(PatronListChange::SetSort { list, sort });
            }
            if who != shown.who_may_change {
                changes.push(PatronListChange::SetWhoMayChange { list, who });
            }
        }
        Asked::Remove(instances) => {
            if !instances.is_empty() {
                changes.push(PatronListChange::Remove { list, instances });
            }
        }
        // `share` makes the key of a link and answers with it.
        Asked::Invite => {}
        Asked::CancelInvitations => changes.push(PatronListChange::CancelInvitations { list }),
        Asked::RemoveSharee(sharee) => {
            changes.push(PatronListChange::RemoveSharee { list, sharee });
        }
        Asked::Leave => changes.push(PatronListChange::Leave { list }),
        Asked::Transfer(to) => changes.push(PatronListChange::Transfer { list, to }),
    }
    Ok(changes)
}

/// `POST /conta/listas/{id}`: the owner's changes, taking titles out (item 18) and, while
/// the library lets patrons share lists, sharing (items 22 to 25); 404 for a list the
/// patron neither owns nor shares, 403 for a change only its owner makes.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let csrf = pairs
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(asked) = asked(&pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if asked.shares() && sharing_address(&state).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if matches!(asked, Asked::Invite) {
        return share(&state, &session, lists, ListId(id)).await;
    }
    let notice = asked.notice();
    let (typed, leaving, passing) = match &asked {
        Asked::Details { name, .. } => (Some(name.clone()), false, false),
        Asked::Leave => (None, true, false),
        Asked::Transfer(_) => (None, false, true),
        _ => (None, false, false),
    };
    let shown = match read_page(&state, Arc::clone(&lists), &session, ListId(id), (None, 1)).await {
        Ok(Some(shown)) => shown,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let refusal = match planned(&shown.list, asked) {
        Ok(changes) => match apply(&lists, &session, changes).await {
            Ok(refusal) => refusal,
            Err(response) => return *response,
        },
        Err(refusal) => Some(refusal),
    };
    let Some(refusal) = refusal else {
        if leaving {
            let query = serde_urlencoded::to_string([("saiu", shown.list.page.name.as_str())])
                .unwrap_or_default();
            return Redirect::to(&format!("{LISTS}?{query}")).into_response();
        }
        return Redirect::to(&format!("{}?aviso={notice}", page_of(ListId(id)))).into_response();
    };
    let t = &state.inner.i18n;
    let key = match refusal {
        PatronListRefusal::Invalid(ListRefusal::NameTaken) if passing => {
            "opac-own-list-pass-name-taken"
        }
        PatronListRefusal::Invalid(ListRefusal::TooManyLists) if passing => {
            "opac-own-list-pass-too-many"
        }
        _ => refusal.message_key(),
    };
    let shown = match read_page(&state, lists, &session, ListId(id), (None, 1)).await {
        Ok(Some(shown)) => shown,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    list_page(
        &state,
        &session,
        &shown,
        (Some(refused(t.get(key))), None),
        typed,
    )
}

/// Sends `changes` in turn until one is refused; the refusal the page shows, or the answer
/// that ends the request: 404 as for an unknown list, 403 for an owner's change.
async fn apply(
    lists: &Arc<dyn PatronLists>,
    session: &Live<PatronIdentity>,
    changes: Vec<PatronListChange>,
) -> Result<Option<PatronListRefusal>, Box<Response>> {
    for change in changes {
        match send(Arc::clone(lists), session, change).await {
            Ok(_) => {}
            Err(PatronListsError::Refused(
                PatronListRefusal::Unknown(_)
                | PatronListRefusal::UnknownInstance(_)
                | PatronListRefusal::LinkGone
                | PatronListRefusal::OwnList(_)
                | PatronListRefusal::AlreadyShared(_),
            )) => return Err(Box::new(StatusCode::NOT_FOUND.into_response())),
            Err(PatronListsError::Refused(PatronListRefusal::OwnerOnly(_))) => {
                return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
            }
            Err(PatronListsError::Refused(
                shown @ (PatronListRefusal::Invalid(_)
                | PatronListRefusal::NotSharee(_)
                | PatronListRefusal::OwnerStays(_)),
            )) => return Ok(Some(shown)),
            Err(PatronListsError::Busy | PatronListsError::Unavailable(_)) => {
                return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
            }
        }
    }
    Ok(None)
}

/// The OPAC's address the invitation links point to, when patrons share their lists and the
/// server knows it (item 21).
pub(crate) fn sharing_address(state: &AppState) -> Option<&str> {
    let chosen = state.inner.i18n.portal().list_sharing;
    let address = state.inner.config.list_sharing.as_deref();
    address.filter(|_| chosen)
}

/// The owner makes an invitation link to list `id` and sees it once on the list's page,
/// since the server keeps only its key's hash (item 22).
async fn share(
    state: &AppState,
    session: &Live<PatronIdentity>,
    lists: Arc<dyn PatronLists>,
    id: ListId,
) -> Response {
    let (Some(address), Ok(key)) = (sharing_address(state), random_token()) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let change = PatronListChange::Invite {
        list: id,
        key_hash: key_hash(&key),
    };
    let t = &state.inner.i18n;
    let shown = match send(Arc::clone(&lists), session, change).await {
        Ok(_) => (
            Some(ok(t.get("opac-own-list-link-made"))),
            Some(format!("{address}/conta/listas/convite?chave={key}")),
        ),
        Err(PatronListsError::Refused(invalid @ PatronListRefusal::Invalid(_))) => {
            (Some(refused(t.get(invalid.message_key()))), None)
        }
        Err(PatronListsError::Refused(PatronListRefusal::OwnerOnly(_))) => {
            return StatusCode::FORBIDDEN.into_response();
        }
        Err(PatronListsError::Refused(_)) => return StatusCode::NOT_FOUND.into_response(),
        Err(PatronListsError::Busy | PatronListsError::Unavailable(_)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    match read_page(state, lists, session, id, (None, 1)).await {
        Ok(Some(page)) => list_page(state, session, &page, shown, None),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(response) => response,
    }
}

/// The token of a delete form.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Token {
    #[serde(default)]
    csrf: String,
}

/// `POST /conta/listas/{id}/apagar`: the owner deletes the list; its records stay
/// (item 18).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(token): Form<Token>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&token.csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = session.identity.id;
    let reading = Arc::clone(&lists);
    let name =
        match tokio::task::spawn_blocking(move || reading.patron_list(patron, ListId(id))).await {
            Ok(Ok(Some(list))) => list.name,
            Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
            Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };
    match send(
        lists,
        &session,
        PatronListChange::Delete { list: ListId(id) },
    )
    .await
    {
        Ok(PatronListOutput::Deleted(_)) => {
            let query =
                serde_urlencoded::to_string([("apagada", name.as_str())]).unwrap_or_default();
            Redirect::to(&format!("{LISTS}?{query}")).into_response()
        }
        Err(PatronListsError::Refused(PatronListRefusal::OwnerOnly(_))) => {
            StatusCode::FORBIDDEN.into_response()
        }
        Err(PatronListsError::Refused(_)) => StatusCode::NOT_FOUND.into_response(),
        Ok(PatronListOutput::Saved(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
