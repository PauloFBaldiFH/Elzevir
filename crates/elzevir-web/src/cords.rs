// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of cords (docs/specs/catalog/cord-list.md): the relations of a block of the
//! canvas as text, on a page of its own or in the dialog the `C` key opens; and the role
//! of a contribution, given from its line.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CatalogReadError, CatalogRefusal, WorkChange, WorkUpdate};
use elzevir_app::cords::{
    Block, CORDS_PAGE_SIZE, Cord, CordEnd, CordFamily, CordList, CordReader, MAX_ROLE, Relation,
    RoleRefusal, with_role,
};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::listing::FamilyHead;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{AgentId, WorkId, WorkRelationKind};
use elzevir_web_templates::{
    CordLineView, CordListView, CordNotice, CordRoleForm, CordTarget, StaffCords, StaffCordsDialog,
    url_encode,
};
use serde::Deserialize;

use crate::catalog::signal;
use crate::editing::family_page;
use crate::icons::{agent_icon, signal_icon, subject_icon};
use crate::record_fields::relation_key;
use crate::record_form::subject_names;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, I18n, concepts, render};

/// What the address asks for besides the block.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct CordsQuery {
    /// The page, from 1.
    pagina: Option<usize>,
    /// `1` for the dialog over the canvas instead of a page of its own.
    janela: Option<u8>,
    /// `gravado` after a role was stored from the page.
    papel: Option<String>,
}

/// The role a line sends (item 17).
#[derive(Debug, Deserialize)]
pub(crate) struct RoleBody {
    csrf: String,
    /// The Work.
    obra: i64,
    /// The agent.
    autoridade: i64,
    /// The Work's version the line was read at.
    versao: i64,
    /// The role, as typed or chosen.
    papel: String,
    /// The page of the list it was sent from.
    pagina: Option<usize>,
    /// `1` when the dialog sent it.
    janela: Option<u8>,
}

/// What became of a role that was sent.
enum Outcome {
    /// Nothing was sent.
    None,
    Saved,
    /// Someone changed the Work, or took the agent out of it, after the list was read.
    Changed(String),
    /// What was typed was refused: the form is shown again with it.
    Refused {
        work: i64,
        agent: i64,
        typed: String,
        problem: String,
    },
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
    let Some(block) = Block::from_name(&block) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let outcome = if query.papel.as_deref() == Some("gravado") {
        Outcome::Saved
    } else {
        Outcome::None
    };
    let dialog = query.janela == Some(1);
    answer(&state, &session, block, query.pagina, dialog, outcome).await
}

/// `POST /equipe/acervo/cordas/{block}/papel` (items 17 to 19): the role of one
/// contribution, stored by the edit of a Work the Work's form sends.
pub(crate) async fn give_role(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(block): Path<String>,
    Form(body): Form<RoleBody>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    if !tokens_match(&session.csrf, &body.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (Some(block), Some(reader)) = (Block::from_name(&block), state.cords.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let (page, dialog) = (body.pagina, body.janela == Some(1));
    let stored = tokio::task::spawn_blocking(move || {
        let stored = store_role(reader.as_ref(), editor.as_ref(), actor, &body);
        (stored, body)
    })
    .await;
    let Ok((stored, body)) = stored else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let (status, outcome) = match stored {
        Ok(()) if !dialog => {
            let page = page.unwrap_or(1).max(1);
            return Redirect::to(&format!(
                "/equipe/acervo/cordas/{}?pagina={page}&papel=gravado",
                block.name()
            ))
            .into_response();
        }
        Ok(()) => (StatusCode::OK, Outcome::Saved),
        Err(RoleFailed::Changed) => (
            StatusCode::CONFLICT,
            Outcome::Changed(t.get("cords-role-stale")),
        ),
        Err(RoleFailed::Refused(RoleRefusal::NotAContributor { .. })) => (
            StatusCode::CONFLICT,
            Outcome::Changed(t.get("cords-role-gone")),
        ),
        Err(RoleFailed::Refused(RoleRefusal::Several { contributions, .. })) => (
            StatusCode::CONFLICT,
            Outcome::Changed(
                t.get_numbers("cords-role-several", &[("count", contributions as u64)]),
            ),
        ),
        Err(RoleFailed::Refused(refusal @ (RoleRefusal::Empty | RoleRefusal::TooLong { .. }))) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Outcome::Refused {
                work: body.obra,
                agent: body.autoridade,
                typed: body.papel,
                problem: match refusal {
                    RoleRefusal::TooLong { length } => t.get_numbers(
                        "cords-role-too-long",
                        &[("length", length as u64), ("max", MAX_ROLE as u64)],
                    ),
                    _ => t.get("cords-role-empty"),
                },
            },
        ),
        Err(RoleFailed::Busy) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(axum::http::header::RETRY_AFTER, "1")],
            )
                .into_response();
        }
        Err(RoleFailed::Unavailable) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let mut response = answer(&state, &session, block, page, dialog, outcome).await;
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// Why a role was not stored.
enum RoleFailed {
    /// The Work changed after the list was read.
    Changed,
    Refused(RoleRefusal),
    Busy,
    Unavailable,
}

fn store_role(
    reader: &dyn CordReader,
    editor: &dyn CatalogEditor,
    actor: StaffId,
    body: &RoleBody,
) -> Result<(), RoleFailed> {
    let work = WorkId(body.obra);
    let agent = AgentId(body.autoridade);
    let current = reader
        .contributors(work)
        .map_err(|_| RoleFailed::Unavailable)?
        .ok_or(RoleFailed::Refused(RoleRefusal::NotAContributor { agent }))?;
    // What was typed is judged first: it is the same against any version.
    let contributions =
        with_role(current.contributions, agent, &body.papel).map_err(RoleFailed::Refused)?;
    if current.version != body.versao {
        return Err(RoleFailed::Changed);
    }
    let edit = Edit::Work(WorkUpdate {
        work,
        row_version: body.versao,
        changes: vec![WorkChange::Contributions(contributions)],
    });
    match editor.apply(actor, edit) {
        Ok(_) => Ok(()),
        // The contributors were read just now, so a refusal means the Work, or an agent
        // of it, changed in between.
        Err(EditFailed::Refused(
            CatalogRefusal::Stale { .. }
            | CatalogRefusal::UnknownWork(_)
            | CatalogRefusal::UnknownAgent(_),
        )) => Err(RoleFailed::Changed),
        Err(EditFailed::Busy) => Err(RoleFailed::Busy),
        Err(EditFailed::Refused(_) | EditFailed::Unavailable(_)) => Err(RoleFailed::Unavailable),
    }
}

/// The list of `block`, as a page or as the dialog, with what became of the role sent.
async fn answer(
    state: &AppState,
    session: &ActiveSession,
    block: Block,
    asked: Option<usize>,
    dialog: bool,
    outcome: Outcome,
) -> Response {
    let Some(reader) = state.cords.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let catalogues = crate::staff_bar::catalogues(state, session);
    let asked = asked.unwrap_or(1).max(1);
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
                    role: None,
                },
            );
        }
    }
    if catalogues {
        view.csrf = Some(session.csrf.clone());
    } else {
        for line in &mut view.lines {
            line.role = None;
        }
    }
    tell(t, &mut view, outcome);
    if dialog {
        render(&StaffCordsDialog { t, list: view })
    } else {
        render(&StaffCords { t, list: view })
    }
}

/// Puts what became of the role sent in the list.
fn tell(t: &I18n, view: &mut CordListView, outcome: Outcome) {
    match outcome {
        Outcome::None => {}
        Outcome::Saved => view.notice = Some(CordNotice::Done(t.get("cords-role-saved"))),
        Outcome::Changed(why) => view.notice = Some(CordNotice::Refused(why)),
        Outcome::Refused {
            work,
            agent,
            typed,
            problem,
        } => {
            let form = view
                .lines
                .iter_mut()
                .filter_map(|line| line.role.as_mut())
                .find(|form| form.work == work && form.agent == agent);
            match form {
                Some(form) => {
                    form.typed = typed;
                    form.problem = Some(problem);
                }
                None => view.notice = Some(CordNotice::Refused(problem)),
            }
        }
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
        csrf: None,
        notice: None,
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
    detail.extend(cord.roles.iter().map(|role| concepts::relator(t, role)));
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
        role: cord.contribution.map(|contribution| CordRoleForm {
            work: contribution.work.0,
            agent: contribution.agent.0,
            version: contribution.version,
            typed: String::new(),
            given: !cord.roles.is_empty(),
            problem: None,
        }),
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
pub(crate) fn address(family: &CordFamily, block: Block) -> String {
    format!("{}/{}", family_page(family.head), block.name())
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

/// The words of the relationship a linking entry says (linking-entries.md, item 16).
pub(crate) fn linked(relationship: &str) -> &'static str {
    match relationship {
        "continuationof" => "cords-link-continuationof",
        "continuedinpart" => "cords-link-continuedinpart",
        "replacementof" => "cords-link-replacementof",
        "replacementinpartof" => "cords-link-replacementinpartof",
        "mergerof" => "cords-link-mergerof",
        "absorptionof" => "cords-link-absorptionof",
        "absorptioninpartof" => "cords-link-absorptioninpartof",
        "separatedfrom" => "cords-link-separatedfrom",
        "precededby" => "cords-link-precededby",
        "continuedby" => "cords-link-continuedby",
        "continuedinpartby" => "cords-link-continuedinpartby",
        "replacedby" => "cords-link-replacedby",
        "replacedinpartby" => "cords-link-replacedinpartby",
        "mergedtoform" => "cords-link-mergedtoform",
        "absorbedby" => "cords-link-absorbedby",
        "absorbedinpartby" => "cords-link-absorbedinpartby",
        "splitinto" => "cords-link-splitinto",
        "succeededby" => "cords-link-succeededby",
        "translationof" => "cords-link-translationof",
        "translatedas" => "cords-link-translatedas",
        "supplement" => "cords-link-supplement",
        "supplementto" => "cords-link-supplementto",
        "otherphysicalformat" => "cords-link-otherphysicalformat",
        "issuedwith" => "cords-link-issuedwith",
        "otheredition" => "cords-link-otheredition",
        "datasource" => "cords-link-datasource",
        _ => "cords-link-relatedwork",
    }
}

/// The words of a relation, seen from the block of the list (items 2 to 4).
fn words(relation: Relation) -> &'static str {
    match relation {
        Relation::ExpressionOf => "cords-expression-of",
        Relation::HasExpression => "staff-cord-work",
        Relation::WrittenBy => "staff-cord-written-by",
        Relation::Contribution => "staff-cord-contributor",
        Relation::MainEntryOf => "cords-main-entry-of",
        Relation::ContributesTo => "cords-contributes-to",
        Relation::About => "staff-cord-about",
        Relation::SubjectOf => "cords-subject-of",
        Relation::PublishedIn => "link-role-place",
        Relation::PlaceOfPublicationOf => "cords-place-of-publication-of",
        Relation::HasInstance => "staff-cord-edition",
        Relation::InstanceOf => "cords-edition-of",
        Relation::HasItem => "cords-item",
        Relation::ItemOf => "cords-item-of",
        Relation::ContainedIn => "cords-in",
        Relation::HasPart => "cords-part",
        Relation::InSeries => "cords-series",
        Relation::Linked(relationship) => linked(relationship),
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_relationship_has_words_of_its_own() {
        let all: Vec<_> = elzevir_app::linking::relationships().collect();
        let words: BTreeSet<_> = all.iter().map(|one| linked(one)).collect();
        assert_eq!(words.len(), all.len());
        for (one, words) in all.iter().map(|one| (one, linked(one))) {
            assert_eq!(words, format!("cords-link-{one}"));
        }
    }
}
