// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of authorities that no Work names, with Delete
//! (docs/specs/catalog/authority-merge.md, items 23 to 27 and 77).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unused::{
    AuthorityDeletion, DeletedAuthority, ROWS_PER_PAGE, UnusedAuthorities, UnusedAuthority, sorted,
};
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};
use elzevir_web_templates::{I18n, UnusedAuthoritiesPage, UnusedAuthorityView, UnusedNotice};
use serde::Deserialize;

use crate::icons::{agent_icon, subject_icon};
use crate::new_record::refused;
use crate::security::tokens_match;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list's path.
const PATH: &str = "/equipe/acervo/autoridades/sem-uso";

/// The page asked for, and how many the last delete took.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
    /// How many authorities the delete that led here took.
    #[serde(default)]
    excluidas: Option<u64>,
    /// `sim` for the authorities that have a record (item 77).
    #[serde(default)]
    registro: Option<String>,
}

/// Which of the two lists: the authorities without a record, or those with one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Listed {
    #[default]
    Bare,
    Recorded,
}

impl Listed {
    fn named(text: Option<&str>) -> Self {
        if text == Some("sim") {
            Self::Recorded
        } else {
            Self::Bare
        }
    }

    fn rows(self, found: &UnusedAuthorities) -> &[UnusedAuthority] {
        match self {
            Self::Bare => &found.rows,
            Self::Recorded => &found.recorded,
        }
    }
}

/// How the form names an authority with the version read: `a12.3` for agent 12 at version
/// 3, `s7.1` for subject 7 at version 1.
fn key(row: &UnusedAuthority) -> String {
    match row.authority {
        LinkedAuthority::Agent(id) => format!("a{}.{}", id.0, row.version),
        LinkedAuthority::Subject(id) => format!("s{}.{}", id.0, row.version),
    }
}

fn parse_key(text: &str) -> Option<(LinkedAuthority, i64)> {
    let (authority, version) = text.trim().split_once('.')?;
    let version = version.parse().ok()?;
    let authority = if let Some(id) = authority.strip_prefix('a') {
        LinkedAuthority::Agent(AgentId(id.parse().ok()?))
    } else {
        LinkedAuthority::Subject(SubjectId(authority.strip_prefix('s')?.parse().ok()?))
    };
    Some((authority, version))
}

/// What a delete form asks for: one row's "Delete", or every row checked.
#[derive(Debug, Default, PartialEq, Eq)]
struct DeleteForm {
    csrf: String,
    page: usize,
    listed: Listed,
    keys: Vec<(LinkedAuthority, i64)>,
}

/// Reads the form's pairs; `None` when a key cannot be read.
fn delete_form(pairs: Vec<(String, String)>) -> Option<DeleteForm> {
    let mut form = DeleteForm {
        page: 1,
        ..DeleteForm::default()
    };
    let mut one = None;
    for (name, value) in pairs {
        match name.as_str() {
            "csrf" => form.csrf = value,
            "pagina" => form.page = value.parse().unwrap_or(1),
            "registro" => form.listed = Listed::named(Some(&value)),
            "one" => one = Some(parse_key(&value)?),
            "key" => form.keys.push(parse_key(&value)?),
            // Other fields are not the list's; they change nothing.
            _ => {}
        }
    }
    // A row's own button deletes that row only, whatever else is checked.
    if let Some(one) = one {
        form.keys = vec![one];
    }
    Some(form)
}

fn page_path(listed: Listed, page: usize, deleted: usize) -> String {
    let page = page.max(1);
    let records = match listed {
        Listed::Bare => "",
        Listed::Recorded => "registro=sim&",
    };
    if deleted > 0 {
        format!("{PATH}?{records}pagina={page}&excluidas={deleted}")
    } else {
        format!("{PATH}?{records}pagina={page}")
    }
}

fn view(t: &I18n, row: &UnusedAuthority) -> UnusedAuthorityView {
    let (icon, class) = match row.authority {
        LinkedAuthority::Agent(_) => (
            AgentKind::from_code(row.kind).map_or("agent-person", agent_icon),
            t.get("staff-badge-agent"),
        ),
        LinkedAuthority::Subject(_) => (
            SubjectKind::from_code(row.kind).map_or("subject-topic", subject_icon),
            t.get("staff-badge-subject"),
        ),
    };
    let variants = (row.variants > 0)
        .then(|| t.get_numbers("unused-authorities-variants", &[("count", row.variants)]));
    UnusedAuthorityView {
        icon,
        heading: row.heading.clone(),
        detail: [Some(class), row.source.clone(), variants]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        page: crate::authority_page::address(row.authority),
        key: key(row),
    }
}

/// How many rows the list holds as it opens, for the Authorities hub page (interface §22
/// item 19); `None` when the catalog cannot be read.
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    read(state)
        .await
        .and_then(|found| u64::try_from(found.rows.len()).ok())
}

async fn read(state: &AppState) -> Option<UnusedAuthorities> {
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    match tokio::task::spawn_blocking(move || reader.unused()).await {
        Ok(Ok(found)) => Some(found),
        _ => None,
    }
}

/// The list's page `page`, with `notice` above it.
fn page(
    state: &AppState,
    csrf: &str,
    found: &UnusedAuthorities,
    (listed, page): (Listed, usize),
    notice: Option<UnusedNotice>,
) -> Response {
    let t = &state.inner.i18n;
    let rows = sorted(listed.rows(found).to_vec());
    let start = (page - 1).saturating_mul(ROWS_PER_PAGE);
    render(&UnusedAuthoritiesPage {
        t,
        csrf,
        rows: rows
            .iter()
            .skip(start)
            .take(ROWS_PER_PAGE)
            .map(|row| view(t, row))
            .collect(),
        page,
        total: rows.len(),
        more: rows.len() > start.saturating_add(ROWS_PER_PAGE),
        records: listed == Listed::Recorded,
        with_records: u64::try_from(found.recorded.len()).unwrap_or(u64::MAX),
        notice,
    })
}

/// `GET /equipe/acervo/autoridades/sem-uso?pagina=N` (item 23).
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
    let Some(found) = read(&state).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let notice = query.excluidas.filter(|count| *count > 0).map(|count| {
        UnusedNotice::Done(
            state
                .inner
                .i18n
                .get_numbers("unused-authorities-deleted", &[("count", count)]),
        )
    });
    // A page past the end, as after deleting the last rows of the last page, shows the
    // last page that has rows.
    let listed = Listed::named(query.registro.as_deref());
    let last = listed.rows(&found).len().div_ceil(ROWS_PER_PAGE).max(1);
    let shown = query.pagina.unwrap_or(1).clamp(1, last);
    page(&state, &session.csrf, &found, (listed, shown), notice)
}

/// The message a refused delete shows, and its status (item 27).
fn refusal(t: &I18n, refusal: &CatalogRefusal) -> (StatusCode, String) {
    match refusal {
        CatalogRefusal::AuthorityInUse(heading) => (
            StatusCode::CONFLICT,
            t.get_with("unused-authorities-in-use", "heading", heading),
        ),
        CatalogRefusal::AuthorityHasRecord(heading) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get_with("unused-authorities-has-record", "heading", heading),
        ),
        CatalogRefusal::AuthorityHasRelations(heading) => (
            StatusCode::CONFLICT,
            t.get_with("unused-authorities-has-relations", "heading", heading),
        ),
        CatalogRefusal::UnknownAgent(_)
        | CatalogRefusal::UnknownSubject(_)
        | CatalogRefusal::Stale { .. } => {
            (StatusCode::CONFLICT, t.get("unused-authorities-outdated"))
        }
        other => (StatusCode::UNPROCESSABLE_ENTITY, other.to_string()),
    }
}

/// `POST /equipe/acervo/autoridades/sem-uso`: Delete or Delete selected (items 25 to 27).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(form) = serde_urlencoded::from_bytes(&body)
        .ok()
        .and_then(delete_form)
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) || !session.identity.can(Permission::Cataloguing) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(found) = read(&state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let current = (form.listed, form.page.max(1));
    if form.keys.is_empty() {
        let notice = UnusedNotice::Refused(t.get("unused-authorities-nothing"));
        let mut response = page(&state, &session.csrf, &found, current, Some(notice));
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
        return response;
    }
    // The heading the audit log keeps is the one the list shows now; an authority it no
    // longer lists is refused by the command, which names the heading itself.
    let authorities: Vec<DeletedAuthority> = form
        .keys
        .iter()
        .map(|(authority, version)| DeletedAuthority {
            authority: *authority,
            version: *version,
            heading: form
                .listed
                .rows(&found)
                .iter()
                .find(|row| row.authority == *authority)
                .map(|row| row.heading.clone())
                .unwrap_or_default(),
        })
        .collect();
    let Some(deletion) = AuthorityDeletion::new(authorities) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let deletion = match form.listed {
        Listed::Bare => deletion,
        Listed::Recorded => deletion.and_records(),
    };
    let count = deletion.authorities.len();
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let edit = Edit::DeleteUnused(Box::new(deletion));
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(_)) => Redirect::to(&page_path(current.0, current.1, count)).into_response(),
        Ok(Err(EditFailed::Refused(refused))) => {
            let (status, text) = refusal(t, &refused);
            let mut response = page(
                &state,
                &session.csrf,
                &found,
                current,
                Some(UnusedNotice::Refused(text)),
            );
            *response.status_mut() = status;
            response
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

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_form_names_authorities_with_the_version_read() {
        let form = delete_form(pairs(&[
            ("csrf", "t"),
            ("pagina", "2"),
            ("key", "a12.3"),
            ("key", "s4.1"),
        ]))
        .unwrap();
        assert_eq!(form.page, 2);
        assert_eq!(
            form.keys,
            vec![
                (LinkedAuthority::Agent(AgentId(12)), 3),
                (LinkedAuthority::Subject(SubjectId(4)), 1)
            ]
        );
        // A row's own Delete takes that row only.
        let one = delete_form(pairs(&[("key", "a12.3"), ("one", "s4.1")])).unwrap();
        assert_eq!(one.keys, vec![(LinkedAuthority::Subject(SubjectId(4)), 1)]);
        for bad in ["x1.1", "a1", "a.1", "a1.x", "s1.2.3"] {
            assert!(delete_form(pairs(&[("key", bad)])).is_none(), "{bad}");
        }
        assert_eq!(page_path(Listed::Bare, 0, 0), format!("{PATH}?pagina=1"));
        assert_eq!(
            page_path(Listed::Bare, 3, 2),
            format!("{PATH}?pagina=3&excluidas=2")
        );
        // The list of those with a record goes back to itself.
        let recorded = delete_form(pairs(&[("registro", "sim"), ("key", "a9.1")])).unwrap();
        assert_eq!(recorded.listed, Listed::Recorded);
        assert_eq!(
            page_path(recorded.listed, 1, 1),
            format!("{PATH}?registro=sim&pagina=1&excluidas=1")
        );
    }
}
