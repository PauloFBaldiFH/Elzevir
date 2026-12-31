// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging a Hub, a Work or an Instance into another of the same level from its block, after
//! the two are shown side by side (docs/specs/catalog/record-merge.md, section 8).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use elzevir_app::block_deletion::{Emptied, EmptiedAbove, Neighbor};
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::instance_move;
use elzevir_app::item_move;
use elzevir_app::listing::FamilyHead;
use elzevir_app::record_merge::{
    Decision, Hindrance, HubMerge, InstanceMerge, MergePreview, MergeRefusal, Merged, Moves, Read,
    Side, WorkConflict, WorkMerge,
};
use elzevir_app::staff::Permission;
use elzevir_app::undo::InstancePart;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    BlockDeletedDialog, EmptiedAnswer, EmptiedQuestion, I18n, MergedSide, MoveChoice,
    RecordMergeDialog,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::block_deletion::{count, counts, kind_name, number_text, page_of, question};
use crate::editing::CSRF_HEADER;
use crate::item_move::{Destination, MAX_QUERY_CHARS};
use crate::move_search::{self, MAX_CHOICES};
use crate::record_comparing::{Names, rows};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The most places of the hold queue the dialog says; it counts the rest.
const QUEUE_SHOWN: usize = 12;

/// The merge as the dialog sends it. The block of the address goes into `into`.
#[derive(Debug, Deserialize)]
#[serde(bound = "Part: DeserializeOwned")]
struct MergeBody<Part> {
    into: i64,
    /// The versions the dialog read.
    from_version: i64,
    into_version: i64,
    #[serde(default = "Vec::new")]
    decisions: Vec<Decision<Part>>,
    #[serde(default)]
    emptied: Option<EmptiedAbove>,
}

/// The only choice of two Hubs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum HubPart {
    Title,
}

/// The addresses of the merge of each kind of block.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/matriz/{id}/fundir",
            get(hub_dialog).post(merge_hubs),
        )
        .route(
            "/equipe/acervo/obra/{id}/fundir",
            get(work_dialog).post(merge_works),
        )
        .route(
            "/equipe/acervo/instancia/{id}/fundir",
            get(instance_dialog).post(merge_instances),
        )
}

const fn block(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

/// Where `absorbed` is merged from.
pub(crate) fn endpoint(absorbed: EntityRef) -> String {
    let kind = match absorbed.entity {
        EntityKind::Hub => "matriz",
        EntityKind::Work => "obra",
        EntityKind::Instance | EntityKind::Item => "instancia",
    };
    format!("/equipe/acervo/{kind}/{}/fundir", absorbed.id)
}

/// What names `block` in the field, as the canvas writes it.
pub(crate) fn named(block: EntityRef) -> String {
    format!("bf:{}/{}", block.entity.bibframe().class_name(), block.id)
}

type Asked = (State<AppState>, HeaderMap, Path<i64>, Query<Destination>);

async fn hub_dialog(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    to: Query<Destination>,
) -> Response {
    dialog((state, headers, id, to), EntityKind::Hub).await
}

async fn work_dialog(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    to: Query<Destination>,
) -> Response {
    dialog((state, headers, id, to), EntityKind::Work).await
}

async fn instance_dialog(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    to: Query<Destination>,
) -> Response {
    dialog((state, headers, id, to), EntityKind::Instance).await
}

/// `GET …/fundir?para=…` (items 27 to 31).
async fn dialog((State(state), headers, Path(id), Query(to)): Asked, kind: EntityKind) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !session.identity.can(Permission::MergeRecords) {
        return crate::refusal::lacks(&[Permission::MergeRecords]);
    }
    let query: String = to.para.trim().chars().take(MAX_QUERY_CHARS).collect();
    show(&state, block(kind, id), query, &[], None).await
}

async fn merge_hubs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MergeBody<HubPart>>,
) -> Response {
    let answers = answers(&body.decisions, |HubPart::Title| "title".to_owned());
    let merge = HubMerge {
        kept: Read {
            id: HubId(body.into),
            version: body.into_version,
        },
        absorbed: Read {
            id: HubId(id),
            version: body.from_version,
        },
        title: body.decisions.first().map(|decision| decision.side),
    };
    let pair = [body.into, id].map(|id| block(EntityKind::Hub, id));
    merge_pair(&state, &headers, pair, Edit::MergeHubs(merge), &answers).await
}

async fn merge_works(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MergeBody<WorkConflict>>,
) -> Response {
    let answers = answers(&body.decisions, name);
    let merge = WorkMerge {
        kept: Read {
            id: WorkId(body.into),
            version: body.into_version,
        },
        absorbed: Read {
            id: WorkId(id),
            version: body.from_version,
        },
        decisions: body.decisions,
        emptied: body.emptied,
    };
    let pair = [body.into, id].map(|id| block(EntityKind::Work, id));
    merge_pair(&state, &headers, pair, Edit::MergeWorks(merge), &answers).await
}

async fn merge_instances(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MergeBody<InstancePart>>,
) -> Response {
    let answers = answers(&body.decisions, name);
    let merge = InstanceMerge {
        kept: Read {
            id: InstanceId(body.into),
            version: body.into_version,
        },
        absorbed: Read {
            id: InstanceId(id),
            version: body.from_version,
        },
        decisions: body.decisions,
        emptied: body.emptied,
    };
    let pair = [body.into, id].map(|id| block(EntityKind::Instance, id));
    merge_pair(
        &state,
        &headers,
        pair,
        Edit::MergeInstances(merge),
        &answers,
    )
    .await
}

fn name(part: impl serde::Serialize) -> String {
    crate::record_comparing::parts(&[part]).concat()
}

/// The answers given, by the name of the part, for the dialog that is drawn again.
fn answers<Part: Copy>(
    decisions: &[Decision<Part>],
    name: impl Fn(Part) -> String,
) -> Vec<(String, Side)> {
    decisions
        .iter()
        .map(|decision| (name(decision.part), decision.side))
        .collect()
}

/// `POST …/fundir`: the merge. What the dialog shows next comes back as HTML, with the
/// status of a refusal when nothing was merged (item 32).
async fn merge_pair(
    state: &AppState,
    headers: &HeaderMap,
    [kept, absorbed]: [EntityRef; 2],
    edit: Edit,
    answers: &[(String, Side)],
) -> Response {
    let session = match authorize(state, headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let actor = session.identity.id;
    let outcome = tokio::task::spawn_blocking(move || {
        let outcome = editor.apply(actor, edit);
        // Where the record that stayed is; without it the answer only has no link.
        let page = outcome.is_ok().then(|| {
            let kept = Neighbor {
                block: kept,
                title: String::new(),
            };
            page_of(&*catalog, &kept).ok().flatten()
        });
        (outcome, page.flatten())
    })
    .await;
    let t = &state.inner.i18n;
    match outcome {
        Ok((Ok(CatalogOutput::Merged(merged)), page)) => {
            let answer = render(&done(t, &merged, page));
            crate::undoing::offering(answer, Some(merged.entry))
        }
        Ok((Err(EditFailed::Refused(refusal)), _)) => {
            let status = match refusal {
                CatalogRefusal::Stale { .. } => StatusCode::CONFLICT,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            let notice = refusal_text(t, &refusal);
            let mut again = show(state, absorbed, named(kept), answers, Some(notice)).await;
            if again.status() == StatusCode::OK {
                *again.status_mut() = status;
            }
            again
        }
        Ok((Ok(_), _)) => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
        Ok((Err(_), _)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The session that may merge, with the page's token.
fn authorize(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, StatusCode> {
    let Some(session) = current_session(state, headers) else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !session.identity.can(Permission::MergeRecords) || !tokens_match(&session.csrf, token) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(session)
}

/// Why nothing was merged.
pub(crate) fn refusal_text(t: &I18n, refusal: &CatalogRefusal) -> String {
    let CatalogRefusal::Merge(refusal) = refusal else {
        return t.get(match refusal {
            CatalogRefusal::Stale { .. } => "merge-record-stale",
            _ => "merge-record-gone",
        });
    };
    match refusal {
        MergeRefusal::Same => t.get("merge-record-itself"),
        MergeRefusal::Undecided(_)
        | MergeRefusal::UndecidedWork(_)
        | MergeRefusal::UndecidedHub => t.get("merge-record-undecided"),
        MergeRefusal::TooMuch => t.get("merge-record-too-much"),
        MergeRefusal::TooManyApart { limit } => t.get_numbers(
            "record-duplicates-too-many",
            &[("limit", u64::try_from(*limit).unwrap_or(u64::MAX))],
        ),
        MergeRefusal::Related => t.get("merge-record-related"),
        MergeRefusal::BothDeposited => t.get("merge-record-both-deposited"),
        MergeRefusal::OfPartner => t.get("merge-record-of-partner"),
        MergeRefusal::Emptied(_) => t.get("merge-record-emptied"),
        MergeRefusal::EmptiedKept(by) => {
            t.get_with("merge-record-emptied-kept", "title", &by.title)
        }
    }
}

/// What the dialog reads: the one that goes, the preview when the other is chosen, or what
/// the search found.
struct Found {
    title: String,
    to: Option<EntityRef>,
    preview: Option<MergePreview>,
    choices: Vec<MoveChoice>,
}

/// The dialog of `absorbed`, with what `query` names, the `answers` already given and
/// `notice` above it.
async fn show(
    state: &AppState,
    absorbed: EntityRef,
    query: String,
    answers: &[(String, Side)],
    notice: Option<String>,
) -> Response {
    let (shared, text) = (state.clone(), query.clone());
    let found = tokio::task::spawn_blocking(move || read(&shared, absorbed, &text)).await;
    let Ok(Ok(found)) = found else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let Some(found) = found else {
        let mut gone = render(&BlockDeletedDialog {
            t,
            heading: t.get("merge-record-gone"),
            lines: Vec::new(),
            link: None,
        });
        *gone.status_mut() = StatusCode::NOT_FOUND;
        return gone;
    };
    render(&view(t, absorbed, found, query, answers, notice))
}

fn read(
    state: &AppState,
    absorbed: EntityRef,
    query: &str,
) -> Result<Option<Found>, CatalogReadError> {
    let catalog = &*state.inner.opac.catalog;
    let title = crate::bin_pages::title_of(catalog, absorbed)?;
    if title.is_empty() {
        return Ok(None);
    }
    let to = if query.is_empty() {
        None
    } else {
        chosen(state, absorbed.entity, query)?
    };
    let preview = match to {
        Some(kept) if kept != absorbed => catalog.merge_preview(kept, absorbed)?,
        _ => None,
    };
    let choices = if to.is_none() && !query.is_empty() {
        choices(state, absorbed, query)?
    } else {
        Vec::new()
    };
    Ok(Some(Found {
        title,
        to,
        preview,
        choices,
    }))
}

/// The block of the level `kind` that `query` names exactly: by its number, or by an ISBN,
/// a barcode or an accession number.
pub(crate) fn chosen(
    state: &AppState,
    kind: EntityKind,
    query: &str,
) -> Result<Option<EntityRef>, CatalogReadError> {
    let catalog = &*state.inner.opac.catalog;
    let listing = &*state.inner.staff_ports.listing;
    if kind == EntityKind::Instance {
        let found = item_move::destination(listing, query)?;
        return Ok(found.map(|id| block(kind, id.0)));
    }
    if let Some(number) = query.strip_prefix("bf:Hub/") {
        let id = number.parse().ok().filter(|_| kind == EntityKind::Hub);
        return Ok(id.map(|id| block(kind, id)));
    }
    let Some(work) = instance_move::destination(listing, catalog, query)? else {
        return Ok(None);
    };
    if kind == EntityKind::Work {
        return Ok(Some(block(kind, work.0)));
    }
    hub_of(state, work)
}

pub(crate) fn hub_of(
    state: &AppState,
    work: WorkId,
) -> Result<Option<EntityRef>, CatalogReadError> {
    let found = state.inner.opac.catalog.move_work(work)?;
    Ok(found.and_then(|work| match work.family {
        FamilyHead::Hub(hub) => Some(block(EntityKind::Hub, hub.0)),
        FamilyHead::Work(_) => None,
    }))
}

/// Up to [`MAX_CHOICES`] blocks of the level of `absorbed` that the search finds, each once,
/// in the order of their best Instance.
pub(crate) fn choices(
    state: &AppState,
    absorbed: EntityRef,
    query: &str,
) -> Result<Vec<MoveChoice>, CatalogReadError> {
    let index = &*state.inner.opac.index;
    let catalog = &*state.inner.opac.catalog;
    let t = &state.inner.i18n;
    if absorbed.entity == EntityKind::Instance {
        return crate::item_move::choices(index, t, query, Some(InstanceId(absorbed.id)));
    }
    let mut found: Vec<EntityRef> = Vec::new();
    for hit in move_search::hits(index, query)? {
        let named = if absorbed.entity == EntityKind::Work {
            Some(block(EntityKind::Work, hit.work.0))
        } else {
            hub_of(state, hit.work)?
        };
        let Some(named) = named else { continue };
        if named != absorbed && !found.contains(&named) {
            found.push(named);
        }
        if found.len() == MAX_CHOICES {
            break;
        }
    }
    found
        .into_iter()
        .map(|block| {
            Ok(MoveChoice {
                value: named(block),
                title: crate::bin_pages::title_of(catalog, block)?,
                detail: match block.entity {
                    EntityKind::Work => catalog
                        .move_work(WorkId(block.id))?
                        .and_then(|work| work.agent),
                    _ => None,
                },
                number: number_text(t, block),
            })
        })
        .collect()
}

fn view<'a>(
    t: &'a I18n,
    absorbed: EntityRef,
    found: Found,
    query: String,
    answers: &[(String, Side)],
    notice: Option<String>,
) -> RecordMergeDialog<'a> {
    let problem = match (&found.preview, found.to) {
        (None, Some(to)) if to == absorbed => Some(t.get("merge-record-itself")),
        (None, Some(_)) => Some(t.get("merge-record-not-found")),
        (None, None) if !query.is_empty() && found.choices.is_empty() => {
            Some(t.get("merge-record-not-found"))
        }
        (Some(_) | None, _) => None,
    };
    let side = |block: EntityRef, title: &str, version| MergedSide {
        id: block.id,
        title: title.to_owned(),
        number: number_text(t, block),
        version,
    };
    let kind = kind_name(absorbed.entity);
    let mut dialog = RecordMergeDialog {
        t,
        endpoint: endpoint(absorbed),
        heading: t.get(&format!("merge-record-title-{kind}")),
        find_label: t.get(&format!("merge-record-find-{kind}")),
        absorbed: side(absorbed, &found.title, 0),
        kept: None,
        swap: None,
        query,
        notice: notice.or(problem),
        choices: found.choices,
        rows: Vec::new(),
        answers: Vec::new(),
        moves: Vec::new(),
        queue: None,
        hindrances: Vec::new(),
        question: None,
    };
    let (Some(preview), Some(kept)) = (found.preview, found.to) else {
        return dialog;
    };
    let (kept_version, absorbed_version) = preview.pair.versions();
    let (kept_title, _) = preview.pair.titles();
    dialog.absorbed.version = absorbed_version;
    dialog.kept = Some(side(kept, kept_title, kept_version));
    dialog.swap = Some((endpoint(kept), named(absorbed)));
    let names = Names {
        t,
        titles: &preview.names,
    };
    dialog.rows = rows(&names, &preview.pair);
    dialog.answers = answers
        .iter()
        .map(|(part, side)| (part.clone(), *side == Side::Absorbed))
        .collect();
    dialog.moves = moves(t, &preview.moves);
    dialog.queue = queue(t, &preview.queue);
    dialog.hindrances = preview
        .hindrances
        .iter()
        .map(|hindrance| {
            t.get(match hindrance {
                Hindrance::Related => "merge-record-related",
                Hindrance::BothDeposited => "merge-record-both-deposited",
                Hindrance::OfPartner => "merge-record-of-partner",
                Hindrance::TooMuch => "merge-record-too-much",
            })
        })
        .collect();
    dialog.question = if preview.chooses_hub() {
        hub_question(t, &preview.emptied)
    } else {
        question(t, &preview.emptied)
    };
    dialog
}

/// What moves, one line for each kind that has some.
pub(crate) fn moves(t: &I18n, moves: &Moves) -> Vec<String> {
    let mut lines = counts(t, |kind| match kind {
        EntityKind::Hub => 0,
        EntityKind::Work => moves.works,
        EntityKind::Instance => moves.instances,
        EntityKind::Item => moves.items,
    });
    lines.extend(
        [
            ("merge-record-holds", moves.holds),
            ("merge-record-subscriptions", moves.subscriptions),
            ("merge-record-order-lines", moves.order_lines),
            ("merge-record-suggestions", moves.suggestions),
            ("merge-record-lists", moves.lists),
            ("merge-record-covers", moves.covers),
            ("merge-record-deposits", moves.deposits),
            ("merge-record-named", moves.named),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(key, n)| t.get_numbers(key, &[("count", count(n))])),
    );
    lines
}

/// The order of the hold queue, by whose each place is: "1 stays, 2 goes". Never who waits.
fn queue(t: &I18n, queue: &[Side]) -> Option<String> {
    if queue.is_empty() {
        return None;
    }
    let places: Vec<String> = queue
        .iter()
        .take(QUEUE_SHOWN)
        .zip(1_u64..)
        .map(|(side, place)| {
            let key = match side {
                Side::Kept => "merge-record-queue-kept",
                Side::Absorbed => "merge-record-queue-absorbed",
            };
            t.get_numbers(key, &[("place", place)])
        })
        .collect();
    let mut text = t.get_with("merge-record-queue", "places", &places.join(", "));
    if queue.len() > QUEUE_SHOWN {
        let more = count(queue.len().saturating_sub(QUEUE_SHOWN));
        text.push(' ');
        text.push_str(&t.get_numbers("merge-record-queue-more", &[("count", more)]));
    }
    Some(text)
}

/// The question about the Hub that is not chosen, when it has no other Work (item 22).
fn hub_question(t: &I18n, emptied: &[Emptied]) -> Option<EmptiedQuestion> {
    let legend = match emptied {
        [] => return None,
        [hub] => t.get_with("merge-record-hub-left", "title", &hub.title),
        _ => t.get("merge-record-hubs-left"),
    };
    let kept = emptied.iter().find_map(|hub| hub.kept_by.as_ref());
    Some(EmptiedQuestion {
        legend,
        answers: vec![
            EmptiedAnswer {
                value: "Stay",
                label: t.get("delete-block-hub-stays"),
                disabled: false,
            },
            EmptiedAnswer {
                value: "Hub",
                label: t.get("delete-block-hub-goes"),
                disabled: emptied.iter().all(|hub| hub.kept_by.is_some()),
            },
        ],
        why: kept.map(|by| t.get_with("delete-block-hub-kept", "title", &by.title)),
    })
}

/// What the dialog says after the merge.
fn done<'a>(t: &'a I18n, merged: &Merged, page: Option<String>) -> BlockDeletedDialog<'a> {
    let mut lines = vec![t.get_texts(
        "merge-record-done-into",
        &[
            ("absorbed", &number_text(t, merged.absorbed)),
            ("kept", &number_text(t, merged.kept)),
        ],
    )];
    let mut moved = counts(t, |kind| {
        merged
            .moved
            .iter()
            .filter(|moved| moved.entity == kind)
            .count()
    });
    if merged.holds > 0 {
        moved.push(t.get_numbers("merge-record-holds", &[("count", count(merged.holds))]));
    }
    if !moved.is_empty() {
        lines.push(t.get_with("merge-record-done-moved", "what", &moved.join(", ")));
    }
    for gone in &merged.emptied {
        lines.push(t.get_with("merge-record-done-emptied", "block", &number_text(t, *gone)));
    }
    BlockDeletedDialog {
        t,
        heading: t.get("merge-record-done"),
        lines,
        link: page.map(|page| (page, t.get("merge-record-open-kept"))),
    }
}
