// SPDX-License-Identifier: GPL-3.0-or-later
//! Loopback TLS with ephemeral trust established only in tests.

use super::*;
use rcgen::generate_simple_self_signed;
use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

const HOST: &str = "provider.example";
const DEADLINE: Duration = Duration::from_secs(8);

struct Server {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    roots: RootCertStore,
}

impl Server {
    async fn new() -> Self {
        let identity = generate_simple_self_signed([HOST.to_owned()]).unwrap();
        let cert = identity.cert.der().clone();
        let mut roots = RootCertStore::empty();
        roots.add(cert.clone()).unwrap();
        let tls =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert],
                    PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der()).into(),
                )
                .unwrap();
        Self {
            listener: TcpListener::bind("127.0.0.1:0").await.unwrap(),
            acceptor: TlsAcceptor::from(Arc::new(tls)),
            roots,
        }
    }

    fn provider(&self, protocol: Protocol, host: &str, timeout: Duration) -> HttpsProvider {
        let addr = self.listener.local_addr().unwrap();
        let endpoint = format!("https://{host}:{}/v1/exchange", addr.port());
        HttpsProvider::build(protocol, &endpoint, "synthetic-key", timeout, |timeout| {
            Ok(builder(self.roots.clone(), timeout)?.resolve(host, addr))
        })
        .unwrap()
    }

    async fn request(&self) -> (TlsStream<TcpStream>, String, serde_json::Value) {
        let (socket, _) = self.listener.accept().await.unwrap();
        let mut stream = BufReader::new(self.acceptor.accept(socket).await.unwrap());
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            let received = stream.read_line(&mut line).await.unwrap();
            assert!(received > 0 && headers.len() < 8192);
            if line == "\r\n" {
                break;
            }
            headers.push_str(&line);
        }
        let len = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut body = vec![0; len];
        stream.read_exact(&mut body).await.unwrap();
        (
            stream.into_inner(),
            headers,
            serde_json::from_slice(&body).unwrap(),
        )
    }
}

fn success(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

async fn exchange(
    protocol: Protocol,
    response: Vec<u8>,
) -> (Result<TextReply, TransportError>, String) {
    let server = Server::new().await;
    let client = server.provider(protocol, HOST, DEADLINE);
    let serving = async {
        let (mut stream, headers, body) = server.request().await;
        assert!(headers.starts_with("POST /v1/exchange HTTP/1.1\r\n"));
        assert_eq!(body["model"], "pilot");
        stream.write_all(&response).await.unwrap();
        headers
    };
    tokio::join!(
        client.text("pilot", "instructions", "title page", 128),
        serving
    )
}

#[tokio::test]
async fn visible_credentials_and_protocol_headers_match_the_selected_format() {
    let (answer, headers) = exchange(Protocol::ChatCompletions,success(r#"{"choices":[{"message":{"role":"assistant","content":"text"},"finish_reason":"stop"}]}"#)).await;
    assert_eq!(answer.unwrap().text, "text");
    assert!(headers.contains("authorization: Bearer synthetic-key\r\n"));
    assert!(!headers.contains("x-api-key"));
    let (answer,headers) = exchange(Protocol::AnthropicMessages,success(r#"{"type":"message","role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":"text"}]}"#)).await;
    assert_eq!(answer.unwrap().text, "text");
    assert!(headers.contains("x-api-key: synthetic-key\r\n"));
    assert!(headers.contains("anthropic-version: 2023-06-01\r\n"));
    assert!(!headers.contains("authorization:"));
}

#[tokio::test]
async fn redirects_cannot_reach_a_second_listener() {
    let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let location = format!(
        "https://provider.example:{}/destination",
        other.local_addr().unwrap().port()
    );
    let response = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n"
    );
    let (reply, _) = exchange(Protocol::ChatCompletions, response.into_bytes()).await;
    assert_eq!(
        reply.err(),
        Some(TransportError::Protocol(ProviderError::Http(307)))
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), other.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn bounds_declared_and_chunked_bodies_and_discards_error_bodies() {
    let declared = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
        MAX_ENVELOPE_BYTES + 1
    )
    .into_bytes();
    let mut chunks = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10000\r\n".to_vec();
    chunks.resize(chunks.len() + MAX_ENVELOPE_BYTES, b' ');
    chunks.extend_from_slice(b"\r\n1\r\nx\r\n0\r\n\r\n");
    for wire in [declared, chunks] {
        let (result, _) = exchange(Protocol::AnthropicMessages, wire).await;
        assert_eq!(
            result.err(),
            Some(TransportError::Protocol(ProviderError::TooLarge))
        );
    }
    let wire = b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 99999999\r\n\r\n";
    let (result, _) = exchange(Protocol::ChatCompletions, wire.to_vec()).await;
    assert_eq!(
        result.err(),
        Some(TransportError::Protocol(ProviderError::RateLimited))
    );
}

#[tokio::test]
async fn a_trusted_certificate_for_another_name_is_refused() {
    let server = Server::new().await;
    let client = server.provider(Protocol::AnthropicMessages, "different.example", DEADLINE);
    let serving = async {
        let (socket, _) = server.listener.accept().await.unwrap();
        assert!(server.acceptor.accept(socket).await.is_err());
    };
    let (result, ()) = tokio::join!(
        client.text("pilot", "instructions", "evidence", 16),
        serving
    );
    assert_eq!(result.err(), Some(TransportError::Connection));
}

#[tokio::test]
async fn a_matching_name_still_requires_a_trusted_issuer() {
    let mut server = Server::new().await;
    let unrelated = generate_simple_self_signed(["other.example".to_owned()]).unwrap();
    server.roots = RootCertStore::empty();
    server.roots.add(unrelated.cert.der().clone()).unwrap();
    let client = server.provider(Protocol::AnthropicMessages, HOST, DEADLINE);
    let serving = async {
        let (socket, _) = server.listener.accept().await.unwrap();
        assert!(server.acceptor.accept(socket).await.is_err());
    };
    let (result, ()) = tokio::join!(client.text("pilot", "s", "e", 16), serving);
    assert_eq!(result.err(), Some(TransportError::Connection));
}

#[tokio::test]
async fn stalled_body_keeps_the_slot_until_cancelled_and_releases_the_connection() {
    let server = Server::new().await;
    let client = server.provider(Protocol::ChatCompletions, HOST, DEADLINE);
    let (sent, observed) = oneshot::channel();
    let serving = async {
        let (mut stream, _, _) = server.request().await;
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\n\r\nx")
            .await
            .unwrap();
        sent.send(()).unwrap();
        let end = tokio::time::timeout(DEADLINE, stream.read_u8())
            .await
            .unwrap();
        assert!(end.is_err());
        let (mut stream, _, _) = server.request().await;
        stream
            .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    };
    let caller = async {
        let mut pending = Box::pin(client.text("pilot", "s", "e", 10));
        tokio::select! {
            result = &mut pending => assert!(result.is_ok(), "first request ended before cancellation"),
            () = async { observed.await.unwrap() } => {}
        }
        assert_eq!(
            client.text("pilot", "s", "e", 10).await.err(),
            Some(TransportError::Busy)
        );
        drop(pending);
        assert_eq!(
            client.text("pilot", "s", "e", 10).await.err(),
            Some(TransportError::Protocol(ProviderError::Unauthorized))
        );
    };
    tokio::join!(serving, caller);
}

#[tokio::test]
async fn deadline_covers_a_stalled_server() {
    let server = Server::new().await;
    let client = server.provider(
        Protocol::AnthropicMessages,
        HOST,
        Duration::from_millis(100),
    );
    // The bound listener permits TCP connect but never starts the TLS handshake.
    assert_eq!(
        client.text("pilot", "s", "e", 10).await.err(),
        Some(TransportError::Timeout)
    );
}
