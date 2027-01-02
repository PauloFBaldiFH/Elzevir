// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of authorities that the top bar's Authorities scope opens
//! (docs/specs/catalog/authorities.md, items 33 to 41; evolution roadmap item W1-7):
//! agents and controlled subjects found by the start of a word of their heading or of a
//! variant form, a tab per class, in pages.

use std::num::NonZeroUsize;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_search::{
    AuthorityClass, AuthorityList, LIST_PAGE, ListedAuthority, MAX_LOOKUP,
};
use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkingKind};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::search::Facet;
use elzevir_domain::heading_use::HeadingUse;
use elzevir_web_templates::{AuthorityListPage, AuthorityRow, AuthorityTab, I18n, url_encode};

use crate::authority_exporting::{PATH as EXPORT, exports};
use crate::icons::{agent_icon, subject_icon};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::staff_bar::catalogues;
use crate::suggesting::uses_text;
use crate::{AppState, render};

/// The list's address, which the Authorities scope searches.
pub(crate) const PATH: &str = "/equipe/acervo/autoridades";

/// `classe` of the subjects' tab; the agents' is the default.
const SUBJECTS: &str = "assuntos";

/// `classe` of the agents' tab.
const AGENTS: &str = "agentes";

/// Whether the list answers: every staff member may read the authorities, as the catalog
/// shows them, once the authorities' index is connected (item 33).
pub(crate) fn looks_up(state: &AppState, _: &ActiveSession) -> bool {
    state.authority_lookup.is_some()
}

/// `GET /equipe/acervo/autoridades?q=&classe=&pagina=` (items 33 to 40).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(lookup) = state.authority_lookup.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let asked_for = |name: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value.as_str())
    };
    let query: String = asked_for("q").trim().chars().take(MAX_LOOKUP).collect();
    let class = match asked_for("classe") {
        SUBJECTS => Some(AuthorityClass::Subject),
        AGENTS => Some(AuthorityClass::Agent),
        _ => None,
    };
    let page = asked_for("pagina")
        .parse()
        .ok()
        .and_then(NonZeroUsize::new)
        .unwrap_or(NonZeroUsize::MIN);
    let t = &state.inner.i18n;
    if query.is_empty() {
        return render(&AuthorityListPage {
            t,
            query,
            tabs: Vec::new(),
            class: None,
            status: t.get("authority-list-empty"),
            rows: Vec::new(),
            previous: None,
            next: None,
            new: None,
            export: None,
        });
    }
    let asked = query.clone();
    let reader = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let list = lookup.look_up(class, &asked, page)?;
        let uses = uses_of(&reader, &list)?;
        Ok::<_, CatalogReadError>((list, uses))
    })
    .await;
    let Ok(Ok((list, uses))) = read else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            render(&AuthorityListPage {
                t,
                query,
                tabs: Vec::new(),
                class: None,
                status: t.get("authority-list-unavailable"),
                rows: Vec::new(),
                previous: None,
                next: None,
                new: None,
                export: None,
            }),
        )
            .into_response();
    };
    let cataloguer = catalogues(&state, &session);
    let mut shown = page_of(t, query, &list, page, cataloguer);
    shown.new = cataloguer.then(|| {
        let new = crate::authority_page::NEW;
        format!("{new}?nome={}", url_encode(shown.query.trim()))
    });
    for (row, uses) in shown.rows.iter_mut().zip(uses) {
        row.uses = uses.map(|uses| uses_text(t, uses));
    }
    if list.total() > 0 && exports(&state, &session) {
        let class = class_name(list.class);
        shown.export = Some(format!(
            "{EXPORT}?q={}&classe={class}",
            url_encode(&shown.query)
        ));
    }
    render(&shown)
}

/// What the record of each authority of `list` says its heading is for, while the library
/// shows it (item 84).
fn uses_of(
    state: &AppState,
    list: &AuthorityList,
) -> Result<Vec<Option<HeadingUse>>, CatalogReadError> {
    if !state.technical().show_heading_use().value {
        return Ok(Vec::new());
    }
    let named: Vec<LinkedAuthority> = list.rows.iter().map(|row| row.authority).collect();
    let said = state.inner.staff_ports.authorities.heading_uses(&named)?;
    let of = |authority: &LinkedAuthority| {
        let found = said.iter().find(|(named, _)| named == authority);
        found.map(|(_, uses)| *uses)
    };
    Ok(named.iter().map(of).collect())
}

/// The page for `list`, page `page` of the search `query`.
fn page_of<'a>(
    t: &'a I18n,
    query: String,
    list: &AuthorityList,
    page: NonZeroUsize,
    cataloguer: bool,
) -> AuthorityListPage<'a> {
    let tab = |class: AuthorityClass, key: &str, count: u64| AuthorityTab {
        text: t.get_numbers(key, &[("count", count)]),
        href: address(&query, class, 1),
        current: class == list.class,
    };
    let total = list.total();
    let shown = u64::try_from(list.rows.len()).unwrap_or(u64::MAX);
    let first = u64::try_from((page.get() - 1).saturating_mul(LIST_PAGE))
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let status = if total == 0 {
        t.get_with("authority-list-none", "query", &query)
    } else if shown == 0 {
        t.get_numbers("authority-list-past", &[("total", total)])
    } else {
        t.get_numbers(
            "authority-list-count",
            &[
                ("first", first),
                ("last", first.saturating_add(shown - 1)),
                ("total", total),
            ],
        )
    };
    let previous = (page.get() > 1).then(|| address(&query, list.class, page.get() - 1));
    let next = (first.saturating_add(shown) <= total && shown > 0)
        .then(|| address(&query, list.class, page.get() + 1));
    AuthorityListPage {
        t,
        tabs: vec![
            tab(AuthorityClass::Agent, "authority-list-agents", list.agents),
            tab(
                AuthorityClass::Subject,
                "authority-list-subjects",
                list.subjects,
            ),
        ],
        class: (list.class == AuthorityClass::Subject).then_some(SUBJECTS),
        status,
        rows: list
            .rows
            .iter()
            .map(|row| row_of(t, row, cataloguer))
            .collect(),
        previous,
        next,
        new: None,
        export: None,
        query,
    }
}

/// The `classe` of a tab.
pub(crate) const fn class_name(class: AuthorityClass) -> &'static str {
    match class {
        AuthorityClass::Agent => AGENTS,
        AuthorityClass::Subject => SUBJECTS,
    }
}

/// The list's address for a search, a tab and a page (item 37).
pub(crate) fn address(query: &str, class: AuthorityClass, page: usize) -> String {
    let class = class_name(class);
    let address = format!("{PATH}?q={}&classe={class}", url_encode(query));
    if page > 1 {
        format!("{address}&pagina={page}")
    } else {
        address
    }
}

/// One row: its heading leads to the Works that name it, its History to cataloguers
/// (item 38).
fn row_of(t: &I18n, row: &ListedAuthority, cataloguer: bool) -> AuthorityRow {
    let (icon, class_key, facet) = match row.kind {
        UnlinkingKind::Agent(kind) => (agent_icon(kind), "staff-badge-agent", Facet::Author),
        UnlinkingKind::Subject(kind) => (subject_icon(kind), "staff-badge-subject", Facet::Subject),
    };
    let history = match row.authority {
        LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}/historico", id.0),
        LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}/historico", id.0),
    };
    AuthorityRow {
        icon,
        class: t.get(class_key),
        heading: row.heading.clone(),
        href: format!(
            "/equipe/acervo?f={}",
            url_encode(&format!("{}:{}", facet.name(), row.heading))
        ),
        works: t.get_numbers("authority-list-works", &[("count", row.works)]),
        also: (!row.variants.is_empty())
            .then(|| t.get_with("authority-list-also", "forms", &row.variants.join(" · "))),
        uses: None,
        page: cataloguer.then(|| crate::authority_page::address(row.authority)),
        history: cataloguer.then_some(history),
    }
}
