// SPDX-License-Identifier: GPL-3.0-or-later
//! The OPAC closed for maintenance (docs/specs/opac/maintenance.md): while the library
//! keeps it so, every page for readers answers with one page that says it.

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use elzevir_app::staff::Permission;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_web_templates::{OpacMaintenance, PendingChip};

use crate::session::ActiveSession;
use crate::{AppState, render};

/// When a crawler may come back, in seconds. Nobody knows when the library opens the OPAC
/// again, so it is only a sign that the closing is temporary.
const RETRY_SECONDS: HeaderValue = HeaderValue::from_static("3600");

/// What stays open (item 2): the staff interface, what its pages load, the choice of
/// language, and what programs use.
const OPEN: [&str; 9] = [
    "/equipe",
    "/static",
    "/media",
    "/capa",
    "/idioma",
    "/api",
    "/oai",
    "/sru",
    "/iso18626",
];

/// Whether `path` is a page for readers.
fn for_readers(path: &str) -> bool {
    !OPEN.iter().any(|open| {
        path.strip_prefix(open)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Whether the library keeps the OPAC closed. A choice that cannot be read leaves it open:
/// each page then answers for itself.
async fn closed(state: &AppState) -> bool {
    crate::policy_in_force::read_opac(state)
        .await
        .is_ok_and(|policy| policy.maintenance().value)
}

/// Answers a page for readers with the maintenance page while the OPAC is closed.
///
/// Koha: `C4::Auth::_version_check` (`OpacMaintenance`), which sends the reader to
/// `opac/maintenance.pl`, answered with 200.
pub(crate) async fn gate(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if !for_readers(request.uri().path()) || !closed(&state).await {
        return next.run(request).await;
    }
    let mut response = render(&OpacMaintenance {
        t: &state.inner.i18n,
    })
    .into_response();
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    }
    response.extensions_mut().insert(crate::refusal::OnPurpose);
    let headers = response.headers_mut();
    headers.insert(header::RETRY_AFTER, RETRY_SECONDS);
    // The page goes the moment the library opens the OPAC again.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The reminder on the staff home, for who can open the OPAC again (item 5).
pub(crate) async fn home_chip(state: &AppState, session: &ActiveSession) -> Option<PendingChip> {
    if !session.identity.can(Permission::System) || !closed(state).await {
        return None;
    }
    Some(PendingChip {
        module: "hub-administration",
        text: state.inner.i18n.get("home-opac-closed"),
        href: Some(crate::circulation_choices::href(ChoiceKey::Maintenance)),
    })
}

#[cfg(test)]
mod tests {
    use super::for_readers;

    #[test]
    fn only_the_pages_for_readers_close() {
        for path in [
            "/",
            "/search",
            "/record/1",
            "/conta",
            "/listas",
            "/equipes",
            "/robots.txt",
            "/sitemap.xml",
        ] {
            assert!(for_readers(path), "{path}");
        }
        for path in [
            "/equipe",
            "/equipe/login",
            "/static/elzevir.css",
            "/oai",
            "/iso18626",
            "/api/v1/x",
        ] {
            assert!(!for_readers(path), "{path}");
        }
    }
}
