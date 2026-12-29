// SPDX-License-Identifier: GPL-3.0-or-later
//! HTTP-level tests of the OPAC home and the staff sign-in flow.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

#[path = "staff_login/capture.rs"]
mod capture;
mod common;
#[path = "staff_login/wait.rs"]
mod wait;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::staff::{
    Permission, StaffAccount, StaffDirectory, StaffDirectoryError, StaffId, hash_password,
};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

struct Accounts(Vec<StaffAccount>);

impl StaffDirectory for Accounts {
    fn by_login(&self, login: &str) -> Result<Option<StaffAccount>, StaffDirectoryError> {
        Ok(self.0.iter().find(|a| a.login == login).cloned())
    }
}

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

fn app() -> Router {
    router(state())
}

fn state() -> AppState {
    let accounts = Accounts(vec![
        StaffAccount {
            id: StaffId(1),
            login: "ana".to_owned(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::System,
                Permission::Cataloguing,
            ]
            .into(),
            active: true,
        },
        StaffAccount {
            id: StaffId(2),
            login: "leo".to_owned(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: [Permission::StaffInterface].into(),
            active: true,
        },
    ]);
    let config = WebConfig {
        secure_cookies: false,
        ..WebConfig::default()
    };
    AppState::new(
        Arc::new(accounts),
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::new(common::Catalog::default()),
            index: Arc::new(common::Index::default()),
        },
        StaffPorts {
            listing: Arc::new(common::Families::default()),
            records: Arc::new(common::Records(Vec::new())),
            editor: Arc::new(common::Editor::default()),
            suggestions: Arc::new(common::Suggestions),
            items: Arc::new(common::ItemGrid),
            statements: Arc::new(common::Statements),
            history: Arc::new(common::History),
            authorities: Arc::new(common::Authorities),
            work_lists: Arc::new(common::WorkLists),
        },
        I18n::english().unwrap(),
        config,
    )
}

async fn send(app: &Router, request: Request<Body>) -> Response<Body> {
    app.clone().oneshot(request).await.unwrap()
}

async fn body(response: Response<Body>) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut builder = Request::get(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    builder.body(Body::empty()).unwrap()
}

fn post(uri: &str, cookie: &str, form: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_owned()))
        .unwrap()
}

/// The `name=value` part of the response cookie called `name`.
fn set_cookie(response: &Response<Body>, name: &str) -> Option<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
        .and_then(|v| v.split(';').next())
        .map(str::to_owned)
}

fn hidden_csrf(html: &str) -> String {
    html.split(r#"name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned()
}

fn location(response: &Response<Body>) -> &str {
    response.headers()[header::LOCATION].to_str().unwrap()
}

#[tokio::test]
async fn opac_home_renders_in_english_with_security_headers() {
    let response = send(&app(), get("/", None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert!(
        headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("default-src 'self'")
    );
    assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
    let html = body(response).await;
    assert!(html.contains(r#"<html lang="en" data-accent="teal" data-backdrop="dots">"#));
    assert!(html.contains("Library catalog"));
}

/// The library of the block editor (docs/specs/operations/reports.md, "Block editor",
/// items 1 to 3).
#[tokio::test]
async fn the_block_editor_files_are_served_with_their_types() {
    let app = app();
    for (path, kind) in [
        ("blockly/blockly-13.5.1.min.js", "text/javascript"),
        ("blockly/blockly.css", "text/css"),
        ("blockly/dropdown-arrow.svg", "image/svg+xml"),
        ("blockly/sprites.svg", "image/svg+xml"),
        ("blockly/handclosed.cur", "image/vnd.microsoft.icon"),
        ("blockly/handdelete.cur", "image/vnd.microsoft.icon"),
        ("blockly/LICENSE", "text/plain"),
        ("elzevir-report-blocks.js", "text/javascript"),
        ("elzevir-report-editor.js", "text/javascript"),
        ("elzevir-report-page.js", "text/javascript"),
        ("elzevir-report-editor.css", "text/css"),
    ] {
        let response = send(&app, get(&format!("/static/{path}"), None)).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let sent = response.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert!(sent.starts_with(kind), "{path}: {sent}");
    }
    let unknown = send(&app, get("/static/blockly/media.js", None)).await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn static_assets_are_served() {
    let app = app();
    let css = send(&app, get("/static/elzevir.css", None)).await;
    assert_eq!(css.status(), StatusCode::OK);
    let css = body(css).await;
    assert!(css.contains("--elzevir-color-primary"));
    // Only the staff pages animate a change of page (interaction specification, section 24.4).
    assert!(!css.contains("@view-transition"));
    let crossing = send(&app, get("/static/elzevir-crossing.css", None)).await;
    assert!(body(crossing).await.contains("@view-transition"));
    let opac = body(send(&app, get("/", None)).await).await;
    assert!(opac.contains("/static/elzevir.css") && !opac.contains("elzevir-crossing"));
    let js = send(&app, get("/static/htmx.min.js", None)).await;
    assert_eq!(js.status(), StatusCode::OK);
    for path in [
        "/static/elzevir-mark.svg",
        "/static/elzevir-icon.svg",
        "/static/elzevir-searching-crab.svg",
        "/static/prefetch.js",
        "/static/elzevir-theme.js",
        "/static/elzevir-staff.js",
    ] {
        assert_eq!(
            send(&app, get(path, None)).await.status(),
            StatusCode::OK,
            "{path}"
        );
    }
}

#[tokio::test]
async fn the_sign_in_form_has_no_staff_header_and_the_header_needs_a_session() {
    let app = app();
    let form = send(&app, get("/equipe/login", None)).await;
    assert!(!body(form).await.contains("/equipe/barra"));
    assert_eq!(
        send(&app, get("/equipe/barra", None)).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

/// The staff sign-in greets the staff in words above the form, with no drawing and no search row
/// (docs/specs/interface/appearance.md, item 14 and edge case 14).
#[tokio::test]
async fn the_staff_sign_in_welcomes_without_a_search_bar() {
    let html = body(send(&app(), get("/equipe/login", None)).await).await;
    assert!(!html.contains("search-row"), "{html}");
    assert!(!html.contains(r#"type="search""#), "{html}");
    assert!(!html.contains("data-accent"), "{html}");
    // No drawing in the card: Paulo took the crab off this page on 2026-12-28.
    let (_, card) = html.split_once("staff-welcome").unwrap();
    assert!(!card.contains("<img"), "{card}");
    let welcome = html.find("Welcome to the staff area").unwrap();
    let username = html.find(r#"id="login""#).unwrap();
    let password = html.find(r#"id="password""#).unwrap();
    assert!(welcome < username && username < password);
    assert!(html.contains("Staff area"));
    assert!(html.contains("data-theme-toggle"));
}

#[tokio::test]
async fn staff_pages_require_a_session() {
    let response = send(&app(), get("/equipe", None)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&response), "/equipe/login");
}

#[tokio::test]
async fn full_sign_in_and_sign_out() {
    let app = app();

    let form = send(&app, get("/equipe/login", None)).await;
    let login_cookie = set_cookie(&form, "elzevir_login_csrf").unwrap();
    let csrf = hidden_csrf(&body(form).await);

    let wrong = send(
        &app,
        post(
            "/equipe/login",
            &login_cookie,
            &format!("login=ana&password=nope&csrf={csrf}"),
        ),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    let retry_cookie = set_cookie(&wrong, "elzevir_login_csrf").unwrap();
    let wrong_html = body(wrong).await;
    assert!(wrong_html.contains("Invalid username or password."));
    assert!(wrong_html.contains(r#"value="ana""#));
    assert!(wrong_html.contains("Welcome to the staff area"));
    assert!(!wrong_html.contains("search-row"));
    let retry_csrf = hidden_csrf(&wrong_html);

    let ok = send(
        &app,
        post(
            "/equipe/login",
            &retry_cookie,
            &format!("login=ana&password=s3cret&csrf={retry_csrf}"),
        ),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&ok), "/equipe");
    let session = set_cookie(&ok, "elzevir_session").unwrap();

    let home = send(&app, get("/equipe", Some(&session))).await;
    assert_eq!(home.status(), StatusCode::OK);
    let home_html = body(home).await;
    assert!(home_html.contains("href=\"/equipe/admin\""));
    assert!(home_html.contains("Administration"));
    // The header names the operator and signs out. It arrives with every staff screen,
    // in place of the short one that would ask for it (interface §22 item 15).
    // Home has no field of its own, so its header takes the initial focus
    // (docs/specs/catalog/barcode-scan.md, item 16).
    let bar = body(send(&app, get("/equipe/barra?escopo=&foco=1", Some(&session))).await).await;
    assert!(home_html.contains(&bar));
    assert!(bar.contains(r#"id="bar-query" value="" autofocus"#));
    assert!(!home_html.contains("hx-get=\"/equipe/barra"));
    assert_eq!(home_html.matches("id=\"staff-bar\"").count(), 1);
    assert!(home_html.contains("<dialog id=\"staff-help\""));
    assert!(bar.contains(r#"<span class="user-name">ana</span>"#));
    // The filter icon is the advanced search, in the Catalog scope (advanced-search.md, item 13).
    assert!(bar.contains(r#"<a class="search-filter" href="/equipe/acervo?advanced=1" data-advanced aria-keyshortcuts="Alt+K""#));
    let logout_csrf = hidden_csrf(&bar);

    let memory = send(&app, get("/equipe/admin/memory", Some(&session))).await;
    assert_eq!(memory.status(), StatusCode::OK);
    assert_eq!(
        body(memory).await,
        r#"{"allocator":"system","counters":null}"#
    );

    let forged = send(&app, post("/equipe/logout", &session, "csrf=forged")).await;
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);

    let out = send(
        &app,
        post("/equipe/logout", &session, &format!("csrf={logout_csrf}")),
    )
    .await;
    assert_eq!(out.status(), StatusCode::SEE_OTHER);

    let after = send(&app, get("/equipe", Some(&session))).await;
    assert_eq!(after.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn sign_in_without_the_form_token_is_forbidden() {
    let response = send(
        &app(),
        post("/equipe/login", "", "login=ana&password=s3cret&csrf=x"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_memory_report_is_for_administrators_only() {
    let app = app();
    let form = send(&app, get("/equipe/login", None)).await;
    let login_cookie = set_cookie(&form, "elzevir_login_csrf").unwrap();
    let csrf = hidden_csrf(&body(form).await);
    let ok = send(
        &app,
        post(
            "/equipe/login",
            &login_cookie,
            &format!("login=leo&password=s3cret&csrf={csrf}"),
        ),
    )
    .await;
    let session = set_cookie(&ok, "elzevir_session").unwrap();

    let memory = send(&app, get("/equipe/admin/memory", Some(&session))).await;
    assert_eq!(memory.status(), StatusCode::FORBIDDEN);
    let anonymous = send(&app, get("/equipe/admin/memory", None)).await;
    assert_eq!(anonymous.status(), StatusCode::SEE_OTHER);
}
