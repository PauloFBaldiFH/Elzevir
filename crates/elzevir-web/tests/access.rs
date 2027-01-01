// SPDX-License-Identifier: GPL-3.0-or-later
//! Listener and Host boundaries apply before any staff handler.

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
    routing::get,
};
use elzevir_web::{AccessPolicy, encrypted_access, encrypted_network, restrict_access};
use tower::ServiceExt;

fn app(policy: AccessPolicy) -> Router {
    restrict_access(
        Router::new()
            .route("/", get(|| async { "catalog" }))
            .route(
                "/equipe/login",
                get(|| async { "staff" }).post(|| async { "staff" }),
            )
            .route("/static/style.css", get(|| async { "asset" })),
        policy,
    )
}

#[tokio::test]
async fn hostname_policy_is_enforced_for_staff_posts_assets_and_absolute_uris() {
    let router = app(AccessPolicy::hostnames("catalog.example", "staff.example").unwrap());
    for (path, host, expected) in [
        ("/", "catalog.example:8080", StatusCode::OK),
        ("/equipe/login", "catalog.example", StatusCode::NOT_FOUND),
        ("/equipe/login", "STAFF.EXAMPLE.", StatusCode::OK),
        ("/", "staff.example", StatusCode::NOT_FOUND),
        ("/static/style.css", "staff.example", StatusCode::OK),
        ("/equipe/login", "other.example", StatusCode::NOT_FOUND),
        (
            "http://catalog.example/equipe/login",
            "staff.example",
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let response = router
            .clone()
            .oneshot(
                Request::post(path)
                    .method(if path == "/equipe/login" {
                        "POST"
                    } else {
                        "GET"
                    })
                    .header("host", host)
                    .header("x-forwarded-host", "staff.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{path} {host}");
        assert!(response.headers().contains_key("x-content-type-options"));
    }
    let duplicate = Request::get("/equipe/login")
        .header("host", "staff.example")
        .header("host", "catalog.example")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.oneshot(duplicate).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn malformed_authorities_and_encoded_paths_cannot_reach_staff() {
    let router = app(AccessPolicy::hostnames("catalog.example", "staff.example").unwrap());
    for host in [
        "staff.example:0",
        "staff.example:abc",
        "staff.example:65536",
        "user@staff.example",
        "staff.example..",
    ] {
        let request = Request::get("/equipe/login")
            .header("host", host)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::BAD_REQUEST,
            "{host}"
        );
    }
    for path in [
        "/eq%75ipe/login",
        "/equipe%2flogin",
        "//equipe/login",
        "/equipe/login",
    ] {
        let request = Request::get(path)
            .header("host", "catalog.example")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}

#[tokio::test]
async fn separate_listener_uses_the_tcp_peer_and_ignores_forwarded_addresses() {
    let catalog = app(AccessPolicy::catalog_only());
    assert_eq!(
        catalog
            .oneshot(Request::get("/equipe/login").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let staff =
        app(
            AccessPolicy::staff_only(&["192.0.2.0/24".to_owned(), "2001:db8::/32".to_owned()])
                .unwrap(),
        );
    for (peer, expected) in [
        (Some("192.0.2.10:9000"), StatusCode::OK),
        (Some("[::ffff:192.0.2.10]:9000"), StatusCode::OK),
        (Some("[2001:db8::10]:9000"), StatusCode::OK),
        (Some("198.51.100.10:9000"), StatusCode::FORBIDDEN),
        (None, StatusCode::FORBIDDEN),
    ] {
        let mut request = Request::get("/equipe/login")
            .header("x-forwarded-for", "192.0.2.10")
            .body(Body::empty())
            .unwrap();
        if let Some(peer) = peer {
            request
                .extensions_mut()
                .insert(ConnectInfo(peer.parse::<std::net::SocketAddr>().unwrap()));
        }
        assert_eq!(
            staff.clone().oneshot(request).await.unwrap().status(),
            expected
        );
    }
    let unrestricted = app(AccessPolicy::staff_only(&[]).unwrap());
    assert_eq!(
        unrestricted
            .clone()
            .oneshot(Request::get("/equipe/login").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        unrestricted
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[test]
fn invalid_hosts_networks_and_oversized_lists_are_refused() {
    for host in [
        "https://staff.example",
        "staff.example/path",
        "staff.example:80",
        "user@staff.example",
        "*.example",
        "a..example",
        "-bad.example",
        "staff\r\n.example",
        "équipe.example",
    ] {
        assert!(AccessPolicy::hostnames("catalog.example", host).is_err());
    }
    assert!(AccessPolicy::hostnames("EXAMPLE.", "example").is_err());
    for network in [
        "192.0.2.0/33",
        "::/129",
        "any",
        "192.0.2.1/-1",
        "192.0.2.0/24/trailing",
    ] {
        assert!(AccessPolicy::staff_only(&[network.to_owned()]).is_err());
    }
    assert!(AccessPolicy::staff_only(&vec!["127.0.0.1".to_owned(); 33]).is_err());
}

#[tokio::test]
async fn split_navigation_redirects_without_serving_staff_handlers_on_catalog() {
    let hosts = app(AccessPolicy::hostnames("catalog.example", "staff.example")
        .unwrap()
        .with_listener_addresses(
            "0.0.0.0:8080".parse().unwrap(),
            "0.0.0.0:8080".parse().unwrap(),
        ));
    let ports = app(AccessPolicy::catalog_only().with_listener_addresses(
        "[::]:8080".parse().unwrap(),
        "0.0.0.0:8081".parse().unwrap(),
    ));
    let staff = app(AccessPolicy::staff_only(&[])
        .unwrap()
        .with_listener_addresses(
            "[::]:8080".parse().unwrap(),
            "0.0.0.0:8081".parse().unwrap(),
        ));
    for (router, host, path, target) in [
        (
            hosts.clone(),
            "catalog.example",
            "/equipe",
            "//staff.example:8080/equipe",
        ),
        (
            hosts,
            "staff.example",
            "/record/1?format=turtle",
            "//catalog.example:8080/record/1?format=turtle",
        ),
        (
            ports,
            "localhost:8080",
            "/equipe",
            "//localhost:8081/equipe",
        ),
        (staff, "[::1]:8081", "/", "//[::1]:8080/"),
    ] {
        let response = router
            .oneshot(
                Request::get(path)
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(response.headers().get("location").unwrap(), target);
    }
}

#[tokio::test]
async fn navigation_keeps_methods_hosts_and_staff_routes_restricted() {
    let catalog = "0.0.0.0:8080".parse().unwrap();
    let staff = "0.0.0.0:8081".parse().unwrap();
    let hosts = AccessPolicy::hostnames("catalog.example", "staff.example")
        .unwrap()
        .with_listener_addresses(catalog, staff);
    let ports = AccessPolicy::catalog_only().with_listener_addresses(catalog, staff);
    for (policy, method, path, host, expected) in [
        (
            hosts.clone(),
            "POST",
            "/equipe",
            "catalog.example",
            StatusCode::NOT_FOUND,
        ),
        (
            hosts.clone(),
            "GET",
            "/equipe/login",
            "catalog.example",
            StatusCode::NOT_FOUND,
        ),
        (
            hosts.clone(),
            "GET",
            "/equipe",
            "unknown.example",
            StatusCode::NOT_FOUND,
        ),
        (
            hosts,
            "GET",
            "/equipe",
            "catalog.example:abc",
            StatusCode::BAD_REQUEST,
        ),
        (
            ports.clone(),
            "POST",
            "/equipe",
            "localhost",
            StatusCode::NOT_FOUND,
        ),
        (
            ports.clone(),
            "GET",
            "/equipe/login",
            "localhost",
            StatusCode::NOT_FOUND,
        ),
        (
            ports.clone(),
            "GET",
            "/equipe",
            "user@localhost",
            StatusCode::BAD_REQUEST,
        ),
        (
            ports.clone(),
            "GET",
            "/equipe",
            "localhost:0",
            StatusCode::BAD_REQUEST,
        ),
        (
            ports
                .clone()
                .with_listener_addresses(catalog, "127.0.0.1:0".parse().unwrap()),
            "GET",
            "/equipe",
            "localhost",
            StatusCode::NOT_FOUND,
        ),
    ] {
        let response = app(policy)
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{method} {path} {host}");
        assert!(!response.headers().contains_key("location"));
        assert!(response.headers().contains_key("x-content-type-options"));
    }
    let duplicate = Request::get("/equipe")
        .header("host", "localhost")
        .header("host", "other.example")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app(ports).oneshot(duplicate).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn specific_listener_address_wins_over_request_host() {
    for (destination, expected) in [
        ("127.0.0.1:8081", "//127.0.0.1:8081/equipe"),
        ("[::1]:8081", "//[::1]:8081/equipe"),
    ] {
        let policy = AccessPolicy::catalog_only().with_listener_addresses(
            "127.0.0.1:8080".parse().unwrap(),
            destination.parse().unwrap(),
        );
        let response = app(policy)
            .oneshot(
                Request::get("/equipe")
                    .header("host", "other.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(response.headers().get("location").unwrap(), expected);
    }
}

/// The server's own HTTPS listener, over a page that sets cookies and tells what it received.
fn published(policy: AccessPolicy) -> Router {
    let page = |headers: axum::http::HeaderMap| async move {
        let marks = headers.get_all("x-elzevir-encrypted").iter().count();
        (
            axum::response::AppendHeaders([
                ("set-cookie", "a=1; Path=/; HttpOnly"),
                ("set-cookie", "b=2; Path=/; Secure"),
            ]),
            marks.to_string(),
        )
    };
    let routes = Router::new()
        .route("/", get(page))
        .route("/equipe/login", get(page));
    restrict_access(
        encrypted_access(routes, &["library.example.org".to_owned()]),
        policy,
    )
}

fn visit(host: &str, path: &str) -> axum::http::Result<Request<Body>> {
    Request::get(path)
        .header("host", host)
        .header("x-elzevir-encrypted", "forged")
        .body(Body::empty())
}

#[tokio::test]
async fn the_published_address_answers_only_by_its_name_and_only_the_catalog() {
    let router = published(AccessPolicy::catalog_only());
    for (host, path, expected) in [
        ("library.example.org", "/", StatusCode::OK),
        ("LIBRARY.example.org:443", "/", StatusCode::OK),
        ("other.example.org", "/", StatusCode::MISDIRECTED_REQUEST),
        ("192.0.2.7", "/", StatusCode::MISDIRECTED_REQUEST),
        (
            "library.example.org",
            "/equipe/login",
            StatusCode::NOT_FOUND,
        ),
        ("library.example.org", "/equipe", StatusCode::NOT_FOUND),
    ] {
        let response = router
            .clone()
            .oneshot(visit(host, path).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{host} {path}");
        assert!(response.headers().contains_key("x-content-type-options"));
    }
}

#[tokio::test]
async fn cookies_of_an_encrypted_visit_never_travel_without_encryption() {
    let answer = published(AccessPolicy::default())
        .oneshot(visit("library.example.org", "/equipe/login").unwrap())
        .await
        .unwrap();
    let cookies: Vec<_> = answer.headers().get_all("set-cookie").iter().collect();
    assert_eq!(
        cookies,
        ["a=1; Path=/; HttpOnly; Secure", "b=2; Path=/; Secure"]
    );
    let body = axum::body::to_bytes(answer.into_body(), 16).await.unwrap();
    assert_eq!(
        &body[..],
        b"1",
        "the mark is the server's, not the visitor's"
    );
}

#[tokio::test]
async fn a_visitor_of_the_local_address_cannot_claim_encryption() {
    let router = restrict_access(
        Router::new().route(
            "/",
            get(|headers: axum::http::HeaderMap| async move {
                headers.contains_key("x-elzevir-encrypted").to_string()
            }),
        ),
        AccessPolicy::default(),
    );
    let answer = router
        .oneshot(visit("127.0.0.1", "/").unwrap())
        .await
        .unwrap();
    let body = axum::body::to_bytes(answer.into_body(), 16).await.unwrap();
    assert_eq!(&body[..], b"false");
}

#[tokio::test]
async fn beside_a_protected_address_the_staff_enters_by_it_or_on_this_computer() {
    let router = app(AccessPolicy::staff_here_only().with_listener_addresses(
        "0.0.0.0:7390".parse().unwrap(),
        "0.0.0.0:7391".parse().unwrap(),
    ));
    let ask = |method: &str, peer: &str, path: &str, by: Option<&str>| {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("host", "192.168.0.10:7390");
        if let Some(by) = by {
            request = request.header("x-forwarded-for", by);
        }
        let mut request = request.body(Body::empty()).unwrap();
        let peer: std::net::SocketAddr = peer.parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        router.clone().oneshot(request)
    };
    let protected = Some("https://192.168.0.10:7391/equipe/login?next=1");
    for (method, peer, path, by, status, place) in [
        ("GET", "127.0.0.1:9", "/equipe/login", None, 200, None),
        ("POST", "[::1]:9", "/equipe/login", None, 200, None),
        ("GET", "192.168.0.20:9", "/", None, 200, None),
        (
            "GET",
            "192.168.0.20:9",
            "/static/style.css",
            None,
            200,
            None,
        ),
        (
            "GET",
            "192.168.0.20:9",
            "/equipe/login?next=1",
            None,
            307,
            protected,
        ),
        (
            "HEAD",
            "192.168.0.20:9",
            "/equipe/login?next=1",
            None,
            307,
            protected,
        ),
        // A password sent without protection is not even read.
        ("POST", "192.168.0.20:9", "/equipe/login", None, 404, None),
        // A program of this computer that brings someone else is not this computer.
        (
            "POST",
            "127.0.0.1:9",
            "/equipe/login",
            Some("192.168.0.20"),
            404,
            None,
        ),
    ] {
        let answer = ask(method, peer, path, by).await.unwrap();
        assert_eq!(answer.status(), status, "{method} {peer} {path}");
        let said = answer
            .headers()
            .get("location")
            .map(|place| place.to_str().unwrap());
        assert_eq!(said, place, "{method} {peer} {path}");
    }
}

#[tokio::test]
async fn the_protected_address_keeps_cookies_from_travelling_in_the_open() {
    let routes = Router::new().route(
        "/equipe/login",
        get(|headers: axum::http::HeaderMap| async move {
            let marks = headers.get_all("x-elzevir-encrypted").iter().count();
            ([("set-cookie", "a=1; Path=/; HttpOnly")], marks.to_string())
        }),
    );
    let answer = restrict_access(encrypted_network(routes), AccessPolicy::default())
        .oneshot(visit("192.168.0.10:7391", "/equipe/login").unwrap())
        .await
        .unwrap();
    assert_eq!(
        answer.headers()["set-cookie"],
        "a=1; Path=/; HttpOnly; Secure"
    );
    let body = axum::body::to_bytes(answer.into_body(), 16).await.unwrap();
    assert_eq!(&body[..], b"1");
}
