// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting the families selected in the listing, each as a deletion of its own, after a
//! preview of the whole selection (docs/specs/catalog/record-bin.md, items 32 to 34).

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use elzevir_app::batch::selection;
use elzevir_app::block_deletion::{
    BlockDeletion, BlockVersion, DeletionPreview, DeletionRefusal, Emptied, MAX_DELETION, Obstacle,
};
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogReader, CatalogRefusal};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::listing::FamilyHead;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{HubId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    FamiliesDeletedDialog, FamilyDeletionDialog, I18n, KeptFamilies, KeptFamily,
};
use serde::{Deserialize, Serialize};

use crate::block_deletion::{
    MAX_SHOWN, authorize, count, counts, kind_name, line, other_block, page_of,
};
use crate::{AppState, render};

/// The selected families, as the listing names them.
#[derive(Debug, Deserialize)]
pub(crate) struct SelectedBody {
    heads: Vec<String>,
}

/// The families the preview showed as going.
#[derive(Debug, Deserialize)]
pub(crate) struct FamiliesBody {
    families: Vec<FamilyRead>,
}

/// One family as the preview read it (item 27).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct FamilyRead {
    head: String,
    read: Vec<BlockVersion>,
    with_items: bool,
}

/// The preview and the deletion of a selection.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/lote/exclusao/previa", post(preview))
        .route("/equipe/acervo/lote/exclusao", post(delete))
}

/// Why a family, or another block, stays.
pub(crate) enum Kept {
    /// These stand in the way; the first one's other block is on this page.
    Obstacles(Vec<Obstacle>, Option<String>),
    /// It has Items, and the person may not delete Items.
    ItemsPermission,
    /// It is over the limit of one deletion.
    TooMany(usize),
    /// It changed since the preview.
    Changed,
    /// The block it leaves empty was to go too, and cannot.
    Above(Emptied),
}

/// A family that stays: its title and why.
pub(crate) type KeptTitle = (String, Kept);

/// The preview of the selection, block by block.
#[derive(Default)]
pub(crate) struct Selection {
    pub(crate) going: Vec<DeletionPreview>,
    pub(crate) kept: Vec<KeptTitle>,
    pub(crate) gone: Vec<EntityRef>,
}

/// The block at the head of a family.
const fn block(head: FamilyHead) -> EntityRef {
    match head {
        FamilyHead::Hub(id) => EntityRef {
            entity: EntityKind::Hub,
            id: id.0,
        },
        FamilyHead::Work(id) => EntityRef {
            entity: EntityKind::Work,
            id: id.0,
        },
    }
}

/// The family a block heads, as the listing names it.
fn name(block: EntityRef) -> String {
    match block.entity {
        EntityKind::Hub => FamilyHead::Hub(HubId(block.id)),
        _ => FamilyHead::Work(WorkId(block.id)),
    }
    .name()
}

/// `POST /equipe/acervo/lote/exclusao/previa`: what goes and what stays (item 32).
async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SelectedBody>,
) -> Response {
    let session = match authorize(&state, &headers, false) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let heads = selection(body.heads.iter().map(String::as_str));
    let blocks: Vec<_> = heads.into_iter().map(block).collect();
    if blocks.is_empty() {
        return (StatusCode::BAD_REQUEST, "no family selected").into_response();
    }
    let may_items = session.identity.can(Permission::DeleteItems);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read =
        tokio::task::spawn_blocking(move || read(&*catalog, &blocks, may_items, false)).await;
    let Ok(Ok(selection)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    match dialog(&state.inner.i18n, &selection) {
        Ok(dialog) => render(&dialog),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// What becomes of each of `blocks`. When the page asks about the blocks left empty above
/// (item 26), leaving one empty keeps nothing here.
pub(crate) fn read(
    catalog: &dyn CatalogReader,
    blocks: &[EntityRef],
    may_items: bool,
    asks: bool,
) -> Result<Selection, CatalogReadError> {
    let mut selection = Selection::default();
    for block in blocks {
        let Some(preview) = catalog.deletion_preview(*block)? else {
            selection.gone.push(*block);
            continue;
        };
        if !preview.obstacles.is_empty() {
            let kept = obstacles(catalog, preview.obstacles)?;
            selection.kept.push((preview.title, kept));
        } else if preview.size() > MAX_DELETION {
            let size = preview.size();
            selection.kept.push((preview.title, Kept::TooMany(size)));
        } else if !asks && !preview.emptied.is_empty() {
            // The Work entered a Hub since it was selected: its family is another one.
            selection.kept.push((preview.title, Kept::Changed));
        } else if preview.items > 0 && !may_items {
            selection.kept.push((preview.title, Kept::ItemsPermission));
        } else {
            selection.going.push(preview);
        }
    }
    Ok(selection)
}

/// `obstacles`, with the page of the block the first one names.
fn obstacles(
    catalog: &dyn CatalogReader,
    obstacles: Vec<Obstacle>,
) -> Result<Kept, CatalogReadError> {
    let page = match obstacles.first().and_then(|first| other_block(&first.why)) {
        Some(other) => page_of(catalog, other)?,
        None => None,
    };
    Ok(Kept::Obstacles(obstacles, page))
}

fn names(blocks: &[EntityRef]) -> Result<String, serde_json::Error> {
    serde_json::to_string(&blocks.iter().copied().map(name).collect::<Vec<_>>())
}

impl Selection {
    /// What goes to the bin, one line for each kind.
    pub(crate) fn going_lines(&self, t: &I18n) -> Vec<String> {
        counts(t, |kind| self.going.iter().map(|one| one.count(kind)).sum())
    }

    /// What the deletion does besides: holds cancelled, places in lists.
    pub(crate) fn also_lines(&self, t: &I18n) -> Vec<String> {
        let total = |of: fn(&DeletionPreview) -> usize| self.going.iter().map(of).sum();
        [
            several(t, "delete-block-holds", total(|one| one.holds)),
            several(t, "delete-block-lists", total(|one| one.lists)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// The sentence with a number, when there is one to say.
pub(crate) fn several(t: &I18n, key: &str, n: usize) -> Option<String> {
    (n > 0).then(|| t.get_numbers(key, &[("count", count(n))]))
}

fn dialog<'a>(
    t: &'a I18n,
    selection: &Selection,
) -> Result<FamilyDeletionDialog<'a>, serde_json::Error> {
    let families: Vec<FamilyRead> = (selection.going.iter())
        .map(|preview| FamilyRead {
            head: name(preview.block),
            read: preview.read.clone(),
            with_items: preview.items > 0,
        })
        .collect();
    Ok(FamilyDeletionDialog {
        t,
        families: serde_json::to_string(&families)?,
        gone: names(&selection.gone)?,
        gone_text: several(t, "delete-selection-gone", selection.gone.len()),
        going: selection.going_lines(t),
        also: selection.also_lines(t),
        kept: kept(t, "delete-selection-kept", CHANGED, &selection.kept),
        confirm: several(t, "delete-selection-confirm", selection.going.len()),
    })
}

/// What the dialog says of a family that changed since it was selected.
const CHANGED: &str = "delete-selection-changed";

/// Those that stay, the first ones by name and the rest by number; `changed` is what the page
/// says of one that is not as it was read.
pub(crate) fn kept(t: &I18n, heading: &str, changed: &str, kept: &[KeptTitle]) -> KeptFamilies {
    let total = kept.len();
    KeptFamilies {
        heading: t.get_numbers(heading, &[("count", count(total))]),
        families: kept
            .iter()
            .take(MAX_SHOWN)
            .map(|(title, why)| kept_family(t, title, changed, why))
            .collect(),
        more: (total > MAX_SHOWN).then(|| {
            t.get_numbers(
                "delete-block-more",
                &[("count", count(total.saturating_sub(MAX_SHOWN)))],
            )
        }),
    }
}

fn kept_family(t: &I18n, title: &str, changed: &str, why: &Kept) -> KeptFamily {
    let only = |reason| KeptFamily {
        title: title.to_owned(),
        what: None,
        reason,
        other: None,
        more: None,
        link: None,
    };
    match why {
        Kept::Obstacles(obstacles, page) => {
            let Some(first) = obstacles.first() else {
                return only(t.get(changed));
            };
            let line = line(t, first, page.as_deref());
            let others = obstacles.len().saturating_sub(1);
            KeptFamily {
                what: (line.what != title).then_some(line.what),
                other: line.other,
                more: (others > 0)
                    .then(|| t.get_numbers("delete-block-more", &[("count", count(others))])),
                link: line.link,
                ..only(line.reason)
            }
        }
        Kept::ItemsPermission => only(t.get_with(
            "delete-block-no-items-permission",
            "permission",
            &t.get("staff-permission-delete_items"),
        )),
        Kept::TooMany(size) => only(t.get_numbers(
            "delete-block-too-many",
            &[("count", count(*size)), ("max", count(MAX_DELETION))],
        )),
        Kept::Changed => only(t.get(changed)),
        Kept::Above(above) => {
            let key = format!("delete-block-{}-kept", kind_name(above.block.entity));
            let by = above.kept_by.as_ref().map_or("", |by| by.title.as_str());
            only(t.get_with(&key, "title", by))
        }
    }
}

/// What became of the selection (item 34).
#[derive(Default)]
pub(crate) struct Outcome {
    /// How many blocks and Items of each kind went.
    entities: Vec<EntityRef>,
    holds: usize,
    /// How many families, or other blocks, went.
    pub(crate) deleted: usize,
    /// These are not in the catalog any more.
    gone: Vec<EntityRef>,
    pub(crate) kept: Vec<KeptTitle>,
    /// Not tried, because the catalog stopped answering.
    left: usize,
}

impl Outcome {
    /// What happened, one line each; `left` says how many were not tried.
    pub(crate) fn lines(&self, t: &I18n, left: &str) -> Vec<String> {
        let went = |kind| (self.entities.iter().filter(|gone| gone.entity == kind)).count();
        (counts(t, went).into_iter())
            .chain(several(t, "delete-block-holds-cancelled", self.holds))
            .chain(several(t, left, self.left))
            .collect()
    }
}

/// `POST /equipe/acervo/lote/exclusao`: one `catalog.delete_block` for each family
/// (item 33).
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<FamiliesBody>,
) -> Response {
    let with_items = body.families.iter().any(|family| family.with_items);
    let session = match authorize(&state, &headers, with_items) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let heads = selection(body.families.iter().map(|family| family.head.as_str()));
    if heads.is_empty() || heads.len() != body.families.len() {
        return (StatusCode::BAD_REQUEST, "malformed selection").into_response();
    }
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let actor = session.identity.id;
    let deletions = (heads.into_iter().zip(body.families))
        .map(|(head, family)| BlockDeletion {
            block: block(head),
            read: family.read,
            with_items: family.with_items,
            emptied: None,
        })
        .collect();
    let outcome =
        tokio::task::spawn_blocking(move || delete_each(&*editor, &*catalog, actor, deletions))
            .await;
    let Ok(outcome) = outcome else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match done(&state.inner.i18n, &outcome) {
        Ok(dialog) => render(&dialog),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Sends each deletion as a command of its own (item 33).
pub(crate) fn delete_each(
    editor: &dyn CatalogEditor,
    catalog: &dyn CatalogReader,
    actor: StaffId,
    deletions: Vec<BlockDeletion>,
) -> Outcome {
    let mut outcome = Outcome::default();
    let mut left = deletions.len();
    for deletion in deletions {
        let block = deletion.block;
        match editor.apply(actor, Edit::DeleteBlock(deletion)) {
            Ok(CatalogOutput::BlockDeleted(deleted)) => {
                outcome.entities.extend(deleted.entities());
                outcome.holds = outcome.holds.saturating_add(deleted.holds);
                outcome.deleted = outcome.deleted.saturating_add(1);
                outcome.gone.push(block);
            }
            Err(EditFailed::Refused(CatalogRefusal::Deletion(refusal))) => {
                match stayed(catalog, block, refusal) {
                    Ok(Some(kept)) => outcome.kept.push(kept),
                    Ok(None) => outcome.gone.push(block),
                    Err(_) => break,
                }
            }
            Ok(_) | Err(_) => break,
        }
        left = left.saturating_sub(1);
    }
    outcome.left = left;
    outcome
}

/// Why the writer kept `block`, with its title of now; `None` when it is not in the catalog.
fn stayed(
    catalog: &dyn CatalogReader,
    block: EntityRef,
    refusal: DeletionRefusal,
) -> Result<Option<KeptTitle>, CatalogReadError> {
    let why = match refusal {
        DeletionRefusal::Gone(_) | DeletionRefusal::NotABlock => return Ok(None),
        DeletionRefusal::Kept(standing) => obstacles(catalog, standing)?,
        DeletionRefusal::TooMany { count, .. } => Kept::TooMany(count),
        DeletionRefusal::Changed(_) => Kept::Changed,
        DeletionRefusal::EmptiedKept(above) => Kept::Above(above),
    };
    Ok(catalog
        .deletion_preview(block)?
        .map(|preview| (preview.title, why)))
}

fn done<'a>(
    t: &'a I18n,
    outcome: &Outcome,
) -> Result<FamiliesDeletedDialog<'a>, serde_json::Error> {
    Ok(FamiliesDeletedDialog {
        t,
        heading: t.get_numbers(
            "delete-selection-done",
            &[("count", count(outcome.deleted))],
        ),
        gone: names(&outcome.gone)?,
        lines: outcome.lines(t, "delete-selection-left"),
        kept: kept(t, "delete-selection-stayed", CHANGED, &outcome.kept),
    })
}

#[cfg(test)]
mod tests {
    use askama::Template;
    use elzevir_app::block_deletion::KeptFor;

    use super::*;

    fn html(outcome: &Outcome) -> String {
        let t = I18n::english().unwrap();
        done(&t, outcome).unwrap().render().unwrap()
    }

    #[test]
    fn what_was_not_tried_is_said_and_stays_selected() {
        let outcome = Outcome {
            deleted: 1,
            gone: vec![block(FamilyHead::Work(WorkId(3)))],
            left: 2,
            ..Outcome::default()
        };
        let html = html(&outcome);
        assert!(html.contains("1 family sent to the bin"));
        assert!(html.contains("2 families were not tried, and are still selected."));
        assert!(html.contains("[&#34;w3&#34;]"));
    }

    #[test]
    fn many_families_that_stay_show_the_first_twenty_and_the_total() {
        let kept = |id| {
            let obstacle = Obstacle {
                block: EntityRef {
                    entity: EntityKind::Instance,
                    id,
                },
                title: format!("Livro {id}"),
                why: KeptFor::Order(id),
            };
            (format!("Livro {id}"), Kept::Obstacles(vec![obstacle], None))
        };
        let outcome = Outcome {
            kept: (0..23).map(kept).collect(),
            ..Outcome::default()
        };
        let html = html(&outcome);
        assert!(html.contains("No family was deleted"));
        assert!(html.contains("23 families stayed, and are still selected"));
        assert_eq!(html.matches("<li>").count(), MAX_SHOWN);
        assert!(html.contains("And 3 more."));
        // The family's own title is not said twice.
        assert!(html.contains("<strong>Livro 0</strong>: An order line"));
    }

    #[test]
    fn a_family_with_items_or_too_large_says_what_keeps_it() {
        let t = I18n::english().unwrap();
        let items = kept_family(&t, "Atlas", CHANGED, &Kept::ItemsPermission);
        assert!(
            items
                .reason
                .contains("Delete Items, one at a time or from a list")
        );
        let large = kept_family(&t, "Atlas", CHANGED, &Kept::TooMany(1200));
        assert!(large.reason.contains("Delete the Works one at a time."));
    }
}
