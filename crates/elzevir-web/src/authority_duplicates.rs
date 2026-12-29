// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of authorities that are likely one, with Merge and "Not the same"
//! (docs/specs/catalog/authority-merge.md, items 17, 18, 47 and 48).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_duplicates::{
    DistinctAuthorities, DuplicateGroup, GROUPS_PER_PAGE, GroupReason, MAX_DISTINCT,
    identifier_groups,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};
use elzevir_web_templates::{
    AuthorityDuplicatesPage, DuplicateGroupView, DuplicateMemberView, I18n,
};
use serde::Deserialize;

use crate::authority_merge::{chosen, endpoint};
use crate::icons::{agent_icon, subject_icon};
use crate::new_record::refused;
use crate::security::tokens_match;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list's path.
const PATH: &str = "/equipe/acervo/autoridades/duplicadas";

/// `motivo` of the list of the authorities that carry one identifier (item 47).
const IDENTIFIER: &str = "identificador";

/// Whether the list asked for is that one.
fn by_identifier(reason: Option<&str>) -> bool {
    reason == Some(IDENTIFIER)
}

/// The page asked for.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
    /// [`IDENTIFIER`] for only the authorities that carry one identifier.
    #[serde(default)]
    motivo: Option<String>,
}

/// "Not the same", as the list's form sends it.
#[derive(Debug, Deserialize)]
pub(crate) struct DistinctForm {
    csrf: String,
    #[serde(default)]
    pagina: Option<usize>,
    #[serde(default)]
    motivo: Option<String>,
    /// The authority marked, such as `a12`.
    one: String,
    /// The rest of its group, joined by commas.
    others: String,
}

/// How the form names an authority: `a12` for an agent, `s7` for a subject.
fn key(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(id) => format!("a{}", id.0),
        LinkedAuthority::Subject(id) => format!("s{}", id.0),
    }
}

fn parse_key(text: &str) -> Option<LinkedAuthority> {
    let text = text.trim();
    if let Some(id) = text.strip_prefix('a') {
        return id
            .parse()
            .ok()
            .map(|id| LinkedAuthority::Agent(AgentId(id)));
    }
    text.strip_prefix('s')
        .and_then(|id| id.parse().ok())
        .map(|id| LinkedAuthority::Subject(SubjectId(id)))
}

/// The command a form asks for, or `None` when it names nothing readable or too much.
fn distinct(form: &DistinctForm) -> Option<DistinctAuthorities> {
    let one = parse_key(&form.one)?;
    let others = form
        .others
        .split(',')
        .filter(|text| !text.trim().is_empty())
        .map(parse_key)
        .collect::<Option<Vec<_>>>()?;
    (!others.is_empty() && others.len() <= MAX_DISTINCT)
        .then_some(DistinctAuthorities { one, others })
}

fn page_path(page: usize, by_identifier: bool) -> String {
    let filter = by_identifier.then(|| format!("motivo={IDENTIFIER}"));
    let number = (page > 1).then(|| format!("pagina={page}"));
    let query: Vec<String> = filter.into_iter().chain(number).collect();
    if query.is_empty() {
        PATH.to_owned()
    } else {
        format!("{PATH}?{}", query.join("&"))
    }
}

/// How many groups the list of one identifier holds and its address, for the Authorities
/// hub page (interface §22 item 19); `None` when the catalog cannot be read.
pub(crate) async fn identifier_count(state: &AppState) -> Option<(u64, String)> {
    let found = read(state, true).await?;
    Some((u64::try_from(found.len()).ok()?, page_path(1, true)))
}

/// The groups of the list, or of the one identifier alone.
async fn read(state: &AppState, by_identifier: bool) -> Option<Vec<DuplicateGroup>> {
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    tokio::task::spawn_blocking(move || {
        if by_identifier {
            reader
                .shared_identifiers()
                .map(|input| identifier_groups(&input))
        } else {
            reader.duplicate_groups()
        }
    })
    .await
    .ok()?
    .ok()
}

fn reason(t: &I18n, reasons: &[GroupReason]) -> String {
    reasons
        .iter()
        .map(|reason| match reason {
            GroupReason::SameHeading => t.get("authority-duplicates-same-heading"),
            GroupReason::VariantForm(value) => {
                t.get_with("authority-duplicates-variant-form", "value", value)
            }
            GroupReason::SameIdentifier(value) => {
                t.get_with("authority-duplicates-same-identifier", "value", value)
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A group as the list shows it: every member but the most used offers to merge into it.
fn view(t: &I18n, group: DuplicateGroup) -> DuplicateGroupView {
    let top = group.members.first().map(|member| member.authority);
    let keys: Vec<String> = group.members.iter().map(|m| key(m.authority)).collect();
    let members = group
        .members
        .into_iter()
        .map(|member| {
            let (icon, class) = match member.authority {
                LinkedAuthority::Agent(_) => (
                    AgentKind::from_code(member.kind).map_or("agent-person", agent_icon),
                    t.get("staff-badge-agent"),
                ),
                LinkedAuthority::Subject(_) => (
                    SubjectKind::from_code(member.kind).map_or("subject-topic", subject_icon),
                    t.get("staff-badge-subject"),
                ),
            };
            let own = key(member.authority);
            DuplicateMemberView {
                icon,
                heading: member.heading,
                detail: [Some(class), member.source]
                    .into_iter()
                    .flatten()
                    .chain([t.get_numbers("merge-works", &[("count", member.works)])])
                    .collect::<Vec<_>>()
                    .join(" · "),
                works: crate::authority_works::works_endpoint(member.authority),
                merge: top
                    .filter(|top| *top != member.authority)
                    .map(|top| (endpoint(member.authority), chosen(top))),
                others: keys
                    .iter()
                    .filter(|other| **other != own)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(","),
                key: own,
            }
        })
        .collect();
    DuplicateGroupView {
        why: reason(t, &group.reasons),
        members,
    }
}

/// `GET /equipe/acervo/autoridades/duplicadas?pagina=N` (items 17 and 18).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let by_identifier = by_identifier(query.motivo.as_deref());
    let Some(all) = read(&state, by_identifier).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let page = query.pagina.unwrap_or(1).max(1);
    let start = (page - 1).saturating_mul(GROUPS_PER_PAGE);
    let t = &state.inner.i18n;
    let shown = all
        .iter()
        .skip(start)
        .take(GROUPS_PER_PAGE)
        .cloned()
        .map(|group| view(t, group))
        .collect();
    render(&AuthorityDuplicatesPage {
        t,
        csrf: &session.csrf,
        groups: shown,
        by_identifier,
        previous: (page > 1).then(|| page_path(page - 1, by_identifier)),
        next: (all.len() > start.saturating_add(GROUPS_PER_PAGE))
            .then(|| page_path(page + 1, by_identifier)),
        page,
        total: all.len(),
    })
}

/// `POST /equipe/acervo/autoridades/duplicadas`: "Not the same" (item 18).
pub(crate) async fn mark_distinct(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<DistinctForm>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) || !session.identity.can(Permission::Cataloguing) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(marked) = distinct(&form) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let edit = Edit::Distinct(Box::new(marked));
    let t = &state.inner.i18n;
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(_)) => {
            let by_identifier = by_identifier(form.motivo.as_deref());
            Redirect::to(&page_path(form.pagina.unwrap_or(1), by_identifier)).into_response()
        }
        Ok(Err(EditFailed::Refused(
            CatalogRefusal::UnknownAgent(_) | CatalogRefusal::UnknownSubject(_),
        ))) => (StatusCode::NOT_FOUND, t.get("authority-duplicates-gone")).into_response(),
        Ok(Err(EditFailed::Refused(
            CatalogRefusal::MergeKindDiffers | CatalogRefusal::MergeIntoItself,
        ))) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get("authority-duplicates-error"),
        )
            .into_response(),
        Ok(Err(EditFailed::Refused(refusal))) => {
            (StatusCode::UNPROCESSABLE_ENTITY, refusal.to_string()).into_response()
        }
        Ok(Err(EditFailed::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(axum::http::header::RETRY_AFTER, "1")],
        )
            .into_response(),
        Ok(Err(EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(one: &str, others: &str) -> DistinctForm {
        DistinctForm {
            csrf: String::new(),
            pagina: None,
            motivo: None,
            one: one.to_owned(),
            others: others.to_owned(),
        }
    }

    #[test]
    fn the_form_names_authorities_by_class_letter_and_number() {
        let marked = distinct(&form("a12", "a3,s4")).unwrap();
        assert_eq!(marked.one, LinkedAuthority::Agent(AgentId(12)));
        assert_eq!(
            marked.others,
            vec![
                LinkedAuthority::Agent(AgentId(3)),
                LinkedAuthority::Subject(SubjectId(4))
            ]
        );
        assert!(distinct(&form("x1", "a2")).is_none());
        assert!(distinct(&form("a1", "a2,b")).is_none());
        assert!(distinct(&form("a1", "")).is_none());
        let many = (2..=70)
            .map(|id| format!("a{id}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(distinct(&form("a1", &many)).is_none());
        assert_eq!(page_path(1, false), PATH);
        assert_eq!(page_path(3, false), format!("{PATH}?pagina=3"));
        assert_eq!(
            page_path(3, true),
            format!("{PATH}?motivo=identificador&pagina=3")
        );
    }
}
