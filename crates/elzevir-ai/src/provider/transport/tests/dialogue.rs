// SPDX-License-Identifier: GPL-3.0-or-later
//! A dialogue with a tool over the local TLS peer.

use serde_json::{Value, json};

use super::*;
use crate::provider::{
    dialogue::{Dialogue, Setup, Step},
    tools::{Tool, ToolOutput},
};

fn dialogue(protocol: Protocol) -> Dialogue {
    let schema = json!({"type":"object","properties":{"text":{"type":"string"}}});
    let mut dialogue = Dialogue::new(
        protocol,
        Setup {
            model: "pilot".into(),
            instructions: "instructions".into(),
            tools: vec![Tool::new("search", "Searches.", schema).unwrap()],
            output_tokens: 64,
        },
    )
    .unwrap();
    dialogue.ask("Do you have the atlas?").unwrap();
    dialogue
}

fn call(protocol: Protocol) -> Value {
    match protocol {
        Protocol::ChatCompletions => json!({"choices":[{"finish_reason":"tool_calls","message":{
            "role":"assistant","content":null,"tool_calls":[{"id":"c1","type":"function",
            "function":{"name":"search","arguments":"{\"text\":\"atlas\"}"}}]}}]}),
        Protocol::AnthropicMessages => json!({"type":"message","role":"assistant",
            "stop_reason":"tool_use",
            "content":[{"type":"tool_use","id":"c1","name":"search","input":{"text":"atlas"}}]}),
    }
}

fn answer(protocol: Protocol, text: &str) -> Value {
    match protocol {
        Protocol::ChatCompletions => json!({"choices":[{"finish_reason":"stop",
            "message":{"role":"assistant","content":text}}]}),
        Protocol::AnthropicMessages => json!({"type":"message","role":"assistant",
            "stop_reason":"end_turn","content":[{"type":"text","text":text}]}),
    }
}

#[tokio::test]
async fn a_server_that_answers_whole_still_serves_a_tool_and_an_answer() {
    // Longer than a single text exchange accepts, and within a dialogue's limit.
    let long = "a".repeat(MAX_ENVELOPE_BYTES + 1);
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let server = Server::new().await;
        let client = server.provider(protocol, HOST, DEADLINE);
        let mut dialogue = dialogue(protocol);
        let serving = async {
            let mut requests = Vec::new();
            for reply in [call(protocol), answer(protocol, &long)] {
                let (mut stream, _, body) = server.request().await;
                requests.push(body);
                stream
                    .write_all(&success(&reply.to_string()))
                    .await
                    .unwrap();
            }
            requests
        };
        let talking = async {
            let Step::Calls { calls, .. } = client.converse(&mut dialogue, |_| {}).await.unwrap()
            else {
                panic!("expected a call");
            };
            assert_eq!(calls[0].arguments["text"], "atlas");
            dialogue
                .answer_calls(vec![ToolOutput {
                    call: "c1".into(),
                    content: "2 copies".into(),
                    failed: false,
                }])
                .unwrap();
            let Step::Answer { text, .. } = client.converse(&mut dialogue, |_| {}).await.unwrap()
            else {
                panic!("expected an answer");
            };
            assert_eq!(text, long);
        };
        let (requests, ()) = tokio::join!(serving, talking);
        assert_eq!(requests[0]["tools"].as_array().unwrap().len(), 1);
        assert!(requests[1]["messages"].to_string().contains("2 copies"));
    }
}

#[tokio::test]
async fn a_failed_exchange_leaves_the_dialogue_ready_to_try_again() {
    let protocol = Protocol::AnthropicMessages;
    let server = Server::new().await;
    let client = server.provider(protocol, HOST, DEADLINE);
    let mut dialogue = dialogue(protocol);
    let before = dialogue.request(ChatDialect::OpenAi).unwrap();

    let serving = async {
        let (mut stream, _, _) = server.request().await;
        stream
            .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    };
    let (result, ()) = tokio::join!(client.converse(&mut dialogue, |_| {}), serving);
    assert_eq!(result.err(), Some(ProviderError::Unavailable.into()));
    assert_eq!(dialogue.request(ChatDialect::OpenAi).unwrap(), before);
}

#[tokio::test]
async fn a_dialogue_of_the_other_protocol_is_never_sent() {
    let server = Server::new().await;
    let client = server.provider(Protocol::ChatCompletions, HOST, DEADLINE);
    let mut dialogue = dialogue(Protocol::AnthropicMessages);
    assert_eq!(
        client.converse(&mut dialogue, |_| {}).await.err(),
        Some(ProviderError::InvalidRequest.into())
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), server.listener.accept())
            .await
            .is_err()
    );
}

/// The answer as events, one string per piece of text and one for the end.
fn events(protocol: Protocol, pieces: &[&str]) -> Vec<String> {
    let mut events: Vec<String> = Vec::new();
    match protocol {
        Protocol::ChatCompletions => {
            events.extend(pieces.iter().map(|piece| {
                let chunk = json!({"choices":[{"index":0,"delta":{"content":piece}}]});
                format!("data: {chunk}\n\n")
            }));
            events.push(
                "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
                 data: [DONE]\n\n"
                    .to_owned(),
            );
        }
        Protocol::AnthropicMessages => {
            let start = json!({"type":"message_start",
                "message":{"type":"message","role":"assistant","content":[]}});
            let block = json!({"type":"content_block_start","index":0,
                "content_block":{"type":"text","text":""}});
            let mut opening = format!("data: {start}\n\ndata: {block}\n\n");
            events.extend(pieces.iter().map(|piece| {
                let delta = json!({"type":"content_block_delta","index":0,
                    "delta":{"type":"text_delta","text":piece}});
                std::mem::take(&mut opening) + &format!("data: {delta}\n\n")
            }));
            let end = json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}});
            events.push(format!(
                "data: {end}\n\ndata: {{\"type\":\"message_stop\"}}\n\n"
            ));
        }
    }
    events
}

const STREAM: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\n\r\n";

#[tokio::test]
async fn text_is_delivered_before_the_reply_ends() {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let server = Server::new().await;
        let client = server.provider(protocol, HOST, DEADLINE);
        let mut dialogue = dialogue(protocol);
        let (seen, mut shown) = tokio::sync::mpsc::unbounded_channel();
        let serving = async {
            let (mut stream, headers, body) = server.request().await;
            assert!(headers.starts_with("POST /v1/exchange HTTP/1.1\r\n"));
            assert_eq!(body["stream"], true);
            stream.write_all(STREAM).await.unwrap();
            let events = events(protocol, &["Yes, ", "two."]);
            for (event, expected) in events.iter().zip(["Yes, ", "two."]) {
                stream.write_all(event.as_bytes()).await.unwrap();
                stream.flush().await.unwrap();
                // The server goes on only after the caller has the piece.
                assert_eq!(shown.recv().await.as_deref(), Some(expected));
            }
            stream.write_all(events[2].as_bytes()).await.unwrap();
            stream.flush().await.unwrap();
            // The connection stays open: the end of the reply is in the events.
            stream
        };
        let talking = client.converse(&mut dialogue, |progress| {
            if let Progress::Text(text) = progress {
                seen.send(text.to_owned()).unwrap();
            }
        });
        let (step, _stream) = tokio::join!(talking, serving);
        let Step::Answer { text, .. } = step.unwrap() else {
            panic!("expected an answer");
        };
        assert_eq!(text, "Yes, two.");
        dialogue.ask("next").unwrap();
    }
}

#[tokio::test]
async fn a_stream_that_breaks_after_some_text_adds_nothing() {
    let protocol = Protocol::ChatCompletions;
    let server = Server::new().await;
    let client = server.provider(protocol, HOST, DEADLINE);
    let mut dialogue = dialogue(protocol);
    let before = dialogue.request(ChatDialect::OpenAi).unwrap();
    let serving = async {
        let (mut stream, _, _) = server.request().await;
        stream.write_all(STREAM).await.unwrap();
        let events = events(protocol, &["Yes, "]);
        stream.write_all(events[0].as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
    };
    let mut shown = String::new();
    let talking = client.converse(&mut dialogue, |progress| {
        if let Progress::Text(text) = progress {
            shown.push_str(text);
        }
    });
    let (result, ()) = tokio::join!(talking, serving);
    assert_eq!(result.err(), Some(ProviderError::Incomplete.into()));
    assert_eq!(shown, "Yes, ");
    assert_eq!(dialogue.request(ChatDialect::OpenAi).unwrap(), before);
}

#[tokio::test]
async fn three_run_six_wait_in_order_and_the_next_is_refused() {
    let protocol = Protocol::ChatCompletions;
    let server = Server::new().await;
    let client = server.provider(protocol, HOST, DEADLINE);
    let (waiting, mut waits) = tokio::sync::mpsc::unbounded_channel();
    let spawn = |name: usize| {
        let (client, waiting) = (client.clone(), waiting.clone());
        let mut dialogue = dialogue(protocol);
        dialogue.discard_turn();
        dialogue.ask(&format!("question {name}")).unwrap();
        tokio::spawn(async move {
            client
                .converse(&mut dialogue, |progress| {
                    if matches!(progress, Progress::Waiting) {
                        waiting.send(name).unwrap();
                    }
                })
                .await
                .is_ok()
        })
    };
    let asked = |body: &Value| body["messages"][1]["content"].as_str().unwrap().to_owned();

    let mut tasks = Vec::new();
    let mut open = Vec::new();
    for name in 0..3 {
        tasks.push(spawn(name));
        let (stream, _, body) = server.request().await;
        assert_eq!(asked(&body), format!("question {name}"));
        open.push(stream);
    }
    for name in 3..9 {
        tasks.push(spawn(name));
        assert_eq!(waits.recv().await, Some(name));
    }
    let mut refused = dialogue(protocol);
    assert_eq!(
        client.converse(&mut refused, |_| {}).await.err(),
        Some(TransportError::Busy)
    );
    // Capture has its own place, which the dialogues do not take.
    assert_eq!(client.slot.available_permits(), 1);

    // Stopping a waiting exchange frees its place without a request.
    let stopped = tasks.remove(3);
    stopped.abort();
    assert!(stopped.await.unwrap_err().is_cancelled());
    tasks.push(spawn(9));
    assert_eq!(waits.recv().await, Some(9));

    let reply = success(&answer(protocol, "ok").to_string());
    for next in 4..10 {
        let mut stream = open.remove(0);
        stream.write_all(&reply).await.unwrap();
        let (stream, _, body) = server.request().await;
        assert_eq!(asked(&body), format!("question {next}"));
        open.push(stream);
    }
    for mut stream in open {
        stream.write_all(&reply).await.unwrap();
    }
    for task in tasks {
        assert!(task.await.unwrap());
    }
}

#[tokio::test]
async fn the_deadline_covers_the_wait_and_a_silent_stream() {
    let protocol = Protocol::AnthropicMessages;
    let server = Server::new().await;
    let client = server.provider(protocol, HOST, Duration::from_millis(100));
    let places = client.lanes.running.acquire_many(3).await.unwrap();
    let mut waited = false;
    let mut first = dialogue(protocol);
    let result = client
        .converse(&mut first, |progress| {
            waited |= matches!(progress, Progress::Waiting);
        })
        .await;
    assert_eq!(result.err(), Some(TransportError::Timeout));
    assert!(waited);
    drop(places);

    // Long enough for the handshake on a busy machine.
    let client = server.provider(protocol, HOST, Duration::from_millis(1500));
    let serving = async {
        let (mut stream, _, _) = server.request().await;
        stream.write_all(STREAM).await.unwrap();
        stream.write_all(b": keep-alive\n\n").await.unwrap();
        stream.flush().await.unwrap();
        stream
    };
    let (result, _stream) = tokio::join!(client.converse(&mut first, |_| {}), serving);
    assert_eq!(result.err(), Some(TransportError::Timeout));
}
