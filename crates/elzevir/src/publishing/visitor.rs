// SPDX-License-Identifier: GPL-3.0-or-later
//! Visits that arrive through the library's own tunnel: who they come from, encryption
//! before the edge, and the proof that the public address leads here
//! (docs/specs/operations/tunnel.md, §2).

use super::Problem;
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse as _, Redirect, Response},
};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::sync::Semaphore;

/// Visits answered at a time; the edge waits or says that the library is busy.
const VISITS: usize = 512;
const PATIENCE: Duration = Duration::from_secs(15);

/// A question that only this server answers, asked through the public address.
#[derive(Clone)]
pub(super) struct Proof {
    path: String,
    answer: String,
}

impl Proof {
    pub(super) fn new() -> Result<Self, String> {
        Ok(Self {
            path: format!(
                "/.well-known/elzevir/{}",
                crate::backup_archive::identifier()?
            ),
            answer: crate::backup_archive::identifier()?,
        })
    }

    /// Visits `name` as a patron at home would. It sends the name and the question, no more.
    pub(super) fn ask(&self, name: &str) -> Result<(), Problem> {
        let agent =
            crate::http_client::secure_agent(0, PATIENCE).map_err(|_| Problem::NotConfirmed)?;
        let answer = agent
            .get(format!("https://{name}{}", self.path))
            .header("User-Agent", "Elzevir-operations")
            .header("Cache-Control", "no-store")
            .call();
        let mut answer = match answer {
            Ok(answer) => answer,
            Err(ureq::Error::HostNotFound) => return Err(Problem::WrongRoute),
            Err(_) => return Err(Problem::NotConfirmed),
        };
        let status = answer.status().as_u16();
        let text = answer
            .body_mut()
            .with_config()
            .limit(1024)
            .read_to_string()
            .unwrap_or_default();
        self.judge(status, &text)
    }

    /// 422 comes from a tunnel with no route for the name, 502 and 503 from a route to
    /// another port, and 530 from a name that leads to a tunnel that is not running.
    fn judge(&self, status: u16, text: &str) -> Result<(), Problem> {
        match status {
            200 if text == self.answer => Ok(()),
            404 | 502 | 503 | 530 => Err(Problem::WrongRoute),
            _ => Err(Problem::NotConfirmed),
        }
    }
}

/// What the listener of the tunnel knows about the publication in force.
#[derive(Clone)]
pub(super) struct Visits {
    names: Arc<[String]>,
    proof: Proof,
    room: Arc<Semaphore>,
}

impl Visits {
    pub(super) fn new(names: &[String], proof: Proof) -> Self {
        Self {
            names: names.into(),
            proof,
            room: Arc::new(Semaphore::new(VISITS)),
        }
    }
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// The address the edge saw. Only programs of this computer reach the listener, and the edge
/// replaces what a visitor writes in this header.
fn origin(headers: &HeaderMap) -> Option<SocketAddr> {
    let address: IpAddr = text(headers, "cf-connecting-ip")?.trim().parse().ok()?;
    Some(SocketAddr::new(address.to_canonical(), 0))
}

/// Receives one visit from the connector.
pub(super) async fn receive(
    State(visits): State<Visits>,
    mut request: Request,
    next: Next,
) -> Response {
    if request.uri().path() == visits.proof.path {
        return ([(header::CACHE_CONTROL, "no-store")], visits.proof.answer).into_response();
    }
    // Cookies never travel without encryption, so a plain visit could not even sign in.
    if text(request.headers(), "x-forwarded-proto") == Some("http")
        && let Some(host) = text(request.headers(), "host")
        && visits.names.iter().any(|name| name == host)
    {
        let path = request
            .uri()
            .path_and_query()
            .map_or("/", |path| path.as_str());
        return Redirect::permanent(&format!("https://{host}{path}")).into_response();
    }
    if let Some(address) = origin(request.headers()) {
        request.extensions_mut().insert(ConnectInfo(address));
        // The address is now the visitor's own, so nothing is left to say about who passed
        // the visit on (docs/specs/opac/restricted-pages.md, item 8).
        for name in ["x-forwarded-for", "x-real-ip", "forwarded", "via"] {
            request.headers_mut().remove(name);
        }
    }
    let Ok(_place) = visits.room.try_acquire() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, routing::get};
    use tower::ServiceExt as _;

    async fn visit(app: Router, path: &str, headers: &[(&str, &str)]) -> (u16, String, String) {
        let mut request = Request::builder().uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut request = request.body(Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 9))));
        let answer = app.oneshot(request).await.unwrap();
        let status = answer.status().as_u16();
        let place = text(answer.headers(), "location")
            .unwrap_or_default()
            .to_owned();
        let body = axum::body::to_bytes(answer.into_body(), 4096)
            .await
            .unwrap();
        (status, place, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn a_visit_keeps_its_own_address_and_arrives_encrypted() {
        let proof = Proof::new().unwrap();
        let visits = Visits::new(&["library.example.org".to_owned()], proof.clone());
        let app =
            Router::new()
                .route(
                    "/who",
                    get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move {
                        peer.ip().to_string()
                    }),
                )
                .layer(axum::middleware::from_fn_with_state(visits, receive));
        let host = ("host", "library.example.org");
        for (header, expected) in [
            ("203.0.113.7", "203.0.113.7"),
            ("::ffff:203.0.113.7", "203.0.113.7"),
            ("2001:db8::1", "2001:db8::1"),
            ("not an address", "127.0.0.1"),
        ] {
            let seen = visit(app.clone(), "/who", &[host, ("cf-connecting-ip", header)]).await;
            assert_eq!(seen, (200, String::new(), expected.to_owned()));
        }
        let plain = ("x-forwarded-proto", "http");
        let (status, place, _) = visit(app.clone(), "/who?a=1", &[host, plain]).await;
        assert_eq!(
            (status, place.as_str()),
            (308, "https://library.example.org/who?a=1")
        );
        // Another name is not sent anywhere: the application refuses it further inside.
        let (status, place, _) =
            visit(app.clone(), "/who", &[("host", "evil.example"), plain]).await;
        assert_eq!((status, place.as_str()), (200, ""));
        let (status, _, answer) = visit(app, &proof.path, &[plain]).await;
        assert_eq!((status, answer), (200, proof.answer));
    }

    #[test]
    fn only_the_right_answer_proves_the_address() {
        let proof = Proof::new().unwrap();
        assert_eq!(proof.judge(200, &proof.answer), Ok(()));
        assert_eq!(
            proof.judge(200, "a sign-in page"),
            Err(Problem::NotConfirmed)
        );
        assert_eq!(proof.judge(403, &proof.answer), Err(Problem::NotConfirmed));
        for status in [404, 502, 530] {
            assert_eq!(
                proof.judge(status, ""),
                Err(Problem::WrongRoute),
                "{status}"
            );
        }
        assert_ne!(proof.answer, Proof::new().unwrap().answer);
    }
}
