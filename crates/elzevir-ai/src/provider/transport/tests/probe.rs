// SPDX-License-Identifier: GPL-3.0-or-later
//! The model list and the connection test over the local TLS peer.

use serde_json::{Value, json};

use super::*;

const CHAT: Protocol = Protocol::ChatCompletions;
const MESSAGES: Protocol = Protocol::AnthropicMessages;

/// A provider at the path its protocol documents, so that it has a model list.
fn provider(server: &Server, protocol: Protocol) -> HttpsProvider {
    let mut client = server.provider(protocol, HOST, DEADLINE);
    client.endpoint.set_path(match protocol {
        CHAT => "/v1/chat/completions",
        MESSAGES => "/v1/messages",
    });
    client
}

fn text(protocol: Protocol, text: &str) -> Vec<u8> {
    let body = match protocol {
        CHAT => json!({"choices":[{"finish_reason":"stop",
            "message":{"role":"assistant","content":text}}]}),
        MESSAGES => json!({"type":"message","role":"assistant","stop_reason":"end_turn",
            "content":[{"type":"text","text":text}]}),
    };
    success(&body.to_string())
}

fn call(protocol: Protocol, word: &str) -> Vec<u8> {
    let body = match protocol {
        CHAT => json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant",
            "content":null,"tool_calls":[{"id":"c1","type":"function","function":{
                "name":"connection_check","arguments":json!({"word":word}).to_string()}}]}}]}),
        MESSAGES => json!({"type":"message","role":"assistant","stop_reason":"tool_use",
            "content":[{"type":"tool_use","id":"c1","name":"connection_check",
                "input":{"word":word}}]}),
    };
    success(&body.to_string())
}

fn status(code: u16) -> Vec<u8> {
    format!("HTTP/1.1 {code} Refused\r\nContent-Length: 7\r\n\r\nprivate").into_bytes()
}

fn list() -> Vec<u8> {
    success(r#"{"data":[{"id":"pilot"},{"id":"other"}]}"#)
}

/// Runs the test against the given replies, one for each request in order.
async fn probe(protocol: Protocol, replies: Vec<Vec<u8>>) -> (Probe, Vec<(String, Value)>) {
    let server = Server::new().await;
    let client = provider(&server, protocol);
    let serving = async {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut stream, headers, body) = server.request().await;
            stream.write_all(&reply).await.unwrap();
            requests.push((headers, body));
        }
        requests
    };
    let (probe, requests) = tokio::join!(client.probe("pilot"), serving);
    // Nothing beyond the expected requests was sent.
    let more = tokio::time::timeout(Duration::from_millis(25), server.listener.accept());
    assert!(more.await.is_err());
    (probe, requests)
}

#[tokio::test]
async fn a_capable_model_passes_every_step_with_synthetic_content_only() {
    for protocol in [CHAT, MESSAGES] {
        let (probe, requests) = probe(
            protocol,
            vec![
                list(),
                text(protocol, "ready"),
                call(protocol, "atlas"),
                text(protocol, "Yellow, blue, red."),
            ],
        )
        .await;
        assert_eq!(probe.models.unwrap().names, ["pilot", "other"]);
        assert_eq!(
            (probe.answer, probe.tool, probe.image),
            (Check::Passed, Check::Passed, Check::Passed)
        );
        assert_eq!(probe.dialect, ChatDialect::OpenAi);

        let (path, secret) = match protocol {
            CHAT => (
                "GET /v1/models HTTP/1.1",
                "authorization: Bearer synthetic-key",
            ),
            MESSAGES => (
                "GET /v1/models?limit=1000 HTTP/1.1",
                "x-api-key: synthetic-key",
            ),
        };
        assert!(requests[0].0.starts_with(path), "{}", requests[0].0);
        assert!(requests[0].0.contains(secret));
        assert!(
            requests[1..]
                .iter()
                .all(|(_, body)| body["model"] == "pilot")
        );
        assert_eq!(requests[2].1["tools"].as_array().unwrap().len(), 1);
        assert!(requests[3].1.to_string().contains("image/jpeg"));
    }
}

#[tokio::test]
async fn a_model_without_the_capabilities_is_told_apart_from_a_failure() {
    let (probe, _) = probe(
        CHAT,
        vec![
            status(404),
            text(CHAT, "ready"),
            text(CHAT, "I would call the tool with atlas."),
            status(400),
        ],
    )
    .await;
    assert_eq!(probe.models, Err(ProviderError::Http(404).into()));
    assert_eq!(probe.answer, Check::Passed);
    assert_eq!(probe.tool, Check::NotShown);
    assert_eq!(probe.image, Check::Failed(ProviderError::Http(400).into()));
}

#[tokio::test]
async fn a_wrong_word_or_wrong_colors_prove_nothing() {
    let replies = vec![
        list(),
        text(MESSAGES, "ready"),
        call(MESSAGES, "other"),
        text(MESSAGES, "red, green, blue"),
    ];
    let (probe, _) = probe(MESSAGES, replies).await;
    assert_eq!(
        (probe.tool, probe.image),
        (Check::NotShown, Check::NotShown)
    );
}

#[tokio::test]
async fn the_other_dialect_is_tried_once_and_kept_when_it_works() {
    let (found, requests) = probe(
        CHAT,
        vec![
            list(),
            status(422),
            text(CHAT, "ready"),
            call(CHAT, "atlas"),
            text(CHAT, "yellow blue red"),
        ],
    )
    .await;
    assert_eq!(found.dialect, ChatDialect::Compatible);
    assert_eq!(found.image, Check::Passed);
    assert!(requests[1].1.get("max_completion_tokens").is_some());
    for (_, body) in &requests[2..] {
        assert!(body.get("max_tokens").is_some());
        assert!(body.get("max_completion_tokens").is_none());
        assert!(body.get("stream_options").is_none());
    }

    let (refused, _) = probe(CHAT, vec![list(), status(400), status(400)]).await;
    assert_eq!(
        refused.answer,
        Check::Failed(ProviderError::Http(400).into())
    );
    assert_eq!(refused.dialect, ChatDialect::OpenAi);
    assert_eq!(refused.tool, Check::Skipped);

    // Messages has a single dialect.
    let (single, _) = probe(MESSAGES, vec![list(), status(400)]).await;
    assert_eq!(single.image, Check::Skipped);
}

#[tokio::test]
async fn a_refused_key_stops_the_test_and_never_shows_the_provider_text() {
    for (code, error) in [
        (401, ProviderError::Unauthorized),
        (429, ProviderError::RateLimited),
        (529, ProviderError::Unavailable),
    ] {
        let (probe, _) = probe(CHAT, vec![status(code), status(code)]).await;
        assert_eq!(probe.models, Err(error.into()));
        assert_eq!(probe.answer, Check::Failed(error.into()));
        assert_eq!((probe.tool, probe.image), (Check::Skipped, Check::Skipped));
        assert!(!format!("{probe:?}").contains("private"));
    }
}

#[tokio::test]
async fn an_address_without_a_known_list_sends_nothing() {
    let server = Server::new().await;
    let client = server.provider(CHAT, HOST, DEADLINE);
    assert_eq!(client.models().await, Err(TransportError::NoModelList));
    let sent = tokio::time::timeout(Duration::from_millis(25), server.listener.accept());
    assert!(sent.await.is_err());
}
