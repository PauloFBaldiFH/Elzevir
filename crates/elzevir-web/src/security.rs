// SPDX-License-Identifier: GPL-3.0-or-later
//! Security headers and anti-forgery helpers.

use axum::http::{HeaderValue, header};
use axum::response::Response;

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
        "default-src 'self';{images} frame-ancestors 'none'; form-action 'self'"
    ))
    // The text is made only of the checked characters above.
    .unwrap_or(HeaderValue::from_static(DEFAULT_POLICY))
}

/// The policy without outside images.
const DEFAULT_POLICY: &str = "default-src 'self'; frame-ancestors 'none'; form-action 'self'";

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

/// Compares two tokens in time that depends only on their length.
pub(crate) fn tokens_match(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0_u8, |diff, (x, y)| diff | (x ^ y))
            == 0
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
    fn the_policy_lets_in_only_the_cover_hosts_that_are_on() {
        assert_eq!(policy(&[]), DEFAULT_POLICY);
        assert_eq!(
            policy(&[
                "https://books.google.com",
                "https://images-na.ssl-images-amazon.com"
            ]),
            "default-src 'self'; img-src 'self' https://books.google.com \
             https://images-na.ssl-images-amazon.com; frame-ancestors 'none'; \
             form-action 'self'"
        );
        // Anything else than a plain https origin is left out.
        assert_eq!(
            policy(&["http://x.example", "https://x.example; script-src *", "*"]),
            DEFAULT_POLICY
        );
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
