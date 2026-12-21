// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of cords (docs/specs/catalog/cord-list.md): the relations of a block of the
//! canvas as text, on a page of its own or in the dialog the `C` key opens.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::cords::{
    Block, CORDS_PAGE_SIZE, Cord, CordEnd, CordFamily, CordList, CordReader, Relation,
};
use elzevir_app::listing::FamilyHead;
use elzevir_domain::catalog::WorkRelationKind;
use elzevir_web_templates::{
    CordLineView, CordListView, CordTarget, StaffCords, StaffCordsDialog, url_encode,
};
use serde::Deserialize;

use crate::catalog::signal;
use crate::editing::{family_page, hub_page};
use crate::icons::{agent_icon, signal_icon, subject_icon};
use crate::record_fields::relation_key;
use crate::record_form::subject_names;
use crate::staff::current_session;
use crate::{AppState, I18n, render};

/// What the address asks for besides the block.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct CordsQuery {
    /// The page, from 1.
    pagina: Option<usize>,
    /// `1` for the dialog over the canvas instead of a page of its own.
    janela: Option<u8>,
}

/// `GET /equipe/acervo/cordas/{block}` (items 1 and 9).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block): Path<String>,
    Query(query): Query<CordsQuery>,
) -> Response {
    // The list only reads the catalog, which every staff member may see.
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let (Some(block), Some(reader)) = (Block::from_name(&block), state.cords.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let catalogues = crate::staff_bar::catalogues(&state, &session);
    let asked = query.pagina.unwrap_or(1).max(1);
    let ports = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let read = read_page(reader.as_ref(), block, asked)?;
        // The deposit follows the rule of its card in the Items column (item 6).
        let deposit = match block {
            Block::Instance(id) => {
                crate::repository_staff::deposit_states(&ports, catalogues, &[id])
                    .and_then(|states| states.get(&id).copied())
                    .map(|deposit| (id, deposit))
            }
            _ => None,
        };
        Ok::<_, CatalogReadError>(read.map(|(list, page)| (list, page, deposit)))
    })
    .await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some((list, page, deposit)) = read else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = &state.inner.i18n;
    let mut view = view(t, block, list, page);
    if let Some((instance, deposit)) = deposit {
        view.total += 1;
        if page == 1 {
            // After "edition of", in the order of item 2.
            let at = view.lines.len().min(1);
            view.lines.insert(
                at,
                CordLineView {
                    relation: t.get("staff-cord-digital"),
                    icon: Some("mod-repositories"),
                    name: t.get("digital-card-title"),
                    detail: Some(t.get(crate::repository_staff::state_key(deposit))),
                    lacks_role: false,
                    to: Some(CordTarget {
                        href: format!("/equipe/acervo/instancia/{}/deposito", instance.0),
                        block: None,
                    }),
                },
            );
        }
    }
    if query.janela == Some(1) {
        render(&StaffCordsDialog { t, list: view })
    } else {
        render(&StaffCords { t, list: view })
    }
}

/// The page asked for, or the last one when there are fewer.
fn read_page(
    reader: &dyn CordReader,
    block: Block,
    asked: usize,
) -> Result<Option<(CordList, usize)>, CatalogReadError> {
    let from = |page: usize| (page - 1).saturating_mul(CORDS_PAGE_SIZE);
    let Some(list) = reader.cords(block, from(asked), CORDS_PAGE_SIZE)? else {
        return Ok(None);
    };
    let page_count = pages(list.total);
    if asked <= page_count {
        return Ok(Some((list, asked)));
    }
    Ok(reader
        .cords(block, from(page_count), CORDS_PAGE_SIZE)?
        .map(|list| (list, page_count)))
}

/// How many pages `total` relations take; an empty list has one.
const fn pages(total: usize) -> usize {
    if total == 0 {
        1
    } else {
        total.div_ceil(CORDS_PAGE_SIZE)
    }
}

fn view(t: &I18n, block: Block, list: CordList, page: usize) -> CordListView {
    let (kind_key, icon, title) = head(&list.of);
    CordListView {
        kind_key,
        icon,
        title,
        total: list.total as u64,
        page: page as u64,
        pages: pages(list.total) as u64,
        lines: list.cords.iter().map(|cord| line(t, cord)).collect(),
        family: list.family.map(|family| address(&family, block)),
        block: block.name(),
    }
}

/// What the block of the list is, its symbol and its name.
fn head(end: &CordEnd) -> (&'static str, Option<&'static str>, String) {
    match end {
        CordEnd::Hub(_, title) => ("staff-badge-hub", None, title.clone()),
        CordEnd::Work(_, title) => ("staff-badge-work", None, title.clone()),
        CordEnd::Instance { title, .. } | CordEnd::Described(title) => {
            ("staff-badge-instance", None, title.clone())
        }
        CordEnd::Item { signal, .. } => ("cords-kind-item", Some(signal_icon(*signal)), name(end)),
        CordEnd::Agent(_, kind, heading) => (
            "staff-badge-agent",
            Some(agent_icon(*kind)),
            heading.clone(),
        ),
        CordEnd::Subject(_, kind, heading) => (
            "staff-badge-subject",
            Some(subject_icon(*kind)),
            heading.clone(),
        ),
    }
}

/// The title, heading or number of an end of a relation (item 5).
fn name(end: &CordEnd) -> String {
    match end {
        CordEnd::Hub(_, name)
        | CordEnd::Work(_, name)
        | CordEnd::Agent(_, _, name)
        | CordEnd::Subject(_, _, name)
        | CordEnd::Described(name)
        | CordEnd::Instance { title: name, .. } => name.clone(),
        CordEnd::Item {
            id,
            barcode,
            inventory_number,
            call_number,
            ..
        } => [barcode, inventory_number, call_number]
            .into_iter()
            .flatten()
            .next()
            .cloned()
            .unwrap_or_else(|| format!("#{}", id.0)),
    }
}

fn line(t: &I18n, cord: &Cord) -> CordLineView {
    let mut detail: Vec<String> = Vec::new();
    if cord.relation == Relation::WrittenBy {
        detail.push(t.get("unlink-main-entry"));
    }
    detail.extend(cord.roles.iter().cloned());
    let icon = match &cord.to {
        CordEnd::Agent(_, kind, _) => Some(agent_icon(*kind)),
        CordEnd::Subject(_, kind, _) => {
            detail.extend(subject_names(*kind).map(|(_, key)| t.get(key)));
            Some(subject_icon(*kind))
        }
        CordEnd::Item { signal: shelf, .. } => {
            detail.push(t.get(signal(*shelf).1));
            Some(signal_icon(*shelf))
        }
        CordEnd::Instance { edition, date, .. } => {
            detail.extend([edition, date].into_iter().flatten().cloned());
            None
        }
        CordEnd::Hub(..) | CordEnd::Work(..) | CordEnd::Described(_) => None,
    };
    detail.extend(cord.place.clone());
    CordLineView {
        relation: cord
            .relationship
            .clone()
            .unwrap_or_else(|| t.get(words(cord.relation))),
        icon,
        name: name(&cord.to),
        detail: (!detail.is_empty()).then(|| detail.join(" · ")),
        lacks_role: cord.lacks_role(),
        to: target(cord),
    }
}

/// Where a line leads (items 11 and 12).
fn target(cord: &Cord) -> Option<CordTarget> {
    let block = cord.to.block()?;
    let family = cord.family.as_ref()?;
    let href = match &cord.to {
        // An Item may be beyond the badges the family shows, so it is reached as a scan
        // of its barcode is.
        CordEnd::Item {
            barcode: Some(barcode),
            ..
        } => format!(
            "/equipe/acervo?q={}#{}",
            url_encode(barcode),
            place(family, block)
        ),
        _ => address(family, block),
    };
    Some(CordTarget {
        href,
        block: Some((block.name(), node(family.head))),
    })
}

/// The listing page that starts at `family`, with it open and the focus on `block`.
fn address(family: &CordFamily, block: Block) -> String {
    let page = match family.head {
        FamilyHead::Hub(hub) => hub_page(&family.title, hub),
        FamilyHead::Work(work) => family_page(&family.title, work),
    };
    format!("{page}/{}", block.name())
}

/// The fragment of a block of the canvas: its family, then its name.
fn place(family: &CordFamily, block: Block) -> String {
    format!("f-{}/{}", node(family.head), block.name())
}

/// The name of a family's head on the canvas.
fn node(head: FamilyHead) -> String {
    match head {
        FamilyHead::Hub(hub) => format!("h{}", hub.0),
        FamilyHead::Work(work) => format!("w{}", work.0),
    }
}

/// The words of a relation, seen from the block of the list (items 2 to 4).
const fn words(relation: Relation) -> &'static str {
    match relation {
        Relation::ExpressionOf => "cords-expression-of",
        Relation::HasExpression => "staff-cord-work",
        Relation::WrittenBy => "staff-cord-written-by",
        Relation::Contribution => "staff-cord-contributor",
        Relation::MainEntryOf => "cords-main-entry-of",
        Relation::ContributesTo => "cords-contributes-to",
        Relation::About => "staff-cord-about",
        Relation::SubjectOf => "cords-subject-of",
        Relation::HasInstance => "staff-cord-edition",
        Relation::InstanceOf => "cords-edition-of",
        Relation::HasItem => "cords-item",
        Relation::ItemOf => "cords-item-of",
        Relation::ContainedIn => "cords-in",
        Relation::HasPart => "cords-part",
        Relation::InSeries => "cords-series",
        Relation::Work(kind) => relation_key(kind),
        Relation::WorkInverse(kind) => match kind {
            WorkRelationKind::TranslationOf => "cords-translated-as",
            WorkRelationKind::AdaptationOf => "cords-adapted-as",
            WorkRelationKind::PartOf => "cords-has-part",
            WorkRelationKind::SupplementTo => "cords-has-supplement",
            WorkRelationKind::ContinuationOf => "cords-continued-by",
        },
    }
}
