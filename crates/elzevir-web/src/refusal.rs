// SPDX-License-Identifier: GPL-3.0-or-later
//! What a signed-in staff member reads in place of an empty answer: the refusal by
//! permission and the page for an address nothing answers, both in the staff frame
//! (interface §22 item 16; docs/specs/operations/staff-profiles.md, items 27 to 30).

use std::collections::BTreeSet;

use askama::Template;
use axum::body::HttpBody as _;
use axum::{
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use elzevir_app::staff::Permission;
use elzevir_app::staff_profiles::{StaffMember, StaffProfile};
use elzevir_web_templates::{I18n, OpacBusy, StaffBusy, StaffNotFound, StaffRefusal};

use crate::{AppState, session::ActiveSession, staff::current_session};

/// The permissions a handler says its screen asks for, any one of which opens it; carried
/// by the refusal so the page can name them.
#[derive(Debug, Clone)]
struct Lacks(Vec<Permission>);

/// A 403 that says which permissions the screen asks for, any one of which opens it.
pub(crate) fn lacks(permissions: &[Permission]) -> Response {
    let mut response = StatusCode::FORBIDDEN.into_response();
    response
        .extensions_mut()
        .insert(Lacks(permissions.to_vec()));
    response
}

/// A 403 from a test of the session that `session` did not pass: it names the permissions
/// that would each have passed it.
pub(crate) fn lacking(
    session: &ActiveSession,
    allowed: impl Fn(&ActiveSession) -> bool,
) -> Response {
    lacks(&opened_by(session, allowed))
}

/// The permissions that, added alone to the ones `session` has, make `allowed` pass; empty
/// when no single permission does.
pub(crate) fn opened_by(
    session: &ActiveSession,
    allowed: impl Fn(&ActiveSession) -> bool,
) -> Vec<Permission> {
    Permission::ALL
        .into_iter()
        .filter(|permission| {
            let mut with_it = session.clone();
            with_it.identity.permissions.insert(*permission);
            allowed(&with_it)
        })
        .collect()
}

/// What the reader asked for, as far as the page needs it.
enum Wanted {
    Page,
    /// A part of a page (`HX-Request`).
    Part,
}

/// Whether `path` is of the staff interface.
fn of_the_staff(path: &str) -> bool {
    path == "/equipe" || path.starts_with("/equipe/")
}

/// What kind of answer the request reads; `None` for one that reads no HTML.
fn wanted(headers: &HeaderMap) -> Option<Wanted> {
    if headers.contains_key("hx-request") {
        return Some(Wanted::Part);
    }
    // A browser opening a page asks for HTML by name; a script's request asks for anything
    // or for nothing, and must keep reading the bare status.
    headers
        .get(header::ACCEPT)
        .and_then(|accept| accept.to_str().ok())
        .is_some_and(|accept| accept.contains("text/html"))
        .then_some(Wanted::Page)
}

/// Fills an empty 403 or 404 answered to a signed-in staff member's `GET`, and an empty 503
/// answered to anyone, with the page that explains it. The status stays; every other answer
/// passes untouched.
pub(crate) async fn explain(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_owned();
    let wanted = wanted(request.headers());
    let explained = request.method() == Method::GET && of_the_staff(&path);
    let headers = request.headers().clone();
    let response = next.run(request).await;
    let status = response.status();
    let empty = response.body().size_hint().exact() == Some(0);
    let (Some(wanted), true) = (wanted, empty) else {
        return response;
    };
    if status == StatusCode::SERVICE_UNAVAILABLE {
        return busy(&state.inner.i18n, &path, &wanted).unwrap_or(response);
    }
    if !explained || !(status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND) {
        return response;
    }
    let Some(session) = current_session(&state, &headers) else {
        return response;
    };
    let t = &state.inner.i18n;
    let page = if status == StatusCode::NOT_FOUND {
        match wanted {
            Wanted::Page => StaffNotFound { t, address: &path }.render(),
            Wanted::Part => Ok(alert(&t.get_with("staff-not-found-text", "address", &path))),
        }
    } else {
        let stated = response
            .extensions()
            .get::<Lacks>()
            .map(|lacks| lacks.0.clone());
        let refusal = refusal(&state, &session, &path, stated).await;
        match wanted {
            Wanted::Page => refusal.render(),
            Wanted::Part => Ok(alert(&refusal.fact)),
        }
    };
    match page {
        Ok(html) => (status, Html(html)).into_response(),
        // The bare status still tells the truth.
        Err(_) => response,
    }
}

/// What to do after the system did not finish: it does not say that nothing was recorded,
/// because a 503 also answers a change whose end nobody saw
/// (docs/specs/operations/system-health.md, item 16).
fn busy(t: &I18n, path: &str, wanted: &Wanted) -> Option<Response> {
    let html = match wanted {
        Wanted::Page if of_the_staff(path) => StaffBusy { t }.render().ok()?,
        Wanted::Page => OpacBusy { t }.render().ok()?,
        Wanted::Part => alert(&format!(
            "{} {}",
            t.get("staff-busy-fact"),
            t.get("staff-busy-check")
        )),
    };
    let status = StatusCode::SERVICE_UNAVAILABLE;
    Some((status, [(header::RETRY_AFTER, "5")], Html(html)).into_response())
}

/// One sentence as an alert paragraph, for a refused part of a page.
pub(crate) fn alert(sentence: &str) -> String {
    format!(
        r#"<p class="codes-alert codes-refused" role="alert">{}</p>"#,
        askama::filters::escape(sentence, askama::filters::Html)
            .map(|escaped| escaped.to_string())
            .unwrap_or_default()
    )
}

/// The refusal for `session` at the screen at `path`, as its fact and its lines, where it
/// is not a page of its own: the header's result strip (interface §22 item 2).
pub(crate) async fn sentences(
    state: &AppState,
    session: &ActiveSession,
    path: &str,
) -> (String, Vec<String>) {
    let refusal = refusal(state, session, path, None).await;
    (refusal.fact, refusal.lines)
}

/// The refusal page for `session` at `path`: fact, value, source and next step.
async fn refusal<'a>(
    state: &'a AppState,
    session: &ActiveSession,
    path: &str,
    stated: Option<Vec<Permission>>,
) -> StaffRefusal<'a> {
    let t = &state.inner.i18n;
    let login = session.identity.login.as_str();
    let screen = crate::staff_bar::screen_at(state, session, path);
    let fact = match &screen {
        Some(screen) => t.get_texts(
            "staff-refusal-fact-screen",
            &[("login", login), ("screen", &t.get(screen.label_key))],
        ),
        None => t.get_with("staff-refusal-fact", "login", login),
    };
    // What the screen itself says comes first; a statement of nothing says nothing.
    let asked = stated
        .filter(|stated| !stated.is_empty())
        .or_else(|| screen.map(|screen| screen.opened_by))
        .unwrap_or_default();
    let (profiles, members) = profiles(state).await;
    let mut lines = vec![asks(t, &asked)];
    if let Some(member) = members
        .iter()
        .find(|member| member.id == session.identity.id)
    {
        lines.push(follows(t, member, &profiles));
    }
    let holders = (!asked.is_empty() && !profiles.is_empty()).then(|| holders(&asked, &profiles));
    lines.extend(holders.as_ref().map(|holders| {
        if holders.is_empty() {
            t.get("staff-refusal-no-holder")
        } else {
            t.get_with("staff-refusal-holders", "profiles", &quoted(holders))
        }
    }));
    lines.push(
        t.get(if holders.is_some_and(|holders| !holders.is_empty()) {
            "staff-refusal-next"
        } else {
            "staff-refusal-next-review"
        }),
    );
    StaffRefusal { t, fact, lines }
}

/// The value: which permission the screen asks for, or that it did not say.
fn asks(t: &I18n, asked: &[Permission]) -> String {
    let name =
        |permission: &Permission| t.get(&format!("staff-permission-{}", permission.as_str()));
    match asked {
        [] => t.get("staff-refusal-unexplained"),
        [one] => t.get_with("staff-refusal-asks", "permission", &name(one)),
        several => {
            let names: Vec<String> = several.iter().map(name).collect();
            t.get_with("staff-refusal-asks-any", "permissions", &quoted(&names))
        }
    }
}

/// The source: the profile the account follows, or its own permissions.
fn follows(t: &I18n, member: &StaffMember, profiles: &[StaffProfile]) -> String {
    member
        .profile
        .and_then(|id| profiles.iter().find(|profile| profile.id == id))
        .map_or_else(
            || t.get("staff-refusal-own"),
            |profile| t.get_with("staff-refusal-follows", "profile", &profile.name),
        )
}

/// The names of the profiles that have any of `asked`, in the order of the profiles page.
fn holders(asked: &[Permission], profiles: &[StaffProfile]) -> Vec<String> {
    let asked: BTreeSet<Permission> = asked.iter().copied().collect();
    profiles
        .iter()
        .filter(|profile| !profile.permissions.is_disjoint(&asked))
        .map(|profile| profile.name.clone())
        .collect()
}

/// Names in quotation marks, separated by commas.
fn quoted(names: &[String]) -> String {
    names
        .iter()
        .map(|name| format!("“{name}”"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The profiles and the accounts; both empty when they are not connected or cannot be
/// read, and the page then goes out without them.
async fn profiles(state: &AppState) -> (Vec<StaffProfile>, Vec<StaffMember>) {
    let Some(reader) = state.staff_profiles.clone() else {
        return (Vec::new(), Vec::new());
    };
    tokio::task::spawn_blocking(move || {
        (
            reader.profiles().unwrap_or_default(),
            reader.members().unwrap_or_default(),
        )
    })
    .await
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
    use elzevir_app::staff::Permission;
    use elzevir_app::staff_profiles::{ProfileId, StaffProfile};
    use elzevir_web_templates::I18n;

    use super::{Wanted, busy, holders, of_the_staff, quoted, wanted};

    fn accepting(accept: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, HeaderValue::from_static(accept));
        headers
    }

    #[test]
    fn only_what_reads_html_is_explained() {
        let browser = accepting("text/html,application/xhtml+xml;q=0.9,*/*;q=0.8");
        assert!(matches!(wanted(&browser), Some(Wanted::Page)));
        assert!(wanted(&HeaderMap::new()).is_none());
        assert!(wanted(&accepting("*/*")).is_none());
        let mut part = browser.clone();
        part.insert("hx-request", HeaderValue::from_static("true"));
        assert!(matches!(wanted(&part), Some(Wanted::Part)));
        assert!(of_the_staff("/equipe") && of_the_staff("/equipe/admin/regras"));
        // The OPAC and an address that only starts like the staff's are not the staff's.
        assert!(!of_the_staff("/record/1") && !of_the_staff("/equipes"));
    }

    #[test]
    fn a_request_the_system_did_not_finish_says_what_to_do() {
        let t = I18n::english().unwrap();
        for (path, wanted, next) in [
            ("/equipe/circulacao", Wanted::Page, "looks after the server"),
            ("/conta", Wanted::Page, "tell the library"),
            ("/equipe/circulacao", Wanted::Part, "role=\"alert\""),
        ] {
            let answer = busy(&t, path, &wanted).unwrap();
            assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(answer.headers()[header::RETRY_AFTER], "5");
            let body = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(axum::body::to_bytes(answer.into_body(), usize::MAX))
                .unwrap();
            let body = String::from_utf8(body.to_vec()).unwrap();
            assert!(body.contains("see whether it was recorded"), "{body}");
            assert!(body.contains(next), "{body}");
        }
    }

    #[test]
    fn the_holders_are_the_profiles_with_any_of_the_permissions() {
        let profile = |id, name: &str, permissions: &[Permission]| StaffProfile {
            id: ProfileId(id),
            name: name.to_owned(),
            permissions: permissions.iter().copied().collect(),
            accounts: 0,
        };
        let profiles = [
            profile(1, "Desk", &[Permission::OperateDesk]),
            profile(2, "Enrolment", &[Permission::EditPatrons]),
            profile(3, "Cataloguing", &[Permission::Cataloguing]),
        ];
        let found = holders(
            &[Permission::EditPatrons, Permission::OperateDesk],
            &profiles,
        );
        assert_eq!(found, ["Desk", "Enrolment"]);
        assert_eq!(quoted(&found), "“Desk”, “Enrolment”");
        assert!(holders(&[Permission::System], &profiles).is_empty());
    }
}
