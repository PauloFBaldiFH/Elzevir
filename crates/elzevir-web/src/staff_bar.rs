// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff header (interface §22): one registry of search scopes and "New" entries, the
//! header drawn into every staff screen, and the search dispatch behind it.
//!
//! Features from later roadmaps join as registry entries once their screens exist; until then
//! they have no entry, so nothing on the page points to a screen that is not there.

use askama::Template;
use axum::body::{Body, HttpBody};
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::advanced_search::RowField;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    BarLink, BarScope, BarSearch, I18n, ScopeKind, StaffAdministration, StaffBar,
};

use crate::catalog::CatalogParams;
use crate::facets;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The catalog's scope, whose bar carries the advanced search's other rows and filters.
/// The Administration page, and the start of the addresses of the screens it lists.
const ADMINISTRATION: &str = "/equipe/admin";

const CATALOG_SCOPE: &str = "acervo";

/// The repository's scope: the catalog listing kept to Instances with a deposit
/// (docs/specs/repository/deposit.md, stage 5, item 15).
const REPOSITORY_SCOPE: &str = "repositorios";

/// The Repository scope with every deposit, whatever its state.
const REPOSITORY_LISTING: &str = "/equipe/acervo?f=deposit%3Aany";

/// Who may use an entry, judged on the server for the header and again for the dispatch.
type Allowed = fn(&AppState, &ActiveSession) -> bool;

/// One search scope: what the operator types and the screen that answers.
struct ScopeEntry {
    /// The value of `escopo`.
    key: &'static str,
    label_key: &'static str,
    hint_key: &'static str,
    icon: &'static str,
    tone: &'static str,
    /// Letter used with Alt (§22 item 6).
    shortcut: char,
    /// Path of the screen that answers and the query parameter it reads; `None` while the
    /// screen does not exist yet, so the scope shows as a disabled placeholder.
    target: Option<(&'static str, &'static str)>,
    /// Whether it acts on an Item instead of searching (the draft's "operations").
    operation: bool,
    allowed: Allowed,
}

/// One link of the header, the drawer or the home: a module, a tool or a "New" entry.
struct LinkEntry {
    label_key: &'static str,
    icon: &'static str,
    tone: &'static str,
    /// Where it goes; `None` while the screen does not exist yet (a placeholder).
    href: Option<&'static str>,
    allowed: Allowed,
}

const fn link(
    label_key: &'static str,
    icon: &'static str,
    tone: &'static str,
    href: Option<&'static str>,
    allowed: Allowed,
) -> LinkEntry {
    LinkEntry {
        label_key,
        icon,
        tone,
        href,
        allowed,
    }
}

/// The search scopes, in the order of the home-v11 draft.
const SCOPES: [ScopeEntry; 6] = [
    ScopeEntry {
        key: "leitores",
        label_key: "bar-scope-patrons",
        hint_key: "bar-hint-patrons",
        icon: "bar-patrons",
        tone: "patrons",
        shortcut: 'u',
        target: Some(("/equipe/leitores", "q")),
        operation: false,
        allowed: sees_patrons,
    },
    ScopeEntry {
        key: CATALOG_SCOPE,
        label_key: "bar-scope-catalog",
        hint_key: "bar-hint-catalog",
        icon: "bar-catalog",
        tone: "catalog",
        shortcut: 'c',
        target: Some(("/equipe/acervo", "q")),
        operation: false,
        allowed: any_staff,
    },
    ScopeEntry {
        key: "autoridades",
        label_key: "bar-scope-authorities",
        hint_key: "bar-hint-authorities",
        icon: "mod-authorities",
        tone: "catalog",
        shortcut: 'a',
        target: None,
        operation: false,
        allowed: any_staff,
    },
    ScopeEntry {
        key: REPOSITORY_SCOPE,
        label_key: "bar-scope-repositories",
        hint_key: "bar-hint-repositories",
        icon: "mod-repositories",
        // The repository is part of the catalog (§22 item 8).
        tone: "catalog",
        shortcut: 'p',
        // The catalog listing with a deposit filter (deposit.md, stage 5, item 15).
        target: Some(("/equipe/acervo", "q")),
        operation: false,
        allowed: repository_staff,
    },
    ScopeEntry {
        key: "devolucao",
        label_key: "bar-scope-checkin",
        hint_key: "bar-hint-checkin",
        icon: "bar-checkin",
        tone: "circulation",
        shortcut: 'd',
        // The desk opens with the barcode filled in, so the desk's branch is still chosen there.
        target: Some(("/equipe/circulacao/devolucao", "codigo")),
        operation: true,
        allowed: circulates,
    },
    ScopeEntry {
        key: "renovacao",
        label_key: "bar-scope-renewal",
        hint_key: "bar-hint-renewal",
        icon: "mod-renew",
        tone: "circulation",
        shortcut: 'r',
        target: None,
        operation: true,
        allowed: any_staff,
    },
];

/// The "New" menu, in the draft's order.
const NEW_ENTRIES: [LinkEntry; 5] = [
    link(
        "bar-new-record",
        "bar-catalog",
        "catalog",
        Some("/equipe/acervo/nova"),
        catalogues,
    ),
    link(
        "bar-new-patron",
        "bar-patrons",
        "patrons",
        Some("/equipe/leitores/novo"),
        manages_patrons,
    ),
    link(
        "bar-new-authority",
        "mod-authorities",
        "catalog",
        None,
        any_staff,
    ),
    // A deposit belongs to an Instance without one, so the entry opens the catalog with a
    // notice (deposit.md, stage 5, item 17).
    link(
        "bar-new-repository",
        "mod-repositories",
        "catalog",
        Some("/equipe/acervo?novo=deposito"),
        repository_staff,
    ),
    link(
        "bar-new-subscription",
        "mod-serials",
        "circulation",
        Some("/equipe/periodicos/assinaturas/nova"),
        creates_subscriptions,
    ),
];

/// The main modules of the home and the drawer, in the draft's order and tones.
const MODULES: [LinkEntry; 9] = [
    link(
        "module-circulation",
        "bar-circulation",
        "circulation",
        Some("/equipe/circulacao/devolucao"),
        circulates,
    ),
    link(
        "module-patrons",
        "bar-patrons",
        "patrons",
        Some("/equipe/leitores"),
        sees_patrons,
    ),
    link(
        "module-cataloguing",
        "bar-catalog",
        "catalog",
        Some("/equipe/acervo"),
        any_staff,
    ),
    link(
        "module-authorities",
        "mod-authorities",
        "catalog",
        None,
        any_staff,
    ),
    // One Repositories module (§22 item 11), leading to the Repository scope of the
    // catalog (deposit.md, stage 5, item 17).
    link(
        "module-repositories",
        "mod-repositories",
        "catalog",
        Some(REPOSITORY_LISTING),
        repository_staff,
    ),
    link(
        "module-serials",
        "mod-serials",
        "circulation",
        None,
        any_staff,
    ),
    link(
        "module-reports",
        "mod-reports",
        "admin",
        Some("/equipe/relatorios"),
        has_reports,
    ),
    link("module-tools", "mod-tools", "admin", None, any_staff),
    link(
        "module-administration",
        "mod-rules",
        "admin",
        Some(ADMINISTRATION),
        opens_administration,
    ),
];

/// Screens that exist today, listed in the drawer under the modules until each module page
/// gathers its own.
const TOOLS: [LinkEntry; 37] = [
    link(
        "import-authority-review",
        "mod-import",
        "catalog",
        Some("/equipe/importar/autoridades"),
        imports,
    ),
    link(
        "import-patron-review",
        "mod-import",
        "patrons",
        Some("/equipe/importar/leitores"),
        patron_imports,
    ),
    link(
        "tool-patron-sheet",
        "mod-import",
        "patrons",
        Some("/equipe/leitores/planilha"),
        manages_patrons,
    ),
    link(
        "tool-import",
        "mod-import",
        "catalog",
        Some("/equipe/acervo/importar"),
        imports,
    ),
    link(
        "tool-inventory",
        "mod-tools",
        "catalog",
        Some("/equipe/acervo/inventario"),
        catalogues,
    ),
    link(
        "tool-item-batches",
        "mod-tools",
        "catalog",
        Some("/equipe/acervo/exemplares/lote"),
        catalogues,
    ),
    link(
        "tool-library-lists",
        "mod-tools",
        "catalog",
        Some("/equipe/listas"),
        crate::library_lists::keeps_library_lists,
    ),
    link(
        "tool-labels-cards",
        "mod-tools",
        "catalog",
        Some("/equipe/etiquetas"),
        crate::print_adjustments::keeps_print_settings,
    ),
    link(
        "tool-authority-duplicates",
        "mod-tools",
        "catalog",
        Some("/equipe/acervo/autoridades/duplicadas"),
        catalogues,
    ),
    link(
        "tool-authority-unused",
        "mod-tools",
        "catalog",
        Some("/equipe/acervo/autoridades/sem-uso"),
        catalogues,
    ),
    link(
        "tool-authority-linking",
        "mod-tools",
        "catalog",
        Some("/equipe/acervo/autoridades/ligar"),
        catalogues,
    ),
    link(
        "tool-holds-to-pull",
        "mod-holds",
        "circulation",
        Some("/equipe/circulacao/separar"),
        circulates,
    ),
    link(
        "tool-holds-waiting",
        "mod-holds",
        "circulation",
        Some(crate::waiting_holds::PATH),
        waits_holds,
    ),
    link(
        "tool-printed-notices",
        "mod-notices",
        "circulation",
        Some("/equipe/circulacao/avisos"),
        circulates,
    ),
    link(
        "tool-registries",
        "mod-registries",
        "admin",
        Some("/equipe/admin/cadastros"),
        catalogues,
    ),
    link(
        "tool-rules",
        "mod-admin",
        "admin",
        Some("/equipe/admin/regras"),
        administers,
    ),
    link(
        "tool-koha-switch",
        "mod-import",
        "admin",
        Some(crate::koha_switch::PATH),
        administers,
    ),
    link(
        "tool-notices",
        "mod-bell",
        "admin",
        Some("/equipe/admin/avisos"),
        administers,
    ),
    link(
        "tool-calendar",
        "mod-calendar",
        "admin",
        Some("/equipe/admin/calendario"),
        administers,
    ),
    link(
        "tool-appearance",
        "mod-appearance",
        "admin",
        Some("/equipe/admin/aparencia"),
        sets_appearance,
    ),
    link(
        "ai-settings-title",
        "tool-ai",
        "admin",
        Some("/equipe/admin/ia"),
        crate::ai_settings::offered,
    ),
    link(
        "tool-catalog-settings",
        "mod-admin",
        "admin",
        Some("/equipe/admin/catalogo"),
        crate::catalog_settings::offered,
    ),
    link(
        "tool-contents",
        "mod-news",
        "admin",
        Some("/equipe/conteudo"),
        writes_contents,
    ),
    link(
        "tool-subscriptions",
        "mod-serials",
        "circulation",
        Some("/equipe/periodicos/assinaturas"),
        crate::serials::subscriptions::sees_subscriptions,
    ),
    link(
        "tool-serial-frequencies",
        "mod-serials",
        "circulation",
        Some("/equipe/periodicos/frequencias"),
        sets_serials,
    ),
    link(
        "tool-serial-patterns",
        "mod-serials",
        "circulation",
        Some("/equipe/periodicos/padroes"),
        sets_serials,
    ),
    link(
        "tool-serial-claims",
        "mod-serials",
        "circulation",
        Some("/equipe/periodicos/reclamacoes"),
        crate::serials::claims::claims_issues,
    ),
    link(
        "tool-serial-expiry",
        "mod-serials",
        "circulation",
        Some(crate::serials::expiry::WORKLIST),
        crate::serials::expiry::checks_expiry,
    ),
    link(
        "tool-suggestions",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/sugestoes"),
        works_suggestions,
    ),
    link(
        "tool-suggestion-reasons",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/motivos"),
        works_suggestions,
    ),
    link(
        "tool-currencies",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/moedas"),
        crate::currencies::keeps_currencies,
    ),
    link(
        "tool-vendors",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/fornecedores"),
        crate::vendors::keeps_vendors,
    ),
    link(
        "tool-baskets",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/cestas"),
        crate::baskets::keeps_baskets,
    ),
    link(
        "tool-invoices",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/notas-fiscais"),
        crate::invoices::keeps_invoices,
    ),
    link(
        "tool-late-orders",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/pedidos-atrasados"),
        crate::late_orders::checks_late_orders,
    ),
    link(
        "tool-budgets",
        "mod-acquisitions",
        "circulation",
        Some("/equipe/aquisicao/orcamentos"),
        crate::budgets::keeps_budgets,
    ),
    link(
        "tool-staff-profiles",
        "mod-admin",
        "admin",
        Some("/equipe/admin/perfis"),
        manages_staff,
    ),
];

fn any_staff(_: &AppState, _: &ActiveSession) -> bool {
    true
}

fn has_reports(state: &AppState, _: &ActiveSession) -> bool {
    state.reports.is_some()
}

fn sees_patrons(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && (session.identity.can(Permission::Circulation)
            || session.identity.can(Permission::Patrons))
}

fn circulates(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && state.loans.is_some()
        && session.identity.can(Permission::Circulation)
}

fn waits_holds(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && state.loans.is_some()
        && crate::waiting_holds::sees_waiting_holds(session)
}

fn catalogues(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::Cataloguing)
}

fn repository_staff(state: &AppState, session: &ActiveSession) -> bool {
    state.desk.is_some() && catalogues(state, session)
}

fn imports(state: &AppState, session: &ActiveSession) -> bool {
    state.imports.is_some() && session.identity.can(Permission::Cataloguing)
}

fn patron_imports(state: &AppState, session: &ActiveSession) -> bool {
    state.imports.is_some() && session.identity.can(Permission::Patrons)
}

fn manages_staff(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::StaffAccounts)
}

fn writes_contents(state: &AppState, session: &ActiveSession) -> bool {
    state.contents.is_some() && session.identity.can(Permission::NewsAndPages)
}

/// Whether the operator may work the purchase suggestions (suggestions.md, item 23).
pub(crate) fn works_suggestions(state: &AppState, session: &ActiveSession) -> bool {
    state.suggestions.is_some() && session.identity.can(Permission::PurchaseSuggestions)
}

fn administers(_: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::Administration)
}

/// Whether the Administration page has anything for this operator (§22 item 17).
fn opens_administration(state: &AppState, session: &ActiveSession) -> bool {
    !administration_links(state, session).is_empty()
}

/// The registry's screens under the Administration address that this operator may use, in
/// registry order.
fn administration_links(state: &AppState, session: &ActiveSession) -> Vec<BarLink> {
    links(&TOOLS, state, session)
        .into_iter()
        .filter(|link| {
            link.href
                .and_then(|href| href.strip_prefix(ADMINISTRATION))
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .collect()
}

/// `GET /equipe/admin`: the Administration page, with the administration screens this
/// operator may use (§22 item 17).
pub(crate) async fn administration(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let screens = administration_links(&state, &session);
    if screens.is_empty() {
        return crate::refusal::lacking(&session, |session| opens_administration(&state, session));
    }
    render(&StaffAdministration {
        t: &state.inner.i18n,
        screens,
    })
}

fn creates_subscriptions(state: &AppState, session: &ActiveSession) -> bool {
    state.subscriptions.is_some()
        && state.serials.is_some()
        && session.identity.can(Permission::CreateSubscriptions)
}

fn sets_appearance(state: &AppState, session: &ActiveSession) -> bool {
    state.appearance.is_some() && session.identity.can(Permission::Administration)
}

fn sets_serials(state: &AppState, session: &ActiveSession) -> bool {
    state.serials.is_some() && session.identity.can(Permission::SerialSettings)
}

fn manages_patrons(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some() && session.identity.can(Permission::Patrons)
}

/// The entries this operator may use, as the templates draw them. Placeholders are open to
/// everyone, since they lead nowhere yet.
fn links(entries: &[LinkEntry], state: &AppState, session: &ActiveSession) -> Vec<BarLink> {
    entries
        .iter()
        .filter(|entry| (entry.allowed)(state, session))
        .map(|entry| BarLink {
            label_key: entry.label_key,
            icon: entry.icon,
            tone: entry.tone,
            href: entry.href,
        })
        .collect()
}

/// The modules of the staff home for this operator (§22 item 11).
pub(crate) fn home_modules(state: &AppState, session: &ActiveSession) -> Vec<BarLink> {
    links(&MODULES, state, session)
}

/// What the registry knows about a screen this operator may not use.
pub(crate) struct RefusedScreen {
    /// The Fluent key of the screen's name.
    pub(crate) label_key: &'static str,
    /// The permissions that, added alone to the operator's own, make the entry appear;
    /// empty when no single permission does.
    pub(crate) opened_by: Vec<Permission>,
}

/// The registry entry whose address covers `path`, when this operator may not use it: the
/// refusal page names the permission from the same test that hides the entry, so the page
/// and the menu cannot disagree (docs/specs/operations/staff-profiles.md, item 28). `None`
/// when no entry covers the path or the operator does see the entry.
pub(crate) fn screen_at(
    state: &AppState,
    session: &ActiveSession,
    path: &str,
) -> Option<RefusedScreen> {
    let scopes = SCOPES.iter().filter_map(|entry| {
        entry
            .target
            .map(|(href, _)| (href, entry.label_key, entry.allowed))
    });
    let links = [&NEW_ENTRIES[..], &MODULES[..], &TOOLS[..]]
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            entry
                .href
                .map(|href| (href, entry.label_key, entry.allowed))
        });
    let (_, label_key, allowed) = scopes
        .chain(links)
        .map(|(href, label_key, allowed)| {
            let address = href.split_once('?').map_or(href, |(address, _)| address);
            (address, label_key, allowed)
        })
        .filter(|(address, _, _)| {
            path.strip_prefix(address)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        // The longest address is the closest screen; of equals, the first in the registry.
        .rev()
        .max_by_key(|(address, _, _)| address.len())?;
    if allowed(state, session) {
        return None;
    }
    let opened_by = crate::refusal::opened_by(session, |session| allowed(state, session));
    Some(RefusedScreen {
        label_key,
        opened_by,
    })
}

/// The last value of the parameter `name`, empty when absent.
fn last(pairs: &[(String, String)], name: &str) -> String {
    pairs
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map_or_else(String::new, |(_, value)| value.clone())
}

/// On the catalog the bar is row 1 of the advanced search: its text, its field when not
/// "any", and the rest of the search as hidden fields (advanced-search.md, items 12 and 14).
fn catalog_search(pairs: &[(String, String)], t: &I18n) -> BarSearch {
    let catalog = CatalogParams::from_pairs(pairs);
    let asked = catalog.listing();
    let first = &asked.rows.first;
    BarSearch {
        query: first.text.clone(),
        field: (first.field != RowField::Any)
            .then(|| t.get_with("bar-field", "field", &t.get(facets::field_key(first.field)))),
        kept: asked.kept(),
    }
}

/// `GET /equipe/barra?escopo=`: the header fragment, with only what this operator may use.
pub(crate) async fn bar(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    render(&header_of(&state, &session, &pairs))
}

/// The header of this operator for the parameters of the header's address.
fn header_of<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    pairs: &[(String, String)],
) -> StaffBar<'a> {
    let escopo = last(pairs, "escopo");
    let permitted: Vec<&ScopeEntry> = SCOPES
        .iter()
        .filter(|entry| (entry.allowed)(state, session))
        .collect();
    // A screen without a scope of its own, or with one this operator lacks, starts on the
    // first permitted scope that works (§22 item 7).
    let chosen = permitted
        .iter()
        .filter(|entry| entry.target.is_some())
        .find(|entry| entry.key == escopo)
        .or_else(|| permitted.iter().find(|entry| entry.target.is_some()))
        .map(|entry| entry.key);
    let mut after_search = false;
    let scopes: Vec<BarScope> = permitted
        .into_iter()
        .map(|entry| {
            let kind = match (entry.operation, after_search) {
                (false, _) => ScopeKind::Search,
                (true, true) => ScopeKind::FirstOperation,
                (true, false) => ScopeKind::Operation,
            };
            after_search = !entry.operation;
            BarScope {
                key: entry.key,
                label_key: entry.label_key,
                hint_key: entry.hint_key,
                icon: entry.icon,
                tone: entry.tone,
                shortcut: entry.shortcut,
                selected: Some(entry.key) == chosen,
                ready: entry.target.is_some(),
                kind,
            }
        })
        .collect();
    StaffBar {
        t: &state.inner.i18n,
        login: &session.identity.login,
        csrf: &session.csrf,
        scopes,
        new_entries: links(&NEW_ENTRIES, state, session),
        modules: links(&MODULES, state, session),
        tools: links(&TOOLS, state, session),
        search: if chosen == Some(CATALOG_SCOPE) || chosen == Some(REPOSITORY_SCOPE) {
            catalog_search(pairs, &state.inner.i18n)
        } else {
            BarSearch::default()
        },
        focused: last(pairs, "foco") == "1",
        lists: crate::library_lists::keeps_library_lists(state, session),
    }
}

/// How the short header of `staff_base.html` opens, up to the parameters of its address.
const SHORT_HEADER_OPEN: &str =
    r#"<header class="topbar staff-bar" id="staff-bar" hx-get="/equipe/barra?"#;

/// How the short header ends.
const SHORT_HEADER_CLOSE: &str = "</header>";

/// Around every route: a staff page leaves the server with its full header already in
/// place of the short one, so the header does not change a moment after the page shows
/// (interface §22 item 15). Anything else passes untouched.
pub(crate) async fn draw_header(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers().clone();
    let response = next.run(request).await;
    let is_page = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/html"));
    // A streamed answer has no known size and is never a staff page.
    if !is_page || response.body().size_hint().exact().is_none() {
        return response;
    }
    let Some(session) = current_session(&state, &headers) else {
        return response;
    };
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let drawn = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|page| with_header(page, &state, &session));
    let Some(page) = drawn else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    // The page changed size; the server states the new one.
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(page))
}

/// `page` with the operator's header in place of the short one; `None` when the page has
/// no short header or the header cannot be drawn, and the page then goes out as it is.
fn with_header(page: &str, state: &AppState, session: &ActiveSession) -> Option<String> {
    let start = page.find(SHORT_HEADER_OPEN)?;
    let query_start = start + SHORT_HEADER_OPEN.len();
    let query = page.get(query_start..)?;
    let query = query.get(..query.find('"')?)?;
    let after_query = page.get(query_start + query.len()..)?;
    let end = query_start
        + query.len()
        + after_query.find(SHORT_HEADER_CLOSE)?
        + SHORT_HEADER_CLOSE.len();
    let pairs: Vec<(String, String)> = serde_urlencoded::from_str(&unescaped(query)).ok()?;
    let header = header_of(state, session, &pairs).render().ok()?;
    let mut drawn = String::with_capacity(page.len() + header.len());
    drawn.push_str(page.get(..start)?);
    drawn.push_str(&header);
    drawn.push_str(page.get(end..)?);
    Some(drawn)
}

/// An attribute value as the template wrote it, with its character references read back.
fn unescaped(value: &str) -> String {
    value
        .replace("&#60;", "<")
        .replace("&#62;", ">")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&#38;", "&")
}

/// `GET /equipe/busca?escopo=&q=`: sends the search to the screen of its scope. An unknown
/// scope is a bad request; a scope this operator may not use is refused.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let escopo = last(&pairs, "escopo");
    let query = last(&pairs, "q");
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(entry) = SCOPES.iter().find(|entry| entry.key == escopo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !(entry.allowed)(&state, &session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // A placeholder scope has no screen yet.
    let Some((target, parameter)) = entry.target else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // On the catalog the bar is row 1 of the advanced search and carries the rest of it
    // (docs/specs/catalog/advanced-search.md, items 12 and 17). The Repository scope is the
    // same listing with a deposit filter, which the Catalog scope drops (deposit.md,
    // stage 5, item 15).
    if entry.key == CATALOG_SCOPE || entry.key == REPOSITORY_SCOPE {
        let pairs = scoped(pairs, entry.key == REPOSITORY_SCOPE);
        let catalog = CatalogParams::from_pairs(&pairs);
        let asked = catalog.listing();
        if !asked.kept().is_empty() {
            return Redirect::to(&asked.url()).into_response();
        }
    }
    let query = query.trim();
    if query.is_empty() {
        return Redirect::to(target).into_response();
    }
    Redirect::to(&format!("{target}?{parameter}={}", query_value(query))).into_response()
}

/// The search's parameters for the catalog listing: in the Repository scope with a deposit
/// filter, `any` unless it names one; in the Catalog scope without one.
fn scoped(mut pairs: Vec<(String, String)>, repository: bool) -> Vec<(String, String)> {
    let deposit = |(name, value): &(String, String)| {
        name == facets::FILTER_PARAM && value.starts_with("deposit:")
    };
    if !repository {
        pairs.retain(|pair| !deposit(pair));
    } else if !pairs.iter().any(deposit) {
        pairs.push((
            facets::FILTER_PARAM.to_owned(),
            format!("deposit:{}", elzevir_app::search::ANY_DEPOSIT),
        ));
    }
    pairs
}

/// `value` percent-encoded for a query string: everything but the unreserved characters of
/// RFC 3986 is escaped, so the redirect can never carry a second parameter or a header break.
pub(crate) fn query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            for digit in [byte >> 4, byte & 0x0F] {
                encoded
                    .extend(char::from_digit(u32::from(digit), 16).map(|c| c.to_ascii_uppercase()));
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_keys_and_shortcuts_are_unique_and_not_reserved() {
        // N opens "New" and K the advanced search; I and L stay reserved for the AI and
        // Lists tools of the draft.
        let reserved = ['i', 'k', 'l', 'n'];
        for (index, entry) in SCOPES.iter().enumerate() {
            assert!(!reserved.contains(&entry.shortcut), "{}", entry.key);
            for other in &SCOPES[index + 1..] {
                assert_ne!(entry.key, other.key);
                assert_ne!(entry.shortcut, other.shortcut);
            }
        }
    }

    #[test]
    fn each_module_appears_once_and_the_repository_keeps_the_catalog_tone() {
        for (index, entry) in MODULES.iter().enumerate() {
            for other in &MODULES[index + 1..] {
                assert_ne!(entry.label_key, other.label_key);
                assert_ne!(entry.icon, other.icon, "{}", entry.label_key);
            }
        }
        let tones = SCOPES
            .iter()
            .filter(|entry| entry.icon == "mod-repositories")
            .map(|entry| entry.tone)
            .chain(
                MODULES
                    .iter()
                    .chain(&NEW_ENTRIES)
                    .filter(|entry| entry.icon == "mod-repositories")
                    .map(|entry| entry.tone),
            )
            .collect::<Vec<_>>();
        assert_eq!(tones, ["catalog"; 3]);
    }

    /// Every address and shortcut the header offers, in registry order: the registry may move
    /// or grow, but an approved address or shortcut does not change (W1-5a).
    #[test]
    fn addresses_and_shortcuts_do_not_change() {
        use std::fmt::Write as _;
        let mut out = String::new();
        for scope in &SCOPES {
            let target = scope
                .target
                .map_or_else(|| "(none)".to_owned(), |(path, name)| format!("{path}?{name}="));
            writeln!(
                out,
                "scope {} {} Alt+{} {} {} {} {target}{}",
                scope.key,
                scope.label_key,
                scope.shortcut,
                scope.icon,
                scope.tone,
                scope.hint_key,
                if scope.operation { " operation" } else { "" }
            )
            .unwrap();
        }
        for (list, entries) in [
            ("new", &NEW_ENTRIES[..]),
            ("module", &MODULES[..]),
            ("tool", &TOOLS[..]),
        ] {
            for entry in entries {
                writeln!(
                    out,
                    "{list} {} {} {} {}",
                    entry.label_key,
                    entry.icon,
                    entry.tone,
                    entry.href.unwrap_or("(none)")
                )
                .unwrap();
            }
        }
        insta::assert_snapshot!(out);
    }

    #[test]
    fn query_values_are_escaped() {
        assert_eq!(query_value("Dom Casmurro"), "Dom%20Casmurro");
        assert_eq!(query_value("a&escopo=x\r\n"), "a%26escopo%3Dx%0D%0A");
        assert_eq!(query_value("ção"), "%C3%A7%C3%A3o");
        assert_eq!(query_value("978-85_x.~"), "978-85_x.~");
    }
}
