// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog only for who signed in, and the OPAC without patron accounts
//! (docs/specs/opac/closed-catalog.md).

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use elzevir_domain::opac_policy::LibraryNetworks;
use elzevir_web_templates::{NotOffered, OpacNotOffered, PortalOffers};

use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::staff::current_session;
use crate::{AppState, render};

/// The reading lists of the courses, in the pages and in the API.
const READING_LISTS: [&str; 2] = ["/bibliografias", "/api/v1/reading-lists"];

/// What answers without a sign-in while the catalog is closed (item 3). Any other address
/// is closed, so that a new page is closed until somebody decides otherwise.
const OPEN: [&str; 11] = [
    // Each asks for its own sign-in, session, token or key.
    "/equipe",
    "/conta",
    "/api/v1/patron",
    "/api/v1/reports",
    // The contract of the API, which holds nothing of the library.
    "/api/v1/openapi.json",
    // What the pages above load, and the language they are read in.
    "/static",
    "/media",
    "/idioma",
    // Whoever receives a discharge checks that it is genuine.
    "/nada-consta",
    // The systems of the partner libraries answer what they were asked for.
    "/iso18626",
    "/robots.txt",
];

/// The addresses for programs, which have no page to show a sign-in on.
const PROGRAMS: [&str; 3] = ["/api", "/oai", "/sru"];

/// The accounts of patrons, on the pages and in the API.
const ACCOUNTS: [&str; 2] = ["/conta", "/api/v1/patron"];

/// Whether `path` is one of `areas` or inside it.
fn within(path: &str, areas: &[&str]) -> bool {
    areas.iter().any(|area| {
        path.strip_prefix(area)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Whether `address`, which may carry a query, is a page of the catalog: one the sign-in
/// leads back to (item 4).
pub(crate) fn is_catalog_page(address: &str) -> bool {
    let path = address.split('?').next().unwrap_or_default();
    path.starts_with('/')
        && !path.starts_with("//")
        && !within(path, &OPEN)
        && !within(path, &PROGRAMS)
}

/// Whether `path` is the library's own privacy policy, when it is written as a page of the
/// OPAC: people read it before they have an account (item 3).
pub(crate) fn is_policy(state: &AppState, path: &str) -> bool {
    let Some(url) = state.inner.config.policy_url.as_deref() else {
        return false;
    };
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    path.starts_with("/page/")
        && after_scheme
            .find('/')
            .and_then(|start| after_scheme.get(start..))
            .is_some_and(|own| own.split(['?', '#']).next() == Some(path))
}

/// Whether the request comes from who signed in: a patron, a staff member, or a program
/// with a patron's token (item 2).
fn signed_in(state: &AppState, headers: &HeaderMap, path: &str) -> bool {
    if within(path, &["/api"]) {
        // The API reads no cookie (docs/specs/opac/api.md, item 1).
        return state.has_accounts() && crate::api::bearer(state, headers).is_some();
    }
    (state.has_accounts() && current_patron(state, headers).is_some())
        || current_session(state, headers).is_some()
}

/// The answer to who did not sign in (item 4).
fn refused(request: &Request) -> Response {
    let path = request.uri().path();
    if within(path, &["/api"]) {
        return no_store(crate::api::unauthorized());
    }
    let headers = request.headers();
    let reads_pages = headers
        .get(header::ACCEPT)
        .and_then(|accept| accept.to_str().ok())
        .is_some_and(|accept| accept.contains("text/html"));
    let asks = matches!(*request.method(), Method::GET | Method::HEAD);
    if asks && reads_pages && !within(path, &PROGRAMS) {
        let address = request
            .uri()
            .path_and_query()
            .map_or(path, axum::http::uri::PathAndQuery::as_str);
        return no_store(sign_in_then(address));
    }
    let mut response = no_store(
        (
            StatusCode::FORBIDDEN,
            "the catalog is only for who signed in",
        )
            .into_response(),
    );
    if headers.contains_key("hx-request") {
        // Part of a page whose session ended: the browser goes to the sign-in.
        response
            .headers_mut()
            .insert("hx-redirect", HeaderValue::from_static("/conta/entrar"));
    }
    response
}

/// The answer of the accounts while the OPAC has none (item 10).
fn no_accounts(state: &AppState, path: &str) -> Response {
    if within(path, &["/api"]) {
        return no_store(crate::api::error(StatusCode::NOT_FOUND, "not_found"));
    }
    not_offered(state, NotOffered::Accounts)
}

/// The page that says the library does not offer this on the OPAC.
fn not_offered(state: &AppState, what: NotOffered) -> Response {
    let mut response = render(&OpacNotOffered {
        t: &state.inner.i18n,
        what,
    })
    .into_response();
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::NOT_FOUND;
    }
    no_store(response)
}

/// Keeps an answer of a closed catalog out of shared caches, and has the browser ask again
/// each time, so that nothing stays readable after signing out (item 6).
fn keep_from_others(mut response: Response) -> Response {
    let headers = response.headers_mut();
    let kept_nowhere = headers
        .get(header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("no-store"));
    if !kept_nowhere {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-cache"),
        );
    }
    response
}

/// Lets in only who signed in while the catalog is closed, and answers for the accounts the
/// OPAC does not have. A choice that cannot be read lets nobody into the catalog.
///
/// Koha: `C4::Auth::get_template_and_user`, with `authnotrequired` from `OpacPublic`
pub(crate) async fn gate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    // Only the gate says who is in the library.
    request.headers_mut().remove(IN_LIBRARY);
    request.headers_mut().remove(SEES_HIDDEN);
    let path = request.uri().path();
    if within(path, &["/static"]) {
        return next.run(request).await;
    }
    let policy = match crate::policy_in_force::read_opac(&state).await {
        Ok(policy) => policy,
        Err(_) if within(path, &["/equipe"]) => return next.run(request).await,
        Err(status) => return status.into_response(),
    };
    // A library that takes no suggestions shows and hears none (suggestions.md, item 4).
    let suggestions = state.suggestions.is_some() && policy.purchase_suggestions().value;
    let offers = PortalOffers {
        public_catalog: policy.public_catalog().value,
        accounts: policy.patron_accounts().value,
        renewals: policy.renewals().value,
        holds: policy.hold_requests().value,
        suggestions,
        others_suggestions: suggestions && policy.others_suggestions().value,
        visitor_suggestions: suggestions && policy.visitor_suggestions().value,
        sign_in_with: policy.sign_in_with().value,
        reading_lists: policy.public_reading_lists().value,
        reading_list_instructors: policy.reading_list_instructors().value,
        password_reset: policy.password_reset().value,
        list_sharing: policy.list_sharing().value,
        self_registration: policy.self_registration().value,
        verify_registration: policy.self_registration_verify().value,
        registration_category: policy.registration_category_marked(),
        copies_show: policy.copies_show().value,
        hidden_notes: policy.hidden_notes().value,
        author_information: policy.author_information().value,
        branch_facets: policy.branch_facets().value,
        results_show: policy.results_show().value,
        place_looks_at: policy.place_looks_at().value,
        own_branch_first: policy.own_branch_first().value,
        branch_pages: policy.branch_pages().value,
        branch_link: policy.links_branch_pages(),
        news_of_any_branch: policy.news_of_any_branch().value,
    };
    state.inner.i18n.set_portal(offers);
    let order = policy.opac_search_order().value as u8;
    let starts = &state.inner.opac_search_order;
    starts.store(order, std::sync::atomic::Ordering::Relaxed);
    let in_library = comes_from(&policy.library_networks().value, &request);
    if in_library {
        let mark = HeaderValue::from_static("1");
        request.headers_mut().insert(IN_LIBRARY, mark);
    }
    if comes_from(&policy.hidden_records_networks().value, &request) {
        let mark = HeaderValue::from_static("1");
        request.headers_mut().insert(SEES_HIDDEN, mark);
    }
    let path = request.uri().path();
    if within(path, &["/media"]) {
        return next.run(request).await;
    }
    if !offers.accounts && within(path, &ACCOUNTS) {
        return no_accounts(&state, path);
    }
    if !offers.holds && within(path, &["/conta/reservar"]) {
        return not_offered(&state, NotOffered::Holds);
    }
    // Reading lists the library shows only to who signed in
    // (docs/specs/circulation/course-reserves.md, item 26c).
    let list_kept = !offers.reading_lists && within(path, &READING_LISTS);
    let open = offers.public_catalog && !list_kept;
    if open || within(path, &OPEN) || is_policy(&state, path) {
        return next.run(request).await;
    }
    // The page only for who signed in is read there too; any other page is still closed,
    // which the page itself answers.
    let restricted = in_library && within(path, &["/page", KOHA_RESTRICTED_PAGE]);
    if restricted || signed_in(&state, request.headers(), path) {
        return keep_from_others(next.run(request).await);
    }
    refused(&request)
}

/// Marks, inside the server only, a request from a computer of the library.
const IN_LIBRARY: HeaderName = HeaderName::from_static("x-elzevir-in-library");

/// Marks, inside the server only, a request from a computer where the library shows the
/// records hidden by their own flag.
const SEES_HIDDEN: HeaderName = HeaderName::from_static("x-elzevir-sees-hidden");

/// Koha's address of its page for who signed in or is in the library.
pub(crate) const KOHA_RESTRICTED_PAGE: &str = "/cgi-bin/koha/opac-restrictedpage.pl";

/// Whether this request comes from a computer of the library
/// (docs/specs/opac/restricted-pages.md, item 7).
pub(crate) fn in_library(headers: &HeaderMap) -> bool {
    headers.contains_key(IN_LIBRARY)
}

/// Whether this request comes from a computer where the library shows the records hidden by
/// their own flag (docs/specs/catalog/opac-visibility.md, item 31).
///
/// Koha: `C4::Output::redirect_if_opac_suppressed`, with `OpacSuppressionByIPRange`
pub(crate) fn sees_hidden_records(headers: &HeaderMap) -> bool {
    headers.contains_key(SEES_HIDDEN)
}

/// Whether the catalog is closed to this reader: only for who signed in, and nobody did.
pub(crate) fn closed_to(state: &AppState, headers: &HeaderMap) -> bool {
    !state.inner.i18n.portal().public_catalog && !signed_in(state, headers, "/")
}

/// Whether the computer that sent `request` is on one of `networks`. Behind another server
/// that passes the visits on, the address is that server's and not the visitor's, so nobody
/// is taken for being in the library (item 10).
///
/// Koha: `opac/opac-restrictedpage.pl`, which compares `REMOTE_ADDR`
fn comes_from(networks: &LibraryNetworks, request: &Request) -> bool {
    !passed_on(request.headers())
        && request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .is_some_and(|peer| networks.has(peer.0.ip()))
}

/// Whether another server says that it passes this visit on.
pub(crate) fn passed_on(headers: &HeaderMap) -> bool {
    [header::FORWARDED, header::VIA]
        .iter()
        .any(|name| headers.contains_key(name))
        || headers.contains_key("x-forwarded-for")
        || headers.contains_key("x-real-ip")
}

impl AppState {
    /// Whether patrons sign in on this OPAC: the server keeps their accounts and the library
    /// did not choose an OPAC without them (item 9).
    pub(crate) fn has_accounts(&self) -> bool {
        self.accounts.is_some() && self.inner.i18n.portal().accounts
    }

    /// Whether they place holds there (docs/specs/opac/patron-account.md, item 23d).
    pub(crate) fn takes_holds(&self) -> bool {
        self.has_accounts() && self.loans.is_some() && self.inner.i18n.portal().holds
    }
}

#[cfg(test)]
mod tests {
    use super::{OPEN, is_catalog_page, within};

    #[test]
    fn what_is_not_named_is_closed() {
        for path in [
            "/",
            "/search",
            "/record/1",
            "/capa/1",
            "/listas/2",
            "/sitemap.xml",
            "/oai",
            "/sru",
            "/api/v1/search",
            "/api/v1/instances/1",
            "/bibframe/instances/1",
            "/contas",
            "/a-new-page",
        ] {
            assert!(!within(path, &OPEN), "{path}");
        }
        for path in ["/equipe", "/conta/entrar", "/api/v1/patron/tokens"] {
            assert!(within(path, &OPEN), "{path}");
        }
    }

    #[test]
    fn the_sign_in_leads_back_to_pages_and_not_to_programs() {
        for page in ["/", "/search?q=/oai", "/record/7", "/page/horarios"] {
            assert!(is_catalog_page(page), "{page}");
        }
        for other in [
            "",
            "search",
            "//example.org",
            "/oai?verb=Identify",
            "/equipe",
        ] {
            assert!(!is_catalog_page(other), "{other}");
        }
    }
}
