// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/pecas`: the pieces of a kit, counted at the desk, the list of them for
//! who catalogs, and the kits with a piece missing (docs/specs/circulation/kits.md). Nothing
//! here names a patron.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CatalogRefusal, PropertyEdit, PropertyStatements};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::item_status::ItemAtTheDesk;
use elzevir_app::kit_pieces::{
    CountPieces, CountPiecesRefusal, IncompleteKit, ItemPieces, KITS_PER_PAGE, KitCommand, KitItem,
    KitRefusal, KitsAsked,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::pieces::{
    CountRefusal, CountedPiece, MissingPiece, PIECES_PROPERTY, Piece, PiecesRefusal, parts_with,
    read_pieces,
};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    DeskOption, I18n, IncompleteKitRow, KitItemRow, KitView, Notice, PieceRow, StaffKitPieces,
    url_encode,
};
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{now, ok, refusal_notices, refused};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/pecas";

/// Most barcodes read in one count.
const MAX_READ: usize = 1_000;
/// Most pages asked for; a list is far shorter.
const MAX_PAGE: usize = 100_000;

/// The address of the pieces of the Item with this barcode.
pub(crate) fn address(barcode: &str) -> String {
    format!("{PATH}?codigo={}", url_encode(barcode))
}

/// Whether the operator opens the page: who works at the desk counts, and who catalogs writes
/// the list (items 3 and 5).
pub(crate) fn sees_pieces(state: &AppState, session: &ActiveSession) -> bool {
    allowed(session) && state.item_statuses.is_some() && state.loans.is_some()
}

fn allowed(session: &ActiveSession) -> bool {
    let identity = &session.identity;
    identity.can(Permission::OperateDesk) || identity.can(Permission::Cataloguing)
}

/// The session, or the answer to give.
fn open(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !allowed(&session) {
        return Err(Box::new(crate::refusal::lacking(&session, allowed)));
    }
    Ok(session)
}

/// What the address asks for.
#[derive(Default, Deserialize)]
pub(crate) struct Params {
    #[serde(default)]
    codigo: String,
    #[serde(default)]
    biblioteca: String,
    #[serde(default)]
    pagina: String,
}

/// What a refused form had typed, to show again.
enum Typed {
    Nothing,
    /// How many of each piece were here, and which Items.
    Count(Vec<String>, Vec<i64>),
    /// The list of pieces.
    List(String),
}

fn missing_text(t: &I18n, piece: &MissingPiece) -> String {
    let count = u64::from(piece.missing);
    t.get_numbers_and_texts(
        "pieces-missing-since",
        &[("count", count)],
        &[("date", &shown(t, piece.since))],
    )
}

fn piece_row(t: &I18n, piece: Piece, missing: &[MissingPiece], typed: Option<&String>) -> PieceRow {
    let missed = missing.iter().find(|missed| missed.name == piece.name);
    let here = piece.count - missed.map_or(0, |missed| missed.missing.min(piece.count));
    PieceRow {
        here: typed.map_or_else(|| here.to_string(), Clone::clone),
        missing: missed.map_or_else(String::new, |missed| missing_text(t, missed)),
        label: t.get_with("pieces-here-label", "piece", &piece.name),
        name: piece.name,
        count: piece.count,
    }
}

/// An Item of the kit; `here` are those a refused count said were.
fn item_row(t: &I18n, item: &KitItem, here: Option<&[i64]>) -> KitItemRow {
    KitItemRow {
        item: item.item.0,
        barcode: (item.barcode.clone()).unwrap_or_else(|| t.get("pull-no-barcode")),
        title: item.title.clone(),
        here: here.map_or(item.missing_since.is_none(), |here| {
            here.contains(&item.item.0)
        }),
        missing: item.missing_since.map_or_else(String::new, |since| {
            t.get_with("kit-item-missing-since", "date", &shown(t, since))
        }),
        label: t.get_with("kit-item-here-label", "item", &item.told()),
        take_out: t.get_with("kit-item-take-out-label", "item", &item.told()),
    }
}

fn kit_view(
    (state, session): (&AppState, &ActiveSession),
    (item, kit): (ItemAtTheDesk, &ItemPieces),
    typed: Typed,
) -> KitView {
    let t = &state.inner.i18n;
    let (pieces, missing) = (kit.pieces(), kit.missing());
    let (counted, here, listed) = match typed {
        Typed::Nothing => (Vec::new(), None, None),
        Typed::Count(counted, here) => (counted, Some(here), None),
        Typed::List(list) => (Vec::new(), None, Some(list)),
    };
    let writes = session.identity.can(Permission::Cataloguing);
    let list_open = !kit.is_kit() || listed.is_some();
    let as_text = || {
        let lines = pieces
            .iter()
            .map(|one| format!("{} {}", one.count, one.name));
        lines.collect::<Vec<_>>().join("\n")
    };
    KitView {
        status_url: crate::item_status::marks_items(state, session).then(|| {
            format!(
                "/equipe/circulacao/exemplar?codigo={}",
                url_encode(&item.barcode)
            )
        }),
        list: writes.then(|| listed.unwrap_or_else(as_text)),
        list_open,
        counts: session.identity.can(Permission::OperateDesk),
        version: kit.row_version,
        pieces: pieces
            .into_iter()
            .enumerate()
            .map(|(row, piece)| piece_row(t, piece, &missing, counted.get(row)))
            .collect(),
        items: (kit.items.iter())
            .map(|one| item_row(t, one, here.as_deref()))
            .collect(),
        within: (kit.within.as_ref()).map(|kit| (kit.name.clone(), address(&kit.name))),
        barcode: item.barcode,
        title: item.title,
        holding: item.holding_name,
    }
}

/// The Item with this barcode and its pieces.
async fn read(
    state: &AppState,
    barcode: &str,
) -> Result<Option<(ItemAtTheDesk, ItemPieces)>, Response> {
    let Some(statuses) = state.item_statuses.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let wanted = barcode.to_owned();
    let read = tokio::task::spawn_blocking(move || {
        let Some(item) = statuses.item_at_the_desk(&wanted)? else {
            return Ok(None);
        };
        let kit = statuses.item_pieces(item.item)?;
        Ok::<_, CirculationDeskError>(kit.map(|kit| (item, kit)))
    })
    .await;
    match read {
        Ok(Ok(found)) => Ok(found),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The page of the Item with `barcode`.
async fn kit_page(
    state: &AppState,
    session: &ActiveSession,
    barcode: &str,
    (mut notices, typed): (Vec<Notice>, Typed),
) -> Response {
    let found = match read(state, barcode).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let unknown = found.is_none();
    if unknown {
        notices = vec![refused(t.get_with(
            "item-status-not-found",
            "barcode",
            barcode,
        ))];
    }
    let refusal = notices.iter().any(|notice| notice.refused);
    let kit = found.map(|(item, kit)| kit_view((state, session), (item, &kit), typed));
    let mut page = StaffKitPieces {
        t,
        csrf: &session.csrf,
        notices,
        kit,
        branches: Vec::new(),
        total: String::new(),
        rows: Vec::new(),
        previous_url: None,
        next_url: None,
    };
    let status = if unknown {
        // The list of what is missing goes on being there, under the refusal.
        if let Err(response) = list_into(state, &mut page, &Params::default()).await {
            return response;
        }
        StatusCode::NOT_FOUND
    } else if refusal {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let mut response = render(&page);
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

fn kit_row(t: &I18n, kit: &IncompleteKit) -> IncompleteKitRow {
    let missing = |piece: &MissingPiece| {
        let what = format!("{} {}", piece.missing, piece.name);
        let since = shown(t, piece.since);
        t.get_texts("pieces-row-missing", &[("piece", &what), ("date", &since)])
    };
    IncompleteKitRow {
        title: kit.title.clone(),
        url: kit.barcode.as_deref().map(address),
        barcode: (kit.barcode.clone()).unwrap_or_else(|| t.get("pull-no-barcode")),
        branch: kit.branch.clone(),
        missing: (kit.missing.iter().map(missing))
            .chain(kit.items.iter().filter_map(|item| {
                let since = shown(t, item.missing_since?);
                let what = item.told();
                Some(t.get_texts("pieces-row-missing", &[("piece", &what), ("date", &since)]))
            }))
            .collect(),
    }
}

/// The address of `number` of the list, of the same branch.
fn list_address(branch: Option<BranchId>, number: usize) -> String {
    let branch = branch.map_or_else(String::new, |branch| branch.0.to_string());
    format!("{PATH}?biblioteca={branch}&pagina={number}")
}

/// Puts the kits with a piece missing on `page` (item 11).
async fn list_into(
    state: &AppState,
    page: &mut StaffKitPieces<'_>,
    params: &Params,
) -> Result<(), Response> {
    let Ok(branch) = crate::holds_to_pull::branch(Some(&params.biblioteca)) else {
        return Err((StatusCode::BAD_REQUEST, "bad filter").into_response());
    };
    let Some(statuses) = state.item_statuses.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let number = params.pagina.trim().parse().unwrap_or(1).clamp(1, MAX_PAGE);
    let asked = KitsAsked {
        branch,
        page: number,
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().map_err(|_| ())?;
        Ok::<_, ()>((codes, statuses.incomplete_kits(asked).map_err(|_| ())?))
    })
    .await;
    let Ok(Ok((codes, list))) = read else {
        return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
    };
    let total = usize::try_from(list.total).unwrap_or(usize::MAX);
    let pages = total.div_ceil(KITS_PER_PAGE).max(1);
    if number > pages {
        return Err(Redirect::to(&list_address(branch, pages)).into_response());
    }
    let t = page.t;
    page.total = t.get_numbers("pieces-incomplete-total", &[("count", list.total)]);
    page.rows = list.kits.iter().map(|kit| kit_row(t, kit)).collect();
    page.previous_url = (number > 1).then(|| list_address(branch, number - 1));
    page.next_url = (number < pages).then(|| list_address(branch, number + 1));
    page.branches = codes
        .branches
        .into_iter()
        .map(|one| DeskOption {
            id: one.id.0,
            selected: Some(one.id) == branch,
            name: one.name,
        })
        .collect();
    Ok(())
}

/// `GET /equipe/circulacao/pecas`.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let barcode = params.codigo.trim();
    if !barcode.is_empty() {
        let notices = match after_post::take(&state, &headers, &session, &address(barcode)) {
            Some(Kept::Notices(notices)) => notices,
            _ => Vec::new(),
        };
        return kit_page(&state, &session, barcode, (notices, Typed::Nothing)).await;
    }
    let mut page = StaffKitPieces {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        notices: Vec::new(),
        kit: None,
        branches: Vec::new(),
        total: String::new(),
        rows: Vec::new(),
        previous_url: None,
        next_url: None,
    };
    match list_into(&state, &mut page, &params).await {
        Ok(()) => render(&page),
        Err(response) => response,
    }
}

/// The page of the kit opened again, saying what was done.
async fn done(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    barcode: &str,
    notices: Vec<Notice>,
) -> Response {
    let address = address(barcode);
    let to = (address.as_str(), address.as_str());
    match after_post::see_other(state, (headers, session), to, Kept::Notices(notices)) {
        Ok(response) => response,
        Err(Kept::Notices(notices)) => {
            kit_page(state, session, barcode, (notices, Typed::Nothing)).await
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The count as posted: a name, how many there are and how many are here, for each piece.
struct Posted {
    csrf: String,
    barcode: String,
    all_here: bool,
    names: Vec<String>,
    counts: Vec<String>,
    here: Vec<String>,
    /// The Items of the kit, as they were read.
    items: Vec<i64>,
    /// Those that are here.
    items_here: Vec<i64>,
    /// The barcodes read one by one.
    read: Vec<String>,
}

impl Posted {
    fn of(fields: Vec<(String, String)>) -> Self {
        let mut posted = Self {
            csrf: String::new(),
            barcode: String::new(),
            all_here: false,
            names: Vec::new(),
            counts: Vec::new(),
            here: Vec::new(),
            items: Vec::new(),
            items_here: Vec::new(),
            read: Vec::new(),
        };
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "codigo" => value.trim().clone_into(&mut posted.barcode),
                "tudo" => posted.all_here = true,
                "nome" => posted.names.push(value),
                "tem" => posted.counts.push(value),
                "exemplar" => posted.items.extend(value.parse::<i64>()),
                "presente" => posted.items_here.extend(value.parse::<i64>()),
                "lidos" => {
                    let codes = value.lines().map(str::trim).filter(|code| !code.is_empty());
                    posted.read = codes.take(MAX_READ).map(str::to_owned).collect();
                }
                "aqui" => posted.here.push(value.trim().to_owned()),
                _ => {}
            }
        }
        posted
    }

    /// The pieces counted; the name of the first whose number is not one.
    fn counted(&self) -> Result<Vec<CountedPiece>, String> {
        self.names
            .iter()
            .zip(&self.counts)
            .zip(&self.here)
            .map(|((name, count), here)| {
                let wrong = |_| name.clone();
                let count = count.parse().map_err(wrong)?;
                let here = if self.all_here {
                    count
                } else {
                    here.parse().map_err(wrong)?
                };
                let name = name.clone();
                Ok(CountedPiece {
                    piece: Piece { name, count },
                    here,
                })
            })
            .collect()
    }
}

/// What a count refused says.
fn count_refused(t: &I18n, refusal: &CirculationRefusal) -> Vec<Notice> {
    let CirculationRefusal::Pieces(CountPiecesRefusal::Count(CountRefusal::MoreThanThereAre {
        name,
        here,
        count,
    })) = refusal
    else {
        return refusal_notices(t, refusal);
    };
    vec![refused(t.get_numbers_and_texts(
        "pieces-error-more",
        &[("here", u64::from(*here)), ("count", u64::from(*count))],
        &[("piece", name)],
    ))]
}

/// `POST /equipe/circulacao/pecas`: how many of each piece are here (item 6).
pub(crate) async fn count(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let mut posted = Posted::of(fields);
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let counts = |session: &ActiveSession| session.identity.can(Permission::OperateDesk);
    if !counts(&session) {
        return crate::refusal::lacking(&session, counts);
    }
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = &state.inner.i18n;
    let (item, kit) = match read(&state, &posted.barcode).await {
        Ok(Some((item, kit))) => (item.item, kit),
        Ok(None) => {
            let nothing = (Vec::new(), Typed::Nothing);
            return kit_page(&state, &session, &posted.barcode, nothing).await;
        }
        Err(response) => return response,
    };
    let counted = match posted.counted() {
        Ok(counted) => counted,
        Err(piece) => {
            let notices = vec![refused(t.get_with("pieces-error-number", "piece", &piece))];
            let again = (notices, Typed::Count(posted.here, posted.items_here));
            return kit_page(&state, &session, &posted.barcode, again).await;
        }
    };
    let (read_here, strangers) = told_apart(&kit, &posted.read);
    posted.items_here.extend(read_here);
    let asked = CountPieces {
        item,
        counted,
        items: (posted.items.iter())
            .map(|one| {
                (
                    ItemId(*one),
                    posted.all_here || posted.items_here.contains(one),
                )
            })
            .collect(),
        at: now(&state),
    };
    let missing = asked.missing();
    let command = CirculationCommand::CountPieces(asked);
    let actor = session.identity.id;
    let sent = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let (notices, typed) = match sent {
        Ok(Ok(_)) => {
            let mut said = vec![ok(t.get_numbers("pieces-counted", &[("count", missing)]))];
            said.extend((!strangers.is_empty()).then(|| {
                let codes = strangers.join(", ");
                refused(t.get_with("kit-count-strangers", "barcodes", &codes))
            }));
            return done(&state, (&headers, &session), &posted.barcode, said).await;
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            // The numbers typed are of the list that was read: a new one starts again.
            let changed = CountPiecesRefusal::Count(CountRefusal::Stale);
            let typed = if matches!(&refusal, CirculationRefusal::Pieces(why) if *why == changed) {
                Typed::Nothing
            } else {
                Typed::Count(posted.here, posted.items_here)
            };
            (count_refused(t, &refusal), typed)
        }
        Ok(Err(CirculationDeskError::Busy)) => (
            vec![refused(t.get("circulation-busy"))],
            Typed::Count(posted.here, posted.items_here),
        ),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    kit_page(&state, &session, &posted.barcode, (notices, typed)).await
}

/// The Items of the kit among the barcodes `read`, and the barcodes that are of none of them:
/// told, and left where they are (item 18).
fn told_apart(kit: &ItemPieces, read: &[String]) -> (Vec<i64>, Vec<String>) {
    let mut here = Vec::new();
    let mut strangers = Vec::new();
    for code in read {
        let found = (kit.items.iter()).find(|one| one.barcode.as_ref() == Some(code));
        match found {
            Some(one) => here.push(one.item.0),
            None => strangers.push(code.clone()),
        }
    }
    (here, strangers)
}

/// What puts an Item in the kit, or takes it out.
#[derive(Deserialize)]
pub(crate) struct ItemForm {
    csrf: String,
    codigo: String,
    #[serde(default)]
    entra: String,
    sai: Option<i64>,
}

/// `POST /equipe/circulacao/pecas/exemplares`: an Item goes into the kit, or leaves it (items
/// 14 to 16).
pub(crate) async fn change_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ItemForm>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let writes = |session: &ActiveSession| session.identity.can(Permission::Cataloguing);
    if !writes(&session) {
        return crate::refusal::lacking(&session, writes);
    }
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let barcode = form.codigo.trim().to_owned();
    let nothing = || (Vec::new(), Typed::Nothing);
    let kit = match read(&state, &barcode).await {
        Ok(Some((item, _))) => item.item,
        Ok(None) => return kit_page(&state, &session, &barcode, nothing()).await,
        Err(response) => return response,
    };
    let (command, said) = if let Some(item) = form.sai {
        let item = ItemId(item);
        (KitCommand::TakeOut { kit, item }, "kit-item-out")
    } else {
        let (barcode, at) = (form.entra, now(&state));
        (KitCommand::Put { kit, barcode, at }, "kit-item-in")
    };
    let t = &state.inner.i18n;
    let command = CirculationCommand::Kit(command);
    let actor = session.identity.id;
    let sent = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let notice = match sent {
        Ok(Ok(_)) => {
            return done(
                &state,
                (&headers, &session),
                &barcode,
                vec![ok(t.get(said))],
            )
            .await;
        }
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Kit(
            KitRefusal::AlreadyInKit(kit),
        )))) => t.get_with("kit-error-already-in-kit", "kit", &kit),
        Ok(Err(CirculationDeskError::Refused(refusal))) => t.get(refusal.message_key()),
        Ok(Err(CirculationDeskError::Busy)) => t.get("circulation-busy"),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    kit_page(
        &state,
        &session,
        &barcode,
        (vec![refused(notice)], Typed::Nothing),
    )
    .await
}

/// The list of pieces as posted.
#[derive(Deserialize)]
pub(crate) struct ListForm {
    csrf: String,
    codigo: String,
    versao: i64,
    #[serde(default)]
    lista: String,
}

/// Why the list was not written, by the line that is wrong.
fn list_refused(t: &I18n, refusal: &PiecesRefusal) -> Notice {
    let line = |key: &str, line: usize| {
        t.get_numbers(key, &[("line", u64::try_from(line).unwrap_or(u64::MAX))])
    };
    refused(match refusal {
        PiecesRefusal::TooMany => t.get("pieces-error-too-many"),
        PiecesRefusal::LongName(at) => line("pieces-error-long-name", *at),
        PiecesRefusal::BadCount(at) => line("pieces-error-count", *at),
        PiecesRefusal::NoName(at) => line("pieces-error-no-name", *at),
        PiecesRefusal::Repeated(name) => t.get_with("pieces-error-repeated", "piece", name),
    })
}

/// `POST /equipe/circulacao/pecas/lista`: the pieces of the Item, written as a description of
/// it (item 3).
pub(crate) async fn write_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ListForm>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let writes = |session: &ActiveSession| session.identity.can(Permission::Cataloguing);
    if !writes(&session) {
        return crate::refusal::lacking(&session, writes);
    }
    let barcode = form.codigo.trim().to_owned();
    let t = &state.inner.i18n;
    let (item, kit) = match read(&state, &barcode).await {
        Ok(Some((item, kit))) => (item.item, kit),
        Ok(None) => {
            return kit_page(&state, &session, &barcode, (Vec::new(), Typed::Nothing)).await;
        }
        Err(response) => return response,
    };
    let pieces = match read_pieces(&form.lista) {
        Ok(pieces) => pieces,
        Err(refusal) => {
            let again = (vec![list_refused(t, &refusal)], Typed::List(form.lista));
            return kit_page(&state, &session, &barcode, again).await;
        }
    };
    let edit = Edit::Statements(Box::new(PropertyEdit {
        subject: EntityRef {
            entity: EntityKind::Item,
            id: item.0,
        },
        row_version: form.versao,
        changes: vec![PropertyStatements {
            property: PIECES_PROPERTY.to_owned(),
            statements: parts_with(&kit.statements, &pieces),
        }],
    }));
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let sent = tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await;
    let why = match sent {
        Ok(Ok(_)) => {
            let said = vec![ok(t.get("pieces-list-saved"))];
            return done(&state, (&headers, &session), &barcode, said).await;
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::Stale { .. }))) => "pieces-error-list-stale",
        Ok(Err(EditFailed::Refused(CatalogRefusal::ItemRows(_)))) => {
            "item-status-error-other-branch"
        }
        Ok(Err(EditFailed::Refused(_))) => "item-status-error-unknown",
        Ok(Err(EditFailed::Busy)) => "circulation-busy",
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let again = (vec![refused(t.get(why))], Typed::List(form.lista));
    kit_page(&state, &session, &barcode, again).await
}
