// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a Hub, a Work or an Instance from its block, after a preview of what stands in
//! the way and of what goes along (docs/specs/catalog/record-bin.md, section 5).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use elzevir_app::block_deletion::{
    BlockDeletion, BlockVersion, DeletedBlock, DeletionPreview, DeletionRefusal, Emptied,
    EmptiedAbove, KeptFor, MAX_DELETION, Neighbor, Obstacle,
};
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogReader, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::item_deletion::DeleteRefusal;
use elzevir_app::listing::FamilyHead;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    BlockDeletedDialog, BlockDeletionDialog, EmptiedAnswer, EmptiedQuestion, I18n, ObstacleLine,
};
use serde::Deserialize;

use crate::editing::{CSRF_HEADER, family_page};
use crate::instance_move::destination_page;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// How many obstacles the dialog names; it gives the total of the rest.
pub(crate) const MAX_SHOWN: usize = 20;

/// What the dialog sends (item 27).
#[derive(Debug, Deserialize)]
pub(crate) struct DeleteBody {
    read: Vec<BlockVersion>,
    with_items: bool,
    #[serde(default)]
    emptied: Option<EmptiedAbove>,
}

/// The addresses of the deletion of each kind of block.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/matriz/{id}/exclusao",
            get(preview_hub).post(delete_hub),
        )
        .route(
            "/equipe/acervo/obra/{id}/exclusao",
            get(preview_work).post(delete_work),
        )
        .route(
            "/equipe/acervo/instancia/{id}/exclusao",
            get(preview_instance).post(delete_instance),
        )
}

/// The address of the deletion of `block`.
fn endpoint(block: EntityRef) -> String {
    let kind = match block.entity {
        EntityKind::Hub => "matriz",
        EntityKind::Work => "obra",
        EntityKind::Instance | EntityKind::Item => "instancia",
    };
    format!("/equipe/acervo/{kind}/{}/exclusao", block.id)
}

async fn preview_hub(state: State<AppState>, headers: HeaderMap, id: Path<i64>) -> Response {
    dialog(state, headers, block(EntityKind::Hub, id)).await
}

async fn preview_work(state: State<AppState>, headers: HeaderMap, id: Path<i64>) -> Response {
    dialog(state, headers, block(EntityKind::Work, id)).await
}

async fn preview_instance(state: State<AppState>, headers: HeaderMap, id: Path<i64>) -> Response {
    dialog(state, headers, block(EntityKind::Instance, id)).await
}

async fn delete_hub(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    body: Json<DeleteBody>,
) -> Response {
    delete(state, headers, block(EntityKind::Hub, id), body).await
}

async fn delete_work(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    body: Json<DeleteBody>,
) -> Response {
    delete(state, headers, block(EntityKind::Work, id), body).await
}

async fn delete_instance(
    state: State<AppState>,
    headers: HeaderMap,
    id: Path<i64>,
    body: Json<DeleteBody>,
) -> Response {
    delete(state, headers, block(EntityKind::Instance, id), body).await
}

const fn block(entity: EntityKind, Path(id): Path<i64>) -> EntityRef {
    EntityRef { entity, id }
}

/// `GET …/exclusao`: the preview (items 24 to 28).
async fn dialog(State(state): State<AppState>, headers: HeaderMap, block: EntityRef) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !session.identity.can(Permission::DeleteRecords) {
        return crate::refusal::lacks(&[Permission::DeleteRecords]);
    }
    show(&state, &session, block, None).await
}

/// `POST …/exclusao`: `catalog.delete_block`. What the dialog shows next comes back as HTML,
/// with the status of a refusal when nothing was deleted.
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    block: EntityRef,
    Json(body): Json<DeleteBody>,
) -> Response {
    let session = match authorize(&state, &headers, body.with_items) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let deletion = BlockDeletion {
        block,
        read: body.read,
        with_items: body.with_items,
        emptied: body.emptied,
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::DeleteBlock(deletion))).await;
    let t = &state.inner.i18n;
    match outcome {
        Ok(Ok(CatalogOutput::BlockDeleted(deleted))) => render(&done(t, &deleted)),
        Ok(Err(EditFailed::Refused(CatalogRefusal::Deletion(refusal)))) => {
            let (status, notice) = match refusal {
                DeletionRefusal::Gone(_) => return gone(t, block),
                DeletionRefusal::NotABlock => return StatusCode::NOT_FOUND.into_response(),
                DeletionRefusal::Changed(_) => (StatusCode::CONFLICT, "delete-block-changed"),
                DeletionRefusal::Kept(_)
                | DeletionRefusal::EmptiedKept(_)
                | DeletionRefusal::TooMany { .. } => {
                    (StatusCode::UNPROCESSABLE_ENTITY, "delete-block-refused")
                }
            };
            let mut again = show(&state, &session, block, Some(t.get(notice))).await;
            if again.status() == StatusCode::OK {
                *again.status_mut() = status;
            }
            again
        }
        Ok(Ok(_)) => (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The session that may delete, with the page's token: 401 without a session, 403 without the
/// token or a permission (item 29).
pub(crate) fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    with_items: bool,
) -> Result<ActiveSession, StatusCode> {
    let Some(session) = current_session(state, headers) else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let may = session.identity.can(Permission::DeleteRecords)
        && (!with_items || session.identity.can(Permission::DeleteItems));
    if !may || !tokens_match(&session.csrf, token) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(session)
}

/// The preview of `block`, read now, with `notice` above it.
async fn show(
    state: &AppState,
    session: &ActiveSession,
    block: EntityRef,
    notice: Option<String>,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || read(&*catalog, block)).await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let Some((preview, pages)) = read else {
        return gone(t, block);
    };
    let Ok(versions) = serde_json::to_string(&preview.read) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let may_items = session.identity.can(Permission::DeleteItems);
    render(&view(t, &preview, versions, &pages, may_items, notice))
}

/// The preview, and the page of the other block of each obstacle shown.
type Read = (DeletionPreview, Vec<Option<String>>);

fn read(catalog: &dyn CatalogReader, block: EntityRef) -> Result<Option<Read>, CatalogReadError> {
    let Some(preview) = catalog.deletion_preview(block)? else {
        return Ok(None);
    };
    let pages = preview
        .obstacles
        .iter()
        .take(MAX_SHOWN)
        .map(|obstacle| match other_block(&obstacle.why) {
            Some(other) => page_of(catalog, other),
            None => Ok(None),
        })
        .collect::<Result<_, _>>()?;
    Ok(Some((preview, pages)))
}

/// The other block an obstacle names.
pub(crate) const fn other_block(why: &KeptFor) -> Option<&Neighbor> {
    match why {
        KeptFor::HostOrPart(other)
        | KeptFor::Linked(other)
        | KeptFor::Item {
            by: Some(other), ..
        } => Some(other),
        _ => None,
    }
}

/// The listing page that opens the family of `other`.
pub(crate) fn page_of(
    catalog: &dyn CatalogReader,
    other: &Neighbor,
) -> Result<Option<String>, CatalogReadError> {
    let work = match other.block.entity {
        EntityKind::Hub => {
            return Ok(Some(family_page(FamilyHead::Hub(HubId(other.block.id)))));
        }
        EntityKind::Work => Some(WorkId(other.block.id)),
        EntityKind::Instance | EntityKind::Item => catalog
            .instance(InstanceId(other.block.id))?
            .map(|view| view.work),
    };
    let Some(work) = work else { return Ok(None) };
    Ok(catalog.move_work(work)?.as_ref().map(destination_page))
}

pub(crate) fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// The kind as Fluent keys name it.
pub(crate) const fn kind_name(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Hub => "hub",
        EntityKind::Work => "work",
        EntityKind::Instance => "instance",
        EntityKind::Item => "item",
    }
}

/// "Work 12".
pub(crate) fn number_text(t: &I18n, block: EntityRef) -> String {
    t.get_numbers(
        &format!("delete-block-number-{}", kind_name(block.entity)),
        &[("id", u64::try_from(block.id).unwrap_or_default())],
    )
}

/// "3 Instances", for each kind that has some.
pub(crate) fn counts(t: &I18n, of: impl Fn(EntityKind) -> usize) -> Vec<String> {
    [
        EntityKind::Hub,
        EntityKind::Work,
        EntityKind::Instance,
        EntityKind::Item,
    ]
    .into_iter()
    .map(|kind| (kind, of(kind)))
    .filter(|(_, n)| *n > 0)
    .map(|(kind, n)| {
        t.get_numbers(
            &format!("delete-block-count-{}", kind_name(kind)),
            &[("count", count(n))],
        )
    })
    .collect()
}

fn view<'a>(
    t: &'a I18n,
    preview: &DeletionPreview,
    versions: String,
    pages: &[Option<String>],
    may_items: bool,
    notice: Option<String>,
) -> BlockDeletionDialog<'a> {
    let withheld = if preview.size() > MAX_DELETION {
        Some(t.get_numbers(
            "delete-block-too-many",
            &[
                ("count", count(preview.size())),
                ("max", count(MAX_DELETION)),
            ],
        ))
    } else {
        (preview.items > 0 && !may_items).then(|| {
            t.get_with(
                "delete-block-no-items-permission",
                "permission",
                &t.get("staff-permission-delete_items"),
            )
        })
    };
    let total = preview.obstacles.len();
    let also = [
        ("delete-block-holds", preview.holds),
        ("delete-block-lists", preview.lists),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(key, n)| t.get_numbers(key, &[("count", count(n))]))
    .collect();
    BlockDeletionDialog {
        t,
        endpoint: endpoint(preview.block),
        read: versions,
        with_items: preview.items > 0,
        heading: t.get(&format!(
            "delete-block-title-{}",
            kind_name(preview.block.entity)
        )),
        title: preview.title.clone(),
        number: number_text(t, preview.block),
        notice,
        going: counts(t, |kind| preview.count(kind)),
        also,
        withheld,
        obstacles_text: t.get_numbers("delete-block-obstacles", &[("count", count(total))]),
        obstacles: preview
            .obstacles
            .iter()
            .zip(pages)
            .map(|(obstacle, page)| line(t, obstacle, page.as_deref()))
            .collect(),
        more: (total > MAX_SHOWN).then(|| {
            t.get_numbers(
                "delete-block-more",
                &[("count", count(total.saturating_sub(MAX_SHOWN)))],
            )
        }),
        question: question(t, &preview.emptied),
    }
}

/// An obstacle, with the place where it is solved (item 24).
pub(crate) fn line(t: &I18n, obstacle: &Obstacle, page: Option<&str>) -> ObstacleLine {
    let name = obstacle.why.name();
    let (what, reason) = match &obstacle.why {
        KeptFor::Item { label, .. } => (
            t.get_texts(
                "delete-block-item",
                &[("item", label), ("title", &obstacle.title)],
            ),
            format!("item-batches-refusal-{name}"),
        ),
        _ => (
            obstacle.title.clone(),
            match obstacle.block.entity {
                EntityKind::Hub => "delete-block-keep-hub-linked".to_owned(),
                EntityKind::Work => "delete-block-keep-work-linked".to_owned(),
                EntityKind::Instance | EntityKind::Item => format!("item-batches-keep-{name}"),
            },
        ),
    };
    let solve = match &obstacle.why {
        KeptFor::Item { item, reason, .. } => match reason {
            // The arrow of a lent Item: it opens the service, behind its own permission.
            DeleteRefusal::OnLoan => Some((
                format!("/equipe/circulacao/exemplar/{}", item.0),
                "delete-block-open-loan",
            )),
            DeleteRefusal::FillsHold => Some((
                "/equipe/circulacao/aguardando".to_owned(),
                "delete-block-open-waiting",
            )),
            DeleteRefusal::HasHolds | DeleteRefusal::LastItemForHold => Some((
                "/equipe/circulacao/separar".to_owned(),
                "delete-block-open-holds",
            )),
            DeleteRefusal::InTransit => Some((
                "/equipe/circulacao/transferencias".to_owned(),
                "delete-block-open-transfers",
            )),
            DeleteRefusal::Booked => Some((
                "/equipe/circulacao/agendamentos".to_owned(),
                "delete-block-open-bookings",
            )),
            DeleteRefusal::InKit => {
                Some((crate::kit_pieces::PATH.to_owned(), "delete-block-open-kits"))
            }
            DeleteRefusal::Linked | DeleteRefusal::OtherBranch | DeleteRefusal::OfPartner => None,
        },
        KeptFor::Subscription(id) => Some((
            format!("/equipe/periodicos/assinaturas/{id}"),
            "delete-block-open-subscription",
        )),
        KeptFor::Order(id) => Some((
            format!("/equipe/aquisicao/linhas/{id}"),
            "delete-block-open-order",
        )),
        KeptFor::CopyAsked(id) => Some((
            format!("{}/{id}", crate::copies::PATH),
            "delete-block-open-copy",
        )),
        // With the repository off its page is not there (modules.md, item 12).
        KeptFor::Deposit if !t.repository() => None,
        KeptFor::Deposit => Some((
            format!("/equipe/acervo/instancia/{}/deposito", obstacle.block.id),
            "delete-block-open-deposit",
        )),
        KeptFor::HostOrPart(_) | KeptFor::Linked(_) => None,
    };
    let link = solve
        .or_else(|| page.map(|page| (page.to_owned(), "delete-block-open-other")))
        .map(|(href, key)| (href, t.get(key)));
    ObstacleLine {
        what,
        reason: t.get(&reason),
        other: other_block(&obstacle.why)
            .map(|other| other.title.clone())
            .filter(|title| !title.is_empty()),
        link,
    }
}

/// The question about the blocks left empty above, with no answer chosen (item 26).
pub(crate) fn question(t: &I18n, emptied: &[Emptied]) -> Option<EmptiedQuestion> {
    let nearest = emptied.first()?;
    let answer = |value, key: &str, disabled| EmptiedAnswer {
        value,
        label: t.get(key),
        disabled,
    };
    let kind = kind_name(nearest.block.entity);
    let kept = emptied.iter().find_map(|above| {
        above
            .kept_by
            .as_ref()
            .map(|by| (above.block.entity, by.title.as_str()))
    });
    let hub = emptied
        .iter()
        .find(|above| above.block.entity == EntityKind::Hub);
    let mut answers = vec![answer("Stay", &format!("delete-block-{kind}-stays"), false)];
    if nearest.block.entity == EntityKind::Work {
        answers.push(answer(
            "Work",
            "delete-block-work-goes",
            nearest.kept_by.is_some(),
        ));
        if let Some(hub) = hub {
            answers.push(answer(
                "Hub",
                "delete-block-work-and-hub-go",
                hub.kept_by.is_some(),
            ));
        }
    } else {
        answers.push(answer(
            "Hub",
            "delete-block-hub-goes",
            nearest.kept_by.is_some(),
        ));
    }
    Some(EmptiedQuestion {
        legend: t.get_with(
            &format!("delete-block-{kind}-emptied"),
            "title",
            &nearest.title,
        ),
        answers,
        why: kept.map(|(kind, title)| {
            t.get_with(
                &format!("delete-block-{}-kept", kind_name(kind)),
                "title",
                title,
            )
        }),
    })
}

/// What the dialog says after the deletion (item 30).
fn done<'a>(t: &'a I18n, deleted: &DeletedBlock) -> BlockDeletedDialog<'a> {
    let mut lines = counts(t, |kind| {
        deleted
            .entities()
            .iter()
            .filter(|gone| gone.entity == kind)
            .count()
    });
    if deleted.holds > 0 {
        lines.push(t.get_numbers(
            "delete-block-holds-cancelled",
            &[("count", count(deleted.holds))],
        ));
    }
    if let Some(above) = deleted.above {
        lines.push(t.get_with("delete-block-above", "block", &number_text(t, above)));
    }
    BlockDeletedDialog {
        t,
        heading: t.get("delete-block-done"),
        lines,
        link: None,
    }
}

/// The block is not in the catalog any more (item 27).
fn gone(t: &I18n, block: EntityRef) -> Response {
    let mut answer = render(&BlockDeletedDialog {
        t,
        heading: t.get(&format!("delete-block-title-{}", kind_name(block.entity))),
        lines: vec![t.get("delete-block-gone")],
        link: None,
    });
    *answer.status_mut() = StatusCode::NOT_FOUND;
    answer
}

#[cfg(test)]
mod tests {
    use askama::Template;
    use elzevir_domain::catalog::ItemId;

    use super::*;

    fn of(entity: EntityKind, id: i64) -> EntityRef {
        EntityRef { entity, id }
    }

    fn neighbor() -> Neighbor {
        Neighbor {
            block: of(EntityKind::Work, 9),
            title: "Capitu".to_owned(),
        }
    }

    fn preview(items: usize) -> DeletionPreview {
        DeletionPreview {
            block: of(EntityKind::Instance, 3),
            title: "Dom Casmurro".to_owned(),
            read: vec![BlockVersion {
                block: of(EntityKind::Instance, 3),
                version: 1,
            }],
            items,
            holds: 0,
            lists: 0,
            obstacles: Vec::new(),
            emptied: Vec::new(),
        }
    }

    fn html(preview: &DeletionPreview, may_items: bool) -> String {
        let t = I18n::english().unwrap();
        let pages = vec![None; preview.obstacles.len()];
        view(&t, preview, "[]".to_owned(), &pages, may_items, None)
            .render()
            .unwrap()
    }

    #[test]
    fn a_block_with_items_needs_the_permission_for_them_too() {
        let refused = html(&preview(2), false);
        assert!(refused.contains("Delete Items, one at a time or from a list"));
        assert!(!refused.contains("move-confirm"));
        assert!(html(&preview(0), false).contains("move-confirm"));
        assert!(html(&preview(2), true).contains("move-confirm"));
    }

    #[test]
    fn a_deletion_over_the_limit_is_not_offered() {
        let over = html(&preview(MAX_DELETION), true);
        assert!(over.contains("Delete the Works one at a time."));
        assert!(!over.contains("move-confirm"));
        assert!(html(&preview(MAX_DELETION - 1), true).contains("move-confirm"));
    }

    #[test]
    fn every_reason_has_a_text_and_says_where_it_is_solved() {
        let t = I18n::english().unwrap();
        t.set_repository(true);
        let item = |reason, by| KeptFor::Item {
            item: ItemId(4),
            label: "000123".to_owned(),
            reason,
            by,
        };
        let cases = [
            (
                item(DeleteRefusal::OnLoan, None),
                Some("/equipe/circulacao/exemplar/4"),
            ),
            (
                item(DeleteRefusal::FillsHold, None),
                Some("/equipe/circulacao/aguardando"),
            ),
            (
                item(DeleteRefusal::HasHolds, None),
                Some("/equipe/circulacao/separar"),
            ),
            (
                item(DeleteRefusal::LastItemForHold, None),
                Some("/equipe/circulacao/separar"),
            ),
            (
                item(DeleteRefusal::InTransit, None),
                Some("/equipe/circulacao/transferencias"),
            ),
            (item(DeleteRefusal::Linked, Some(neighbor())), Some("/page")),
            (
                KeptFor::Subscription(5),
                Some("/equipe/periodicos/assinaturas/5"),
            ),
            (KeptFor::HostOrPart(neighbor()), Some("/page")),
            (
                KeptFor::Deposit,
                Some("/equipe/acervo/instancia/3/deposito"),
            ),
            (KeptFor::Order(6), Some("/equipe/aquisicao/linhas/6")),
            (KeptFor::Linked(neighbor()), Some("/page")),
        ];
        for (why, href) in cases {
            let page = other_block(&why).map(|_| "/page");
            let obstacle = Obstacle {
                block: of(EntityKind::Instance, 3),
                title: "Dom Casmurro".to_owned(),
                why,
            };
            let shown = line(&t, &obstacle, page);
            assert_eq!(shown.link.as_ref().map(|(href, _)| href.as_str()), href);
            for text in [
                Some(&shown.reason),
                shown.link.as_ref().map(|(_, name)| name),
            ] {
                assert!(!text.unwrap().contains('-'), "{text:?} is a key");
            }
        }
        for entity in [EntityKind::Hub, EntityKind::Work] {
            let obstacle = Obstacle {
                block: of(entity, 1),
                title: "Dom Casmurro".to_owned(),
                why: KeptFor::Linked(neighbor()),
            };
            assert!(
                line(&t, &obstacle, None)
                    .reason
                    .starts_with("Another description")
            );
        }
    }

    #[test]
    fn many_obstacles_show_the_first_twenty_and_the_total() {
        let mut long = preview(0);
        long.obstacles = (0..23)
            .map(|id| Obstacle {
                block: long.block,
                title: "Dom Casmurro".to_owned(),
                why: KeptFor::Order(id),
            })
            .collect();
        let t = I18n::english().unwrap();
        let pages = vec![None; MAX_SHOWN];
        let html = view(&t, &long, "[]".to_owned(), &pages, true, None)
            .render()
            .unwrap();
        assert!(html.contains("23 things stand in the way"));
        assert_eq!(html.matches("Open the order line").count(), MAX_SHOWN);
        assert!(html.contains("And 3 more."));
    }

    #[test]
    fn the_question_offers_what_can_go_above() {
        let t = I18n::english().unwrap();
        let above = |entity, kept_by| Emptied {
            block: of(entity, 1),
            title: "Dom Casmurro".to_owned(),
            kept_by,
        };
        let asked = |emptied: &[Emptied]| {
            let question = question(&t, emptied).unwrap();
            let answers: Vec<_> = question
                .answers
                .iter()
                .map(|answer| (answer.value, answer.disabled))
                .collect();
            (answers, question.why)
        };
        assert_eq!(question(&t, &[]), None);
        let work = above(EntityKind::Work, None);
        let hub = above(EntityKind::Hub, None);
        assert_eq!(
            asked(std::slice::from_ref(&work)).0,
            [("Stay", false), ("Work", false)]
        );
        assert_eq!(
            asked(&[work.clone(), hub.clone()]).0,
            [("Stay", false), ("Work", false), ("Hub", false)]
        );
        assert_eq!(asked(&[hub]).0, [("Stay", false), ("Hub", false)]);
        let (answers, why) = asked(&[work, above(EntityKind::Hub, Some(neighbor()))]);
        assert_eq!(answers, [("Stay", false), ("Work", false), ("Hub", true)]);
        assert_eq!(
            why.as_deref(),
            Some("The Hub cannot go: “Capitu” links to it.")
        );
    }
}
