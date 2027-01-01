// SPDX-License-Identifier: GPL-3.0-or-later
//! Security headers and anti-forgery helpers.

use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use elzevir_app::accounts::SendId;

/// The page security policy: everything from the server itself, and images also from
/// `image_hosts`, the hosts of the outside cover sources that are on (covers.md,
/// item 12). A host that is not a plain `https://` origin is left out.
pub(crate) fn policy(image_hosts: &[&str]) -> HeaderValue {
    let hosts: String = image_hosts
        .iter()
        .filter(|host| {
            host.strip_prefix("https://").is_some_and(|name| {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-.".contains(&byte))
            })
        })
        .fold(String::new(), |mut hosts, host| {
            hosts.push(' ');
            hosts.push_str(host);
            hosts
        });
    let images = if hosts.is_empty() {
        String::new()
    } else {
        format!(" img-src 'self'{hosts};")
    };
    HeaderValue::from_str(&format!(
        "default-src 'self';{images} base-uri 'self'; frame-ancestors 'none'; form-action 'self'"
    ))
    // The text is made only of the checked characters above.
    .unwrap_or(HeaderValue::from_static(DEFAULT_POLICY))
}

/// The policy without outside images.
const DEFAULT_POLICY: &str =
    "default-src 'self'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'";

/// [`headers`] with the server's own page policy, which lets in the images of the outside
/// cover sources that are on.
pub(crate) async fn page_headers(
    axum::extract::State(state): axum::extract::State<crate::AppState>,
    mut response: Response,
) -> Response {
    response
        .headers_mut()
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(state.policy);
    headers(response).await
}

/// Adds the security headers every response carries. A response that set its own policy
/// or framing, such as a repository file shown in the record's panel, keeps it.
pub(crate) async fn headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(DEFAULT_POLICY));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers
        .entry(header::X_FRAME_OPTIONS)
        .or_insert(HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    response
}

/// Who the answers of an address are for (docs/specs/circulation/lgpd.md, item 17). The
/// kind of route decides what the browser may keep, in this one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteClass {
    /// The public catalogue, its protocols and the static files: handlers decide caching.
    Public,
    /// The staff interface, the patron's account and the patron's API, where an answer
    /// may hold patron data; and any address not declared public.
    Private,
}

/// The first path segments that are public. `api` is public except the patron's part.
const PUBLIC_SEGMENTS: [&str; 20] = [
    "",
    "api",
    "bibframe",
    "capa",
    "cgi-bin",
    "listas",
    "media",
    "news",
    "oai",
    "opensearch.xml",
    "page",
    "popular",
    "record",
    "repository",
    "robots.txt",
    "search",
    "sitemap",
    "sitemap.xml",
    "sru",
    "static",
];

impl RouteClass {
    /// The class of the route at `path`. An address this list does not know is private,
    /// so that a new route keeps nothing in the browser until it is declared public.
    pub(crate) fn of(path: &str) -> Self {
        let mut segments = path.trim_start_matches('/').split('/');
        let first = segments.next().unwrap_or_default();
        let patron_api =
            first == "api" && segments.next() == Some("v1") && segments.next() == Some("patron");
        if PUBLIC_SEGMENTS.contains(&first) && !patron_api {
            Self::Public
        } else {
            Self::Private
        }
    }
}

/// Says to the page that asked that a file came in place of the next page. A browser tells a
/// page nothing of what it saves, and the page would go on waiting for the answer of the form,
/// refusing to send it again (`assets/prefetch.js`; docs/specs/interface/interaction-patterns.md,
/// 1.10, item 6). It holds no data and lasts seconds.
const FILE_CAME: &str = "elzevir_file_came=1; Path=/equipe; Max-Age=30; SameSite=Strict";

/// The addresses that end a session (docs/specs/circulation/lgpd.md, item 18).
const SIGN_OUT: [&str; 3] = ["/equipe/logout", "/conta/sair", "/autoatendimento/sair"];

/// Keeps the answers of the private areas out of the browser's caches: `no-store` on each
/// one that did not set a policy of its own, and `Clear-Site-Data: "cache"` on signing
/// out (docs/specs/circulation/lgpd.md, items 17 and 18).
pub(crate) async fn keep_private(request: Request, next: Next) -> Response {
    let class = RouteClass::of(request.uri().path());
    let shows_patron_data = crate::screens::shows_patron_data(request.uri().path());
    let posted = request.method() == Method::POST;
    let leaving = posted && SIGN_OUT.contains(&request.uri().path());
    let mut response = next.run(request).await;
    // The address of a module that is off answers as one that never existed.
    let leaving = leaving && response.status() != StatusCode::NOT_FOUND;
    let headers = response.headers_mut();
    if class == RouteClass::Private {
        headers
            .entry(header::CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-store"));
    }
    if posted && headers.contains_key(header::CONTENT_DISPOSITION) {
        headers.append(header::SET_COOKIE, HeaderValue::from_static(FILE_CAME));
    }
    // A route the registry marks as showing patron data keeps nothing, whatever its handler
    // said (lgpd.md, item 29).
    if shows_patron_data && !says_no_store(headers.get(header::CACHE_CONTROL)) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    if leaving {
        headers.insert(
            HeaderName::from_static("clear-site-data"),
            HeaderValue::from_static("\"cache\""),
        );
    }
    response
}

/// Whether a `Cache-Control` value forbids keeping the answer.
fn says_no_store(policy: Option<&HeaderValue>) -> bool {
    policy
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').any(|part| part.trim() == "no-store"))
}

/// Compares two tokens in time that depends only on their length.
pub(crate) fn tokens_match(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0_u8, |diff, (x, y)| diff | (x ^ y))
            == 0
}

/// The name of a form's sending, so that a form sent twice writes once: the one it already has,
/// when it is shown again after a refusal, or a new one. Without randomness it is empty, and the
/// form is sent as before.
pub(crate) fn sending(posted: &str) -> String {
    SendId::parse(posted).map_or_else(
        || random_token().unwrap_or_default(),
        |send| send.as_str().to_owned(),
    )
}

/// A fresh 256-bit random token, hex-encoded.
pub(crate) fn random_token() -> Result<String, getrandom::Error> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)?;
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        for nibble in [byte >> 4, byte & 0x0f] {
            token.push(char::from(
                HEX.get(usize::from(nibble)).copied().unwrap_or(b'0'),
            ));
        }
    }
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_is_private_unless_it_is_declared_public() {
        for path in [
            "/equipe",
            "/equipe/leitores/1",
            "/equipe/login",
            "/conta",
            "/conta/reservas/3/cancelar",
            "/api/v1/patron/loans",
            "/api/v1/patron",
            "/a-new-area",
            "/equipes",
        ] {
            assert_eq!(RouteClass::of(path), RouteClass::Private, "{path}");
        }
        for path in [
            "/",
            "/search",
            "/record/7",
            "/static/elzevir.css",
            "/api/v1/search",
            "/api/v1/instances/7",
            "/api/v1/patrons-of-the-arts",
            "/listas/2",
            "/robots.txt",
            "/sitemap/2",
            "/cgi-bin/koha/opac-detail.pl",
        ] {
            assert_eq!(RouteClass::of(path), RouteClass::Public, "{path}");
        }
    }

    #[test]
    fn the_policy_lets_in_only_the_cover_hosts_that_are_on() {
        assert_eq!(policy(&[]), DEFAULT_POLICY);
        assert_eq!(
            policy(&[
                "https://books.google.com",
                "https://images-na.ssl-images-amazon.com"
            ]),
            "default-src 'self'; img-src 'self' https://books.google.com \
             https://images-na.ssl-images-amazon.com; base-uri 'self'; \
             frame-ancestors 'none'; form-action 'self'"
        );
        // Anything else than a plain https origin is left out.
        assert_eq!(
            policy(&["http://x.example", "https://x.example; script-src *", "*"]),
            DEFAULT_POLICY
        );
    }

    #[test]
    fn only_a_policy_with_no_store_keeps_nothing() {
        let says = |value: &str| says_no_store(Some(&HeaderValue::from_str(value).unwrap()));
        assert!(says("no-store"));
        assert!(says("private, no-store"));
        assert!(!says("private, max-age=86400"));
        assert!(!says("no-store-ish"));
        assert!(!says_no_store(None));
    }

    #[test]
    fn tokens_match_only_when_equal() {
        assert!(tokens_match("abc", "abc"));
        assert!(!tokens_match("abc", "abd"));
        assert!(!tokens_match("abc", "abcd"));
        assert!(!tokens_match("", "a"));
    }

    #[test]
    fn random_tokens_are_long_and_distinct() {
        let a = random_token().unwrap();
        let b = random_token().unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }
}
