// SPDX-License-Identifier: GPL-3.0-or-later
//! What a signed-in staff member reads in place of an empty answer: the refusal by
//! permission and the page for an address nothing answers, both in the staff frame
//! (interface §22 item 16; docs/specs/operations/staff-profiles.md, items 27 to 30).

use std::collections::BTreeSet;

use askama::Template;
use axum::body::HttpBody as _;
use axum::{
    extract::{MatchedPath, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use elzevir_app::failures::{AnswerFailure, FailureCause, FailureMark, FailureWatch};
use elzevir_app::staff::Permission;
use elzevir_app::staff_profiles::{StaffMember, StaffProfile};
use elzevir_web_templates::{
    I18n, OpacBusy, OpacNoAddress, StaffBusy, StaffNotDone, StaffNotFound, StaffRefusal,
};

use crate::{AppState, session::ActiveSession, staff::current_session};

/// What a handler says of its refusal, carried by it so the page can say it.
#[derive(Debug, Clone)]
enum Stated {
    /// The permissions the screen asks for, any one of which opens it.
    Permissions(Vec<Permission>),
    /// The account has the permission, and no branch whose loans it may count.
    NoReportBranches,
}

/// What a 503 carries when it is the answer that was wanted, such as the page of an OPAC
/// closed for maintenance: it is no failure.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OnPurpose;

/// A 403 that says which permissions the screen asks for, any one of which opens it.
pub(crate) fn lacks(permissions: &[Permission]) -> Response {
    let mut response = StatusCode::FORBIDDEN.into_response();
    response
        .extensions_mut()
        .insert(Stated::Permissions(permissions.to_vec()));
    response
}

/// A 403 to an account that has the permission but none of the report branches the screen
/// counts the loans of (docs/specs/operations/staff-profiles.md, item 28).
pub(crate) fn lacks_report_branches() -> Response {
    let mut response = StatusCode::FORBIDDEN.into_response();
    response.extensions_mut().insert(Stated::NoReportBranches);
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

/// Whether the request reads HTML, so an empty refusal is explained by [`explain`].
pub(crate) fn reads_html(headers: &HeaderMap) -> bool {
    wanted(headers).is_some()
}

/// The most of a bare answer that is read to be explained; ours are one sentence.
const LONGEST_SENTENCE: usize = 16 * 1024;

/// Puts in the frame that explains it an error answered to a signed-in staff member's
/// browser with nothing or with bare text: the refusal by permission, the address of
/// nothing, and what a form sent that was refused before its page could answer. What the
/// system did not finish is explained to anyone, and so is an address of the OPAC that
/// nothing answers. The status stays; every other answer passes untouched.
///
/// Every answer that says the system did not finish goes to the log, whoever asked
/// (docs/specs/operations/operational-logs.md, item 9).
pub(crate) async fn explain(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_owned();
    let wanted = wanted(request.headers());
    let opened = request.method() == Method::GET;
    let headers = request.headers().clone();
    let asked = Asked::of(&request, &state.server.failures);
    let mut response = next.run(request).await;
    let status = response.status();
    let failure = asked.failed(&response, &state.server.failures);
    let empty = response.body().size_hint().exact() == Some(0);
    let Some(wanted) = wanted else {
        return response;
    };
    let in_part = matches!(wanted, Wanted::Part);
    if let Some(failure) = &failure {
        let left_unsaid;
        (left_unsaid, response) = if empty || in_part {
            (empty, response)
        } else {
            says_nothing(response).await
        };
        if left_unsaid {
            return unfinished(&state.inner.i18n, &path, &wanted, failure).unwrap_or(response);
        }
    }
    if status == StatusCode::NOT_FOUND && empty && opened && !in_part && !of_the_staff(&path) {
        let t = &state.inner.i18n;
        // Never kept: a module that is off answers here too, and may come back.
        return OpacNoAddress { t }.render().map_or(response, |html| {
            (status, [(header::CACHE_CONTROL, "no-store")], Html(html)).into_response()
        });
    }
    let failed = status.is_client_error() || status.is_server_error();
    // A script's request reads the bare answer by itself; only what it opened with nothing in
    // it is said for it.
    let left_bare = empty || (!in_part && bare_text(&response));
    if !failed || !left_bare || !of_the_staff(&path) || (in_part && !opened) {
        return response;
    }
    let Some(session) = current_session(&state, &headers) else {
        return response;
    };
    let t = &state.inner.i18n;
    let (parts, body) = response.into_parts();
    let Ok(text) = axum::body::to_bytes(body, LONGEST_SENTENCE).await else {
        return status.into_response();
    };
    let said = std::str::from_utf8(&text)
        .ok()
        .filter(|text| sentence(text));
    let stated = parts.extensions.get::<Stated>().cloned();
    let page = match (said, status) {
        (None, StatusCode::NOT_FOUND) if opened => match wanted {
            Wanted::Page => StaffNotFound { t, address: &path }.render(),
            Wanted::Part => Ok(alert(&t.get_with("staff-not-found-text", "address", &path))),
        },
        (None, StatusCode::FORBIDDEN) if opened || stated.is_some() => {
            let refusal = refusal(&state, &session, &path, stated).await;
            match wanted {
                Wanted::Page => refusal.render(),
                Wanted::Part => Ok(alert(&refusal.fact)),
            }
        }
        _ if in_part => return Response::from_parts(parts, text.into()),
        _ => StaffNotDone {
            t,
            fact: said.map_or_else(|| t.get(not_done(status)), ToOwned::to_owned),
            back: came_from(&headers).unwrap_or("/equipe"),
        }
        .render(),
    };
    match page {
        Ok(html) => (status, Html(html)).into_response(),
        // The bare answer still tells the truth.
        Err(_) => Response::from_parts(parts, text.into()),
    }
}

/// What was asked, kept until its answer is known: never the address itself, which can hold
/// a card number or what was searched for.
struct Asked {
    since: FailureMark,
    method: &'static str,
    route: String,
}

impl Asked {
    fn of(request: &Request, failures: &FailureWatch) -> Self {
        let method = match *request.method() {
            Method::GET => "GET",
            Method::HEAD => "HEAD",
            Method::POST => "POST",
            Method::PUT => "PUT",
            Method::PATCH => "PATCH",
            Method::DELETE => "DELETE",
            _ => "other",
        };
        let route = request
            .extensions()
            .get::<MatchedPath>()
            .map(|route| route.as_str().to_owned())
            .unwrap_or_default();
        Self {
            since: failures.mark(),
            method,
            route,
        }
    }

    /// Writes down an answer that says the system did not finish; `None` for any other.
    fn failed(self, response: &Response, failures: &FailureWatch) -> Option<AnswerFailure> {
        let status = response.status();
        let failed = status.is_server_error() && response.extensions().get::<OnPurpose>().is_none();
        failed.then(|| {
            let answer = (self.method, self.route, status.as_u16());
            failures.answer_failed(self.since, answer, jiff::Timestamp::now())
        })
    }
}

/// Whether the answer is text with no page around it, and not a file to keep.
fn bare_text(response: &Response) -> bool {
    let headers = response.headers();
    !headers.contains_key(header::CONTENT_DISPOSITION)
        && headers
            .get(header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .is_some_and(|kind| kind.starts_with("text/plain"))
}

/// Whether an answer has text, with no page around it, that says nothing to the person; with
/// the answer as it was.
async fn says_nothing(response: Response) -> (bool, Response) {
    if !bare_text(&response) {
        return (false, response);
    }
    let (parts, body) = response.into_parts();
    let Ok(text) = axum::body::to_bytes(body, LONGEST_SENTENCE).await else {
        return (true, parts.status.into_response());
    };
    let said = std::str::from_utf8(&text).is_ok_and(sentence);
    (!said, Response::from_parts(parts, text.into()))
}

/// Whether a bare answer is a sentence of the interface, for the person, and not a word for
/// who writes programs: those start in lower case, but for the ones of the server's library,
/// which start with "Failed to".
fn sentence(text: &str) -> bool {
    text.chars().next().is_some_and(char::is_uppercase)
        && text.trim_end().ends_with('.')
        && !text.starts_with("Failed to")
}

/// Why something sent was refused before its page could say it.
fn not_done(status: StatusCode) -> &'static str {
    match status {
        StatusCode::FORBIDDEN => "staff-not-done-session",
        StatusCode::PAYLOAD_TOO_LARGE => "staff-not-done-large",
        StatusCode::NOT_FOUND | StatusCode::CONFLICT => "staff-not-done-changed",
        _ => "staff-not-done-unread",
    }
}

/// The staff page the browser says the request came from.
fn came_from(headers: &HeaderMap) -> Option<&str> {
    let from = headers.get(header::REFERER)?.to_str().ok()?;
    let (_, address) = from.split_once("://")?;
    let path = address.get(address.find('/')?..)?;
    of_the_staff(path.split(['?', '#']).next()?).then_some(path)
}

/// What to do after the system did not finish, and the code that finds the failure in the
/// log. It does not say that nothing was recorded, because a 503 also answers a change whose
/// end nobody saw (docs/specs/operations/system-health.md, item 16).
fn unfinished(t: &I18n, path: &str, wanted: &Wanted, failure: &AnswerFailure) -> Option<Response> {
    let status = StatusCode::from_u16(failure.status).ok()?;
    // Only what trying again can solve is called busy.
    let passes = matches!(failure.cause, None | Some(FailureCause::DatabaseBusy));
    // Only the staff can have space freed; a visitor is not told about the server.
    let disk_full = failure.cause == Some(FailureCause::DiskFull) && of_the_staff(path);
    let fact = t.get(if disk_full {
        "staff-busy-disk"
    } else if passes && status == StatusCode::SERVICE_UNAVAILABLE {
        "staff-busy-fact"
    } else {
        "staff-failed-fact"
    });
    let code = t.get_with("staff-failed-code", "code", &failure.code);
    let html = match wanted {
        Wanted::Page if of_the_staff(path) => StaffBusy {
            t,
            fact,
            disk_full,
            code,
        }
        .render()
        .ok()?,
        Wanted::Page => OpacBusy { t, fact, code }.render().ok()?,
        Wanted::Part => {
            let next = t.get(if disk_full {
                "staff-busy-disk-next"
            } else {
                "staff-busy-check"
            });
            alert(&format!("{fact} {next} {code}"))
        }
    };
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
    stated: Option<Stated>,
) -> StaffRefusal<'a> {
    let t = &state.inner.i18n;
    let login = session.identity.login.as_str();
    let stated = match stated {
        Some(Stated::NoReportBranches) => {
            return StaffRefusal {
                t,
                fact: t.get_with("staff-refusal-no-branches", "login", login),
                lines: [
                    "staff-refusal-no-branches-why",
                    "staff-refusal-no-branches-next",
                ]
                .map(|key| t.get(key))
                .into(),
            };
        }
        Some(Stated::Permissions(permissions)) => Some(permissions),
        None => None,
    };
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
    use axum::response::{IntoResponse as _, Response};
    use elzevir_app::failures::{AnswerFailure, FailureCause, FailureWatch};
    use elzevir_app::staff::Permission;
    use elzevir_app::staff_profiles::{ProfileId, StaffProfile};
    use elzevir_web_templates::I18n;

    use super::{
        Asked, OnPurpose, Wanted, came_from, holders, of_the_staff, quoted, sentence, unfinished,
        wanted,
    };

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
    fn only_a_sentence_of_the_interface_is_shown_to_the_person() {
        assert!(sentence("The file is larger than the limit."));
        assert!(sentence("É preciso escolher uma biblioteca."));
        for internal in [
            "",
            "unknown action",
            "invalid form token",
            "Failed to deserialize form body: missing field `acao`",
            "Failed to buffer the request body: length limit exceeded.",
        ] {
            assert!(!sentence(internal), "{internal}");
        }
    }

    #[test]
    fn the_way_back_is_the_staff_page_the_request_came_from() {
        let from = |address: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::REFERER, HeaderValue::from_static(address));
            came_from(&headers).map(ToOwned::to_owned)
        };
        assert_eq!(
            from("http://library.example/equipe/admin/caixas?pagina=2").as_deref(),
            Some("/equipe/admin/caixas?pagina=2")
        );
        assert_eq!(from("http://library.example/record/1"), None);
        assert_eq!(from("http://library.example"), None);
        assert_eq!(from("/equipe"), None);
    }

    fn read(answer: Response) -> String {
        let body = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(axum::body::to_bytes(answer.into_body(), usize::MAX))
            .unwrap();
        String::from_utf8(body.to_vec()).unwrap()
    }

    fn failure(status: u16, cause: Option<FailureCause>) -> AnswerFailure {
        AnswerFailure {
            code: "K3F9QZ".to_owned(),
            route: String::new(),
            method: "GET",
            status,
            cause,
        }
    }

    #[test]
    fn a_request_the_system_did_not_finish_says_what_to_do() {
        let t = I18n::english().unwrap();
        for (path, wanted, next) in [
            ("/equipe/circulacao", Wanted::Page, "looks after the server"),
            ("/conta", Wanted::Page, "tell the library"),
            ("/equipe/circulacao", Wanted::Part, "role=\"alert\""),
        ] {
            let answer = unfinished(&t, path, &wanted, &failure(503, None)).unwrap();
            assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(answer.headers()[header::RETRY_AFTER], "5");
            let body = read(answer);
            for said in ["see whether it was recorded", "is busy", "K3F9QZ", next] {
                assert!(body.contains(said), "{said}: {body}");
            }
        }
    }

    #[test]
    fn only_what_trying_again_can_solve_is_called_busy() {
        let t = I18n::english().unwrap();
        for (status, cause, busy) in [
            (503, Some(FailureCause::DatabaseBusy), true),
            (503, Some(FailureCause::DiskFull), false),
            (503, Some(FailureCause::DatabaseRule), false),
            (500, None, false),
        ] {
            let failure = failure(status, cause);
            let body = read(unfinished(&t, "/conta", &Wanted::Page, &failure).unwrap());
            assert_eq!(body.contains("is busy"), busy, "{failure:?}");
            assert_eq!(body.contains("went wrong inside"), !busy, "{failure:?}");
        }
    }

    #[test]
    fn the_staff_is_told_that_the_disk_is_full() {
        let t = I18n::english().unwrap();
        for (path, wanted, told) in [
            ("/equipe/circulacao", Wanted::Page, true),
            ("/equipe/circulacao", Wanted::Part, true),
            ("/conta", Wanted::Page, false),
        ] {
            let failure = failure(503, Some(FailureCause::DiskFull));
            let body = read(unfinished(&t, path, &wanted, &failure).unwrap());
            assert!(body.contains("K3F9QZ"), "{body}");
            for said in ["disk of the server is full", "free some space"] {
                assert_eq!(body.contains(said), told, "{said}: {body}");
            }
            assert_eq!(body.contains("try again"), !told, "{body}");
        }
    }

    #[test]
    fn a_failure_is_noted_with_its_route_and_not_its_address() {
        let watch = FailureWatch::default();
        let asked = |status: StatusCode| {
            let request = axum::http::Request::get("/equipe/leitores/12345?q=Maria")
                .body(axum::body::Body::empty())
                .unwrap();
            Asked::of(&request, &watch).failed(&status.into_response(), &watch)
        };
        assert!(asked(StatusCode::OK).is_none() && asked(StatusCode::NOT_FOUND).is_none());
        let failed = asked(StatusCode::SERVICE_UNAVAILABLE).unwrap();
        assert_eq!((failed.route.as_str(), failed.method), ("", "GET"));
        assert!(!format!("{failed:?}").contains("Maria"));
        // An OPAC closed for maintenance is no failure.
        let mut closed = StatusCode::SERVICE_UNAVAILABLE.into_response();
        closed.extensions_mut().insert(OnPurpose);
        let request = axum::extract::Request::default();
        assert!(
            Asked::of(&request, &watch)
                .failed(&closed, &watch)
                .is_none()
        );
    }

    #[test]
    fn bare_words_are_not_an_answer_for_the_person() {
        let says_nothing = |response| {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(super::says_nothing(response))
        };
        let (nothing, _) = says_nothing("catalog unavailable".into_response());
        assert!(nothing);
        let (nothing, kept) = says_nothing("The covers could not be looked for.".into_response());
        assert!(!nothing);
        assert_eq!(read(kept), "The covers could not be looked for.");
        let (nothing, _) = says_nothing(axum::response::Html("<p>page</p>").into_response());
        assert!(!nothing);
    }

    #[test]
    fn the_holders_are_the_profiles_with_any_of_the_permissions() {
        let profile = |id, name: &str, permissions: &[Permission]| StaffProfile {
            id: ProfileId(id),
            name: name.to_owned(),
            permissions: permissions.iter().copied().collect(),
            accounts: 0,
            requires_second_factor: false,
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
