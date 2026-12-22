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
            .map_or(0, |len| len.parse().unwrap());
        let mut body = vec![0; len];
        stream.read_exact(&mut body).await.unwrap();
        let body = if headers.starts_with("GET ") {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&body).unwrap()
        };
        (stream.into_inner(), headers, body)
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
    assert_eq!(result.err(), Some(TransportError::Unreachable));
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
    assert_eq!(result.err(), Some(TransportError::Unreachable));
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
async fn a_reply_cut_after_the_request_counts_as_sent() {
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\n\r\nx".to_vec();
    let (result, _) = exchange(Protocol::ChatCompletions, wire).await;
    let error = result.err().unwrap();
    assert_eq!(error, TransportError::Connection);
    assert!(!error.nothing_sent());
    assert!(!TransportError::Timeout.nothing_sent());
    assert!(!TransportError::Protocol(ProviderError::Unauthorized).nothing_sent());
    assert!(TransportError::Unreachable.nothing_sent());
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

#[tokio::test]
async fn a_text_only_profile_refuses_photos_before_decoding_or_sending() {
    let server = Server::new().await;
    let client = server.provider(Protocol::ChatCompletions, HOST, DEADLINE);
    let result = client
        .photos("instructions", "title page", vec![vec![0]], 128)
        .await;
    assert_eq!(result.err(), Some(PhotoError::NotEnabled));
    assert!(
        tokio::time::timeout(Duration::from_millis(25), server.listener.accept())
            .await
            .is_err()
    );
}

fn photo(width: u32, height: u32) -> Vec<u8> {
    let mut jpeg = Vec::new();
    let pixels = image::GrayImage::from_fn(width, height, |x, y| {
        image::Luma([if x == y { 0 } else { 255 }])
    });
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&pixels)
        .unwrap();
    jpeg
}

#[tokio::test]
async fn both_vision_formats_send_only_ordered_oriented_pixels() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::GenericImageView;
    let mut page = photo(12, 18);
    // Orientation 6 in a little-endian TIFF IFD. The comment and trailer are private.
    let mut metadata=b"\xff\xe1\x00\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
    metadata.extend_from_slice(b"\xff\xfe\x00\x0ePRIVATE-DATA");
    page.splice(2..2, metadata);
    page.extend_from_slice(b"PRIVATE-DATA");
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let server = Server::new().await;
        let client = server
            .provider(protocol, HOST, DEADLINE)
            .with_vision_model("vision-pilot")
            .unwrap();
        let serving = async {
            let (mut stream, _, body) = server.request().await;
            assert_eq!(body["model"], "vision-pilot");
            let parts = body["messages"].as_array().unwrap().last().unwrap()["content"]
                .as_array()
                .unwrap();
            assert_eq!(parts.len(), 3);
            assert_eq!(
                parts[0],
                serde_json::json!({"type":"text","text":"Title and CIP"})
            );
            for (part, dimensions) in parts.iter().skip(1).zip([(18, 12), (7, 9)]) {
                let encoded = match protocol {
                    Protocol::ChatCompletions => {
                        assert_eq!(part["type"], "image_url");
                        part["image_url"]["url"]
                            .as_str()
                            .unwrap()
                            .strip_prefix("data:image/jpeg;base64,")
                            .unwrap()
                    }
                    Protocol::AnthropicMessages => {
                        assert_eq!(part["type"], "image");
                        assert_eq!(part["source"]["media_type"], "image/jpeg");
                        assert_eq!(part["source"]["type"], "base64");
                        part["source"]["data"].as_str().unwrap()
                    }
                };
                let sent = STANDARD.decode(encoded).unwrap();
                assert!(!sent.windows(12).any(|w| w == b"PRIVATE-DATA"));
                assert_eq!(
                    image::load_from_memory(&sent).unwrap().dimensions(),
                    dimensions
                );
            }
            let text = include_str!("../../../../tests/title-page.json");
            let reply = match protocol {
                Protocol::ChatCompletions => {
                    serde_json::json!({"choices":[{"message":{"role":"assistant","content":text},"finish_reason":"stop"}]})
                }
                Protocol::AnthropicMessages => {
                    serde_json::json!({"type":"message","role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":text}]})
                }
            };
            stream
                .write_all(&success(&reply.to_string()))
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(
            client.photos(
                "trusted",
                "Title and CIP",
                vec![page.clone(), photo(7, 9)],
                512
            ),
            serving
        );
        let proposal = crate::validate_proposal(result.unwrap().text.as_bytes()).unwrap();
        assert_eq!(proposal.work_title(), Some("The Library of Tides"));
    }
}

#[tokio::test]
async fn bad_evidence_is_refused_before_a_network_exchange() {
    let server = Server::new().await;
    let client = server
        .provider(Protocol::AnthropicMessages, HOST, DEADLINE)
        .with_vision_model("vision")
        .unwrap();
    for (photos, error) in [
        (vec![], PhotoError::InvalidPhoto),
        (
            vec![b"this is not a photograph".to_vec()],
            PhotoError::InvalidPhoto,
        ),
        (vec![photo(3, 4); 4], PhotoError::TooLarge),
        (vec![vec![0; 2 * 1024 * 1024 + 1]], PhotoError::TooLarge),
        (
            vec![vec![0; 2 * 1024 * 1024], vec![0; 2 * 1024 * 1024], vec![1]],
            PhotoError::TooLarge,
        ),
        (vec![photo(3073, 1)], PhotoError::TooLarge),
    ] {
        assert_eq!(client.photos("s", "e", photos, 10).await.err(), Some(error));
    }
    let hold = client.slot.try_acquire().unwrap();
    assert_eq!(
        client.photos("s", "e", vec![photo(2, 3)], 10).await.err(),
        Some(PhotoError::Exchange(TransportError::Busy))
    );
    drop(hold);
    assert!(
        tokio::time::timeout(Duration::from_millis(25), server.listener.accept())
            .await
            .is_err()
    );
}

#[test]
fn a_deadline_in_the_preparation_queue_cannot_start_a_request() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    rt.block_on(async {
        let server = Server::new().await;
        let client = server
            .provider(Protocol::AnthropicMessages, HOST, Duration::from_millis(50))
            .with_vision_model("vision")
            .unwrap();
        let (started, ready) = oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let blocker = tokio::task::spawn_blocking(move || {
            started.send(()).unwrap();
            wait.recv().unwrap();
        });
        ready.await.unwrap();
        let result = client.photos("s", "e", vec![photo(10, 12)], 10).await;
        release.send(()).unwrap();
        blocker.await.unwrap();
        assert_eq!(
            result.err(),
            Some(PhotoError::Exchange(TransportError::Timeout))
        );
        let _permit = tokio::time::timeout(DEADLINE, client.slot.acquire())
            .await
            .unwrap()
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(25), server.listener.accept())
                .await
                .is_err()
        );
    });
}

mod capture;
mod dialogue;
mod probe;

mod suggestions;
