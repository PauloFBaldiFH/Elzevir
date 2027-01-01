// SPDX-License-Identifier: GPL-3.0-or-later
//! A server in front of this one says who the visitor is only when the library names it.

#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::net::SocketAddr;

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{HeaderMap, Request},
    routing::get,
};
use elzevir_web::{AccessPolicy, TrustedProxies, behind_proxies, restrict_access};
use tower::ServiceExt;

fn servers(named: &[&str]) -> Result<TrustedProxies, elzevir_web::AccessError> {
    let named: Vec<String> = named.iter().map(|one| (*one).to_owned()).collect();
    TrustedProxies::new(&named)
}

/// Says who the visitor is, whether it is still a visit passed on, and whether it is
/// protected; and hands out a cookie.
fn app(named: &[&str], policy: AccessPolicy) -> Router {
    let page = |ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap| async move {
        let marked = |name: &str| u8::from(headers.contains_key(name));
        let passed = marked("x-forwarded-for") | marked("x-real-ip") | marked("via");
        let protected = marked("x-elzevir-encrypted");
        (
            [("set-cookie", "a=1; Path=/")],
            format!("{} {passed} {protected}", peer.ip()),
        )
    };
    let routes = Router::new()
        .route("/", get(page))
        .route("/equipe/login", get(page));
    behind_proxies(restrict_access(routes, policy), servers(named).unwrap())
}

async fn visit(app: Router, peer: &str, path: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut request = Request::get(path).header("host", "library.example.org");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    let peer = SocketAddr::new(peer.parse().unwrap(), 9);
    request.extensions_mut().insert(ConnectInfo(peer));
    let answer = app.oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    if let Some(place) = answer.headers().get("location") {
        return (status, place.to_str().unwrap().to_owned());
    }
    let secure = answer
        .headers()
        .get("set-cookie")
        .is_some_and(|cookie| cookie.to_str().unwrap().contains("Secure"));
    let body = axum::body::to_bytes(answer.into_body(), 256).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    assert_eq!(secure, body.ends_with('1'), "{body}");
    (status, body)
}

#[tokio::test]
async fn only_a_named_server_says_who_the_visitor_is() {
    let https = ("x-forwarded-proto", "https");
    let from = |by: &'static str| ("x-forwarded-for", by);
    let named: &[&str] = &["127.0.0.1", "10.0.0.2", "10.9.0.0/16"];
    for (named, peer, headers, expected) in [
        // Nothing named: the word of whoever passes the visit on is not believed.
        (
            &[][..],
            "10.0.0.2",
            vec![from("203.0.113.7"), https],
            "10.0.0.2 1 0",
        ),
        // Someone else, who only says so.
        (
            named,
            "192.168.0.9",
            vec![from("203.0.113.7"), https],
            "192.168.0.9 1 0",
        ),
        (
            named,
            "10.0.0.2",
            vec![from("203.0.113.7"), https],
            "203.0.113.7 0 1",
        ),
        (
            named,
            "10.0.0.2",
            vec![from("203.0.113.7")],
            "203.0.113.7 0 0",
        ),
        (
            named,
            "::ffff:10.0.0.2",
            vec![from("2001:db8::7")],
            "2001:db8::7 0 0",
        ),
        // The visitor wrote the first address; the server, the last one.
        (
            named,
            "10.0.0.2",
            vec![from("10.0.0.1, 203.0.113.7")],
            "203.0.113.7 0 0",
        ),
        (
            named,
            "10.0.0.2",
            vec![from("10.0.0.1"), from("203.0.113.7")],
            "203.0.113.7 0 0",
        ),
        // Two servers, one behind the other.
        (
            named,
            "10.0.0.2",
            vec![from("8.8.8.8, 203.0.113.7, 10.9.1.1")],
            "203.0.113.7 0 0",
        ),
        // It says nothing that can be read: a visit of unknown origin, never one from inside.
        (named, "10.0.0.2", vec![], "10.0.0.2 1 0"),
        (named, "10.0.0.2", vec![from("unknown")], "10.0.0.2 1 0"),
        // The browser of this computer passes by no server.
        (named, "127.0.0.1", vec![], "127.0.0.1 0 0"),
    ] {
        let app = app(named, AccessPolicy::default());
        let seen = visit(app, peer, "/", &headers).await;
        assert_eq!(seen, (200, expected.to_owned()), "{peer} {headers:?}");
    }
}

#[tokio::test]
async fn the_limits_by_address_see_the_visitor_and_links_have_no_inner_port() {
    let through = |by: &'static str| vec![("x-forwarded-for", by), ("x-forwarded-proto", "https")];
    let staff = || {
        let policy = AccessPolicy::staff_only(&["192.168.0.0/16".to_owned()]).unwrap();
        app(&["10.0.0.2"], policy)
    };
    let inside = visit(
        staff(),
        "10.0.0.2",
        "/equipe/login",
        &through("192.168.0.9"),
    )
    .await;
    assert_eq!(inside, (200, "192.168.0.9 0 1".to_owned()));
    let outside = visit(
        staff(),
        "10.0.0.2",
        "/equipe/login",
        &through("203.0.113.7"),
    )
    .await;
    assert_eq!(outside.0, 403);

    let names = AccessPolicy::hostnames("library.example.org", "staff.example.org")
        .unwrap()
        .with_listener_addresses(
            "0.0.0.0:7390".parse().unwrap(),
            "0.0.0.0:7390".parse().unwrap(),
        );
    let app = Router::new().route("/equipe", get(|| async {}));
    let app = behind_proxies(restrict_access(app, names), servers(&["10.0.0.2"]).unwrap());
    let moved = visit(app, "10.0.0.2", "/equipe", &through("203.0.113.7")).await;
    assert_eq!(moved, (307, "//staff.example.org/equipe".to_owned()));
}

#[tokio::test]
async fn staff_that_came_protected_to_the_front_is_not_sent_elsewhere() {
    let policy = || {
        AccessPolicy::staff_here_only().with_listener_addresses(
            "0.0.0.0:7390".parse().unwrap(),
            "0.0.0.0:7391".parse().unwrap(),
        )
    };
    let from = ("x-forwarded-for", "203.0.113.7");
    let app = || app(&["127.0.0.1"], policy());
    let protected = [from, ("x-forwarded-proto", "https")];
    let seen = visit(app(), "127.0.0.1", "/equipe/login", &protected).await;
    assert_eq!(seen, (200, "203.0.113.7 0 1".to_owned()));
    let open = visit(app(), "127.0.0.1", "/equipe/login", &[from]).await;
    assert_eq!(open.0, 307);
}

#[test]
fn a_list_that_takes_in_anyone_is_refused() {
    assert!(servers(&["10.0.0.0/8", "fc00::/7", "127.0.0.1", "::1"]).is_ok());
    for wrong in [
        "0.0.0.0/0",
        "::/0",
        "0.0.0.0/1",
        "proxy.example",
        "",
        "10.0.0.2:80",
    ] {
        assert!(servers(&[wrong]).is_err(), "{wrong}");
    }
    assert!(servers(&["10.0.0.2"; 33]).is_err());
}
