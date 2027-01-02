// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Bin" screen: the deletions, one of them, and restoring from it
//! (docs/specs/catalog/record-bin.md, items 35 to 40), or deleting it for good (item 45).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::bin_listing::{
    BinBlock, BinCounts, BinDeletion, BinLine, BinPage, BinQuery, BinRow, DELETIONS_PER_PAGE,
};
use elzevir_app::block_deletion::Neighbor;
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogReader, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::record_bin::{
    MissingLink, MissingPlace, Needed, PurgeDeletion, PurgeRefusal, Restore, RestoreDeletion,
    RestoreRefusal, Restored, RestoredItems, Unfit,
};
use elzevir_app::staff::Permission;
use elzevir_domain::bin_period::BinPeriod;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    BinBack, BinBlockView, BinDeletionPage, BinListPage, BinNeededView, BinPeriodView,
    BinPurgePage, BinPurgedPage, BinRestoredPage, BinRowView, I18n, url_encode,
};
use serde::Deserialize;

use crate::block_deletion::{count, counts, kind_name, number_text, page_of};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

pub(crate) const PATH: &str = "/equipe/acervo/lixeira";

/// The address of the list and of one deletion.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(list))
        .route(
            crate::bin_past::PATH,
            get(crate::bin_past::confirm).post(crate::bin_past::purge),
        )
        .route(
            "/equipe/acervo/lixeira/descricao/{block}",
            get(crate::bin_described::show).post(crate::bin_described::restore),
        )
        .route("/equipe/acervo/lixeira/{deletion}", get(show).post(restore))
        .route(
            "/equipe/acervo/lixeira/{deletion}/para-sempre",
            get(confirm_purge).post(purge),
        )
}

/// Whether `session` may restore anything, or delete it for good, and so sees the bin (item
/// 35).
pub(crate) fn opens_bin(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::DeleteRecords)
        || session.identity.can(Permission::DeleteItems)
        || session.identity.can(Permission::PurgeBin)
}

/// Whether `session` may delete for good what is in the bin (item 44).
pub(crate) fn purges(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::PurgeBin)
}

/// The session that sees the bin, or the answer to who does not.
pub(crate) fn admitted(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if opens_bin(state, &session) {
        Ok(session)
    } else {
        Err(Box::new(crate::refusal::lacks(&[
            Permission::DeleteRecords,
            Permission::DeleteItems,
        ])))
    }
}

/// What the list is asked for.
#[derive(Debug, Default, Deserialize)]
struct ListQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    de: String,
    #[serde(default)]
    ate: String,
    #[serde(default)]
    pagina: Option<usize>,
}

impl ListQuery {
    /// A date that cannot be read is no limit, and its field comes back empty.
    fn read(&self) -> BinQuery {
        BinQuery {
            text: self.q.trim().chars().take(200).collect(),
            from: self.de.trim().parse().ok(),
            to: self.ate.trim().parse().ok(),
            page: self.pagina.unwrap_or(1).max(1),
        }
    }
}

/// `GET /equipe/acervo/lixeira?q=&de=&ate=&pagina=` (item 35).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let query = query.read();
    let asked = query.clone();
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(found)) = tokio::task::spawn_blocking(move || catalog.deletions(&asked)).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let period = period(&state, &session).await;
    render(&list_page(&state.inner.i18n, &query, &found, period))
}

/// How long the bin keeps what the list shows, and what is past it (item 50).
async fn period(state: &AppState, session: &ActiveSession) -> Option<BinPeriodView> {
    let t = &state.inner.i18n;
    let settings = crate::bin_period::in_force(state).await?;
    let period = settings.bin_period_in_force();
    let past = crate::bin_period::past(state, period)
        .await
        .filter(|past| past.count > 0 || past.batches > 0);
    Some(BinPeriodView {
        kept: t.get_with(
            if settings.bin_auto_purge && period != BinPeriod::ForEver {
                "bin-period-kept-then-purged"
            } else {
                "bin-period-kept"
            },
            "value",
            &crate::bin_period::period_text(t, period),
        ),
        purge: (past.is_some() && purges(state, session)).then_some(crate::bin_past::PATH),
        batch_list: crate::record_batches_done::list_for(state, session),
        batches: past
            .filter(|past| past.batches > 0)
            .map(|past| t.get_numbers("bin-period-batches", &[("count", count(past.batches))])),
        past: past.filter(|past| past.count > 0).map(|past| {
            (
                past.href(),
                t.get_numbers("bin-period-past", &[("count", count(past.count))]),
            )
        }),
        change: crate::catalog_settings::offered(state, session).then_some(crate::bin_period::PAGE),
    })
}

fn list_page<'a>(
    t: &'a I18n,
    query: &'a BinQuery,
    found: &BinPage,
    period: Option<BinPeriodView>,
) -> BinListPage<'a> {
    let date = |date: Option<jiff::civil::Date>| date.map(|date| date.to_string());
    let (from, to) = (
        date(query.from).unwrap_or_default(),
        date(query.to).unwrap_or_default(),
    );
    let page = |page: usize| {
        format!(
            "{PATH}?q={}&de={from}&ate={to}&pagina={page}",
            url_encode(&query.text)
        )
    };
    BinListPage {
        t,
        query: &query.text,
        total: t.get_numbers("bin-total", &[("count", count(found.total))]),
        rows: found.rows.iter().map(|line| row(t, line)).collect(),
        previous: (found.page > 1).then(|| page(found.page - 1)),
        next: (found.page.saturating_mul(DELETIONS_PER_PAGE) < found.total)
            .then(|| page(found.page + 1)),
        from,
        to,
        period,
    }
}

fn row(t: &I18n, row: &BinRow) -> BinRowView {
    let others = row.counts.of(row.kind).saturating_sub(1);
    BinRowView {
        href: match row.line {
            BinLine::Deletion(deletion) => format!("{PATH}/{deletion}"),
            BinLine::DescriptionOnly(block) => crate::bin_described::href(block),
        },
        described: matches!(row.line, BinLine::DescriptionOnly(_)),
        title: row.title.clone(),
        others: (others > 0).then(|| t.get_numbers("bin-others", &[("count", count(others))])),
        counts: what_is_left(t, &row.counts),
        when: crate::patrons::logged_text(t, &row.at),
        who: who(t, row.by.as_deref()),
    }
}

pub(crate) fn what_is_left(t: &I18n, left: &BinCounts) -> String {
    counts(t, |kind| left.of(kind)).join(", ")
}

pub(crate) fn who(t: &I18n, by: Option<&str>) -> String {
    by.map_or_else(|| t.get("bin-unknown-who"), str::to_owned)
}

async fn read(state: &AppState, deletion: i64) -> Result<Option<BinDeletion>, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.deletion(deletion)).await {
        Ok(Ok(found)) => Ok(found),
        _ => Err((StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()),
    }
}

/// `GET /equipe/acervo/lixeira/{deletion}` (item 38).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(deletion): Path<i64>,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let t = &state.inner.i18n;
    match read(&state, deletion).await {
        Ok(Some(found)) => render(&deletion_page(t, &session, &found, None)),
        Ok(None) => nothing_left(t),
        Err(failed) => failed,
    }
}

/// Nothing of the deletion is in the bin (item 40).
pub(crate) fn nothing_left(t: &I18n) -> Response {
    let mut answer = render(&BinRestoredPage {
        t,
        title: t.get("bin-deletion-title"),
        rest: None,
        back: Vec::new(),
        items: None,
        unfit: Vec::new(),
    });
    *answer.status_mut() = StatusCode::NOT_FOUND;
    answer
}

fn deletion_page<'a>(
    t: &'a I18n,
    session: &'a ActiveSession,
    found: &BinDeletion,
    refused: Option<String>,
) -> BinDeletionPage<'a> {
    let left = found.counts();
    let needed = left.permission();
    BinDeletionPage {
        t,
        csrf: &session.csrf,
        endpoint: format!("{PATH}/{}", found.deletion),
        about: t.get_texts(
            "bin-deletion-about",
            &[
                ("when", &crate::patrons::logged_text(t, &found.at)),
                ("who", &who(t, found.by.as_deref())),
            ],
        ),
        counts: what_is_left(t, &left),
        refused,
        purge: session
            .identity
            .can(Permission::PurgeBin)
            .then(|| format!("{PATH}/{}/para-sempre", found.deletion)),
        withheld: withheld(t, session, needed),
        blocks: blocks(t, session, found),
    }
}

/// The permission `session` lacks to restore, in a sentence.
pub(crate) fn withheld(t: &I18n, session: &ActiveSession, needed: Permission) -> Option<String> {
    (!session.identity.can(needed)).then(|| {
        t.get_with(
            "bin-no-permission",
            "permission",
            &t.get(&format!("staff-permission-{}", needed.as_str())),
        )
    })
}

/// The call number and the branch of an Item.
pub(crate) fn detail(block: &BinBlock) -> String {
    [&block.call_number, &block.branch]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The blocks as the family they were, each with what may be restored from it.
fn blocks(t: &I18n, session: &ActiveSession, found: &BinDeletion) -> Vec<BinBlockView> {
    let here: HashSet<EntityRef> = found.blocks.iter().map(|block| block.entity).collect();
    let records = session.identity.can(Permission::DeleteRecords);
    let items = session.identity.can(Permission::DeleteItems);
    found
        .family()
        .into_iter()
        .map(|(depth, block)| {
            let entity = block.entity;
            let of_record = block.parent.filter(|parent| here.contains(parent));
            let there = found
                .records
                .iter()
                .any(|record| Some(record.0) == block.parent.map(|parent| parent.id));
            let alone = match entity.entity {
                EntityKind::Item => items && there,
                EntityKind::Hub | EntityKind::Work | EntityKind::Instance => records,
            };
            let title = known_as(t, block, of_record.is_some());
            BinBlockView {
                depth: depth.min(3),
                number: number_text(t, entity),
                detail: detail(block),
                key: alone.then(|| key(entity)),
                with: of_record
                    .filter(|_| entity.entity == EntityKind::Item && records)
                    .map(|record| (format!("bin-{}", key(record)), entity.id)),
                label: t.get_with("bin-restore-label", "title", &title),
                title,
            }
        })
        .collect()
}

/// The title of a block; an Item is known by its code, with its record when that is not
/// shown above it.
pub(crate) fn known_as(t: &I18n, block: &BinBlock, under_record: bool) -> String {
    if block.entity.entity != EntityKind::Item {
        return block.title.clone();
    }
    let code = block
        .code
        .clone()
        .unwrap_or_else(|| block.entity.id.to_string());
    if under_record {
        t.get_with("bin-item", "item", &code)
    } else {
        t.get_texts(
            "delete-block-item",
            &[("item", &code), ("title", &block.title)],
        )
    }
}

/// How the form names a block: `instance.12`.
pub(crate) fn key(entity: EntityRef) -> String {
    format!("{}.{}", kind_name(entity.entity), entity.id)
}

pub(crate) fn parse_key(text: &str) -> Option<EntityRef> {
    let (kind, id) = text.split_once('.')?;
    let entity = [
        EntityKind::Hub,
        EntityKind::Work,
        EntityKind::Instance,
        EntityKind::Item,
    ]
    .into_iter()
    .find(|entity| kind_name(*entity) == kind)?;
    Some(EntityRef {
        entity,
        id: id.parse().ok()?,
    })
}

/// What a form of the page asks to restore.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct RestoreForm {
    pub(crate) csrf: String,
    /// `None` for the whole deletion.
    pub(crate) block: Option<EntityRef>,
    pub(crate) items: Vec<ItemId>,
}

/// Reads the pairs of a form; `None` when it does not say what to restore.
pub(crate) fn restore_form(pairs: Vec<(String, String)>) -> Option<RestoreForm> {
    let mut form = RestoreForm::default();
    let mut said = false;
    for (name, value) in pairs {
        match name.as_str() {
            "csrf" => form.csrf = value,
            "what" => {
                form.block = if value == "all" {
                    None
                } else {
                    Some(parse_key(&value)?)
                };
                said = true;
            }
            "item" => form.items.push(ItemId(value.parse().ok()?)),
            // Other fields are not this page's; they change nothing.
            _ => {}
        }
    }
    said.then_some(form)
}

/// `POST /equipe/acervo/lixeira/{deletion}`: `catalog.restore_deletion`, or
/// `catalog.restore` for one block of it.
async fn restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(deletion): Path<i64>,
    body: Bytes,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let Some(form) = serde_urlencoded::from_bytes(&body)
        .ok()
        .and_then(restore_form)
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let found = match read(&state, deletion).await {
        Ok(Some(found)) => found,
        Ok(None) => return nothing_left(t),
        Err(failed) => return failed,
    };
    let (edit, needed) = match form.block {
        None => {
            let restore = RestoreDeletion {
                deletion,
                records: found.counts().records(),
            };
            (Edit::RestoreDeletion(restore), restore.permission())
        }
        Some(entity) => {
            let restore = Restore {
                entity,
                items: RestoredItems::These(form.items),
            };
            let needed = restore.permission();
            (Edit::Restore(restore), needed)
        }
    };
    if !session.identity.can(needed) {
        return crate::refusal::lacks(&[needed]);
    }
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(CatalogOutput::Restored(restored))) => {
            let titles = found
                .blocks
                .into_iter()
                .map(|block| (block.entity, block.title))
                .collect();
            answer(&state, titles, Some(deletion), restored).await
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::Restore(refusal)))) => {
            // Someone else may have restored part of it: the page shows what is left now.
            let again = match read(&state, deletion).await {
                Ok(Some(again)) => again,
                Ok(None) => return nothing_left(t),
                Err(failed) => return failed,
            };
            let text = refusal_text(t, &refusal);
            let mut page = render(&deletion_page(t, &session, &again, Some(text)));
            *page.status_mut() = StatusCode::CONFLICT;
            page
        }
        Ok(Ok(_)) => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// How many of what other deletions need the page names, with the total (item 43).
const NEEDED_SHOWN: usize = 20;

/// The deletion a session may delete for good, or the answer to who may not.
async fn to_purge(
    state: &AppState,
    headers: &HeaderMap,
    deletion: i64,
) -> Result<(ActiveSession, BinDeletion), Box<Response>> {
    let session = admitted(state, headers)?;
    if !purges(state, &session) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::PurgeBin])));
    }
    match read(state, deletion).await {
        Ok(Some(found)) => Ok((session, found)),
        Ok(None) => Err(Box::new(nothing_left(&state.inner.i18n))),
        Err(failed) => Err(Box::new(failed)),
    }
}

/// `GET /equipe/acervo/lixeira/{deletion}/para-sempre`: what would go for good (item 45).
async fn confirm_purge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(deletion): Path<i64>,
) -> Response {
    match to_purge(&state, &headers, deletion).await {
        Ok((session, found)) => render(&purge_page(&state.inner.i18n, &session, &found)),
        Err(answer) => *answer,
    }
}

fn purge_page<'a>(
    t: &'a I18n,
    session: &'a ActiveSession,
    found: &BinDeletion,
) -> BinPurgePage<'a> {
    let titled = found.blocks.first();
    BinPurgePage {
        t,
        csrf: &session.csrf,
        endpoint: format!("{PATH}/{}/para-sempre", found.deletion),
        back: format!("{PATH}/{}", found.deletion),
        title: titled
            .map(|block| known_as(t, block, false))
            .unwrap_or_default(),
        counts: what_is_left(t, &found.counts()),
        needed_total: t.get_numbers("bin-purge-needed", &[("count", count(found.needed.len()))]),
        needed: found
            .needed
            .iter()
            .take(NEEDED_SHOWN)
            .map(|needed| needed_view(t, needed))
            .collect(),
        more: (found.needed.len() > NEEDED_SHOWN).then(|| {
            t.get_numbers(
                "bin-purge-needed-more",
                &[("count", count(found.needed.len() - NEEDED_SHOWN))],
            )
        }),
    }
}

/// What needs a block, with the page where it is solved.
fn needed_view(t: &I18n, needed: &Needed) -> BinNeededView {
    BinNeededView {
        text: t.get_texts(
            "bin-purge-needed-by",
            &[
                ("name", &needed.known_as),
                ("by", &number_text(t, needed.by)),
                ("block", &number_text(t, needed.block)),
            ],
        ),
        href: needed.deletion.map_or_else(
            || crate::bin_described::href(needed.by),
            |deletion| format!("{PATH}/{deletion}"),
        ),
    }
}

/// `POST /equipe/acervo/lixeira/{deletion}/para-sempre`: `catalog.purge_deletion`.
async fn purge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(deletion): Path<i64>,
    body: Bytes,
) -> Response {
    let (session, found) = match to_purge(&state, &headers, deletion).await {
        Ok(asked) => asked,
        Err(answer) => return *answer,
    };
    let sent = serde_urlencoded::from_bytes::<Vec<(String, String)>>(&body).unwrap_or_default();
    let token = sent.iter().find(|(name, _)| name == "csrf");
    if !token.is_some_and(|(_, token)| tokens_match(&session.csrf, token)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let edit = Edit::PurgeDeletion(PurgeDeletion { deletion });
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(CatalogOutput::Purged(purged))) => {
            let mut gone = BinCounts::default();
            for block in &purged.blocks {
                gone.add(block.entity);
            }
            render(&BinPurgedPage {
                t,
                counts: what_is_left(t, &gone),
            })
        }
        Ok(Err(EditFailed::Refused(CatalogRefusal::Purge(refusal)))) => {
            match refusal {
                PurgeRefusal::DeletionGone(_) => nothing_left(t),
                // Something was deleted since the page was read: it is shown now.
                PurgeRefusal::Needed(needed) => {
                    let found = BinDeletion { needed, ..found };
                    let mut page = render(&purge_page(t, &session, &found));
                    *page.status_mut() = StatusCode::CONFLICT;
                    page
                }
            }
        }
        Ok(Ok(_)) => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The blocks that came back with their pages, what no longer fits, and what is left of
/// `deletion` (item 40).
pub(crate) async fn answer(
    state: &AppState,
    titles: HashMap<EntityRef, String>,
    deletion: Option<i64>,
    restored: Restored,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let back = back(&*catalog, &titles, &restored)?;
        let left = match deletion {
            Some(deletion) => catalog.deletion(deletion)?.is_some(),
            None => false,
        };
        Ok::<_, CatalogReadError>((back, left, restored))
    });
    let Ok(Ok((back, left, restored))) = read.await else {
        // It is restored: the list says what is left.
        return Redirect::to(PATH).into_response();
    };
    let t = &state.inner.i18n;
    render(&BinRestoredPage {
        t,
        title: t.get("bin-restored-title"),
        rest: deletion
            .filter(|_| left)
            .map(|deletion| format!("{PATH}/{deletion}")),
        back: back
            .into_iter()
            .map(|(block, href)| BinBack {
                number: number_text(t, block.block),
                title: block.title,
                href,
            })
            .collect(),
        items: (!restored.items.is_empty())
            .then(|| t.get_numbers("bin-items-back", &[("count", count(restored.items.len()))])),
        unfit: restored
            .unfit
            .iter()
            .map(|unfit| unfit_text(t, unfit))
            .collect(),
    })
}

type Back = Vec<(Neighbor, Option<String>)>;

/// The Hubs, Works and Instances that came back or got Items back, each with its page.
fn back(
    catalog: &dyn CatalogReader,
    titles: &HashMap<EntityRef, String>,
    restored: &Restored,
) -> Result<Back, CatalogReadError> {
    restored
        .entities()
        .into_iter()
        .filter(|block| block.entity != EntityKind::Item)
        .chain(restored.records.iter().map(|record| EntityRef {
            entity: EntityKind::Instance,
            id: record.0,
        }))
        .map(|block| {
            let title = match titles.get(&block) {
                Some(title) => title.clone(),
                None => title_of(catalog, block)?,
            };
            let block = Neighbor { block, title };
            let page = page_of(catalog, &block)?;
            Ok((block, page))
        })
        .collect()
}

/// The title of a block of another deletion that came along.
pub(crate) fn title_of(
    catalog: &dyn CatalogReader,
    block: EntityRef,
) -> Result<String, CatalogReadError> {
    let found = match block.entity {
        EntityKind::Hub => catalog
            .series_hub(elzevir_domain::catalog::HubId(block.id))?
            .map(|hub| hub.title),
        EntityKind::Work => catalog
            .move_work(elzevir_domain::catalog::WorkId(block.id))?
            .map(|work| work.title),
        EntityKind::Instance | EntityKind::Item => catalog
            .instance(elzevir_domain::catalog::InstanceId(block.id))?
            .map(|view| view.title),
    };
    Ok(found.unwrap_or_default())
}

/// Why nothing was restored (items 16 and 37).
pub(crate) fn refusal_text(t: &I18n, refusal: &RestoreRefusal) -> String {
    match refusal {
        RestoreRefusal::NotInBin(block) => {
            t.get_with("bin-refused-gone", "block", &number_text(t, *block))
        }
        RestoreRefusal::Unreadable(block) => {
            t.get_with("bin-refused-unreadable", "block", &number_text(t, *block))
        }
        RestoreRefusal::NewerImage { entity, .. } => {
            t.get_with("bin-refused-newer", "block", &number_text(t, *entity))
        }
        RestoreRefusal::InstanceMissing(record) => t.get_with(
            "bin-refused-record",
            "block",
            &number_text(
                t,
                EntityRef {
                    entity: EntityKind::Instance,
                    id: record.0,
                },
            ),
        ),
        RestoreRefusal::WorkMissing(work) => t.get_with(
            "bin-refused-work",
            "block",
            &number_text(
                t,
                EntityRef {
                    entity: EntityKind::Work,
                    id: work.0,
                },
            ),
        ),
        RestoreRefusal::PlaceMissing(missing) => missing_text(t, missing),
        RestoreRefusal::Merged { into, .. } => {
            t.get_with("bin-refused-merged", "block", &number_text(t, *into))
        }
        // The page is read again right after, with what the deletion has now.
        RestoreRefusal::DeletionGone(_) | RestoreRefusal::DeletionOfRecords(_) => {
            t.get("bin-refused-changed")
        }
    }
}

/// What an Item cannot do without, and what to do about it.
fn missing_text(t: &I18n, missing: &MissingPlace) -> String {
    let (MissingPlace::Branch(name) | MissingPlace::Policy(name) | MissingPlace::Record(name)) =
        missing;
    t.get_with(&format!("bin-missing-{}", missing.name()), "name", name)
}

/// What no longer fits, in words (item 13).
pub(crate) fn unfit_text(t: &I18n, unfit: &Unfit) -> String {
    let id = |id: i64| id.to_string();
    let numbered = |entity, id| number_text(t, EntityRef { entity, id });
    match unfit {
        Unfit::BarcodeTaken {
            item,
            barcode,
            holder,
        } => t.get_texts(
            "bin-unfit-barcode",
            &[
                ("block", &numbered(EntityKind::Item, item.0)),
                ("barcode", barcode),
                ("holder", &numbered(EntityKind::Item, holder.0)),
            ],
        ),
        Unfit::AuthorityMerged { was, now } => {
            t.get_texts("bin-unfit-merged", &[("was", was), ("now", now)])
        }
        Unfit::AuthorityDeleted(heading) => t.get_with("bin-unfit-authority", "name", heading),
        Unfit::FromDescription(block) => t.get_with(
            match block.entity {
                EntityKind::Item => "bin-unfit-described-item",
                _ => "bin-unfit-described-instance",
            },
            "block",
            &number_text(t, *block),
        ),
        Unfit::HubMissing(hub) => t.get_with("bin-unfit-hub", "number", &id(hub.0)),
        Unfit::RelatedWorkMissing(work) => t.get_with("bin-unfit-work", "number", &id(work.0)),
        Unfit::StatementDropped(property) => {
            t.get_with("bin-unfit-statement", "property", property)
        }
        Unfit::ClassDropped(class) => t.get_with("bin-unfit-class", "class", class),
        Unfit::SublocationMissing { item, name } => t.get_texts(
            "bin-unfit-sublocation",
            &[
                ("block", &numbered(EntityKind::Item, item.0)),
                ("name", name),
            ],
        ),
        Unfit::CollectionMissing { item, name } => t.get_texts(
            "bin-unfit-collection",
            &[
                ("block", &numbered(EntityKind::Item, item.0)),
                ("name", name),
            ],
        ),
        Unfit::ItemKept { label, missing, .. } => t.get_texts(
            "bin-unfit-item",
            &[("item", label), ("why", &missing_text(t, missing))],
        ),
        Unfit::LinkMissing(link) => t.get(match link {
            MissingLink::List => "bin-unfit-list",
            MissingLink::LabelBatch => "bin-unfit-label-batch",
            MissingLink::Course => "bin-unfit-course",
            MissingLink::TemporaryPlace => "bin-unfit-taken",
            MissingLink::Suggestion => "bin-unfit-suggestion",
            MissingLink::Issue => "bin-unfit-issue",
            MissingLink::OrderLine => "bin-unfit-order-line",
            MissingLink::GiftTitle => "bin-unfit-gift-title",
            MissingLink::ExternalNumber => "bin-unfit-external-number",
        }),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{HubId, WorkId};

    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_form_says_the_whole_or_one_block_with_its_items() {
        let whole = restore_form(pairs(&[("csrf", "t"), ("what", "all")])).unwrap();
        assert_eq!(whole.block, None);
        let one = restore_form(pairs(&[
            ("item", "4"),
            ("what", "instance.12"),
            ("item", "5"),
        ]))
        .unwrap();
        assert_eq!(
            one.block,
            Some(EntityRef {
                entity: EntityKind::Instance,
                id: 12
            })
        );
        assert_eq!(one.items, [ItemId(4), ItemId(5)]);
        for bad in [
            vec![("csrf", "t")],
            vec![("what", "instance")],
            vec![("what", "page.3")],
            vec![("what", "work.x")],
            vec![("what", "all"), ("item", "x")],
        ] {
            assert_eq!(restore_form(pairs(&bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn every_refusal_and_everything_that_no_longer_fits_is_in_words() {
        let block = EntityRef {
            entity: EntityKind::Work,
            id: 3,
        };
        let name = || "Fictícia".to_owned();
        let refusals = [
            RestoreRefusal::NotInBin(block),
            RestoreRefusal::Unreadable(block),
            RestoreRefusal::NewerImage {
                entity: block,
                format: 9,
            },
            RestoreRefusal::InstanceMissing(elzevir_domain::catalog::InstanceId(3)),
            RestoreRefusal::WorkMissing(WorkId(3)),
            RestoreRefusal::PlaceMissing(MissingPlace::Branch(name())),
            RestoreRefusal::PlaceMissing(MissingPlace::Policy(name())),
            RestoreRefusal::Merged {
                into: block,
                batch: elzevir_domain::catalog::BatchId(1),
            },
            RestoreRefusal::DeletionGone(1),
            RestoreRefusal::DeletionOfRecords(1),
        ];
        let item = ItemId(5);
        let unfits = [
            Unfit::BarcodeTaken {
                item,
                barcode: name(),
                holder: ItemId(6),
            },
            Unfit::AuthorityMerged {
                was: name(),
                now: name(),
            },
            Unfit::AuthorityDeleted(name()),
            Unfit::FromDescription(block),
            Unfit::FromDescription(EntityRef {
                entity: EntityKind::Item,
                id: 4,
            }),
            Unfit::HubMissing(HubId(1)),
            Unfit::RelatedWorkMissing(WorkId(1)),
            Unfit::StatementDropped(name()),
            Unfit::ClassDropped(name()),
            Unfit::SublocationMissing { item, name: name() },
            Unfit::CollectionMissing { item, name: name() },
            Unfit::ItemKept {
                item,
                label: name(),
                missing: MissingPlace::Record(name()),
            },
            Unfit::LinkMissing(MissingLink::List),
            Unfit::LinkMissing(MissingLink::LabelBatch),
            Unfit::LinkMissing(MissingLink::Course),
            Unfit::LinkMissing(MissingLink::TemporaryPlace),
            Unfit::LinkMissing(MissingLink::Suggestion),
            Unfit::LinkMissing(MissingLink::Issue),
            Unfit::LinkMissing(MissingLink::OrderLine),
            Unfit::LinkMissing(MissingLink::GiftTitle),
            Unfit::LinkMissing(MissingLink::ExternalNumber),
        ];
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let texts = refusals
                .iter()
                .map(|refusal| refusal_text(&t, refusal))
                .chain(unfits.iter().map(|unfit| unfit_text(&t, unfit)));
            for text in texts {
                // A key without its message, or a name left out, shows as such.
                assert!(
                    text.contains(' ') && !text.contains("bin-") && !text.contains("{ $"),
                    "{text}"
                );
            }
        }
    }
}
