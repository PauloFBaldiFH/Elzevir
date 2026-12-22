// SPDX-License-Identifier: GPL-3.0-or-later
//! A dialogue with a tool over the local TLS peer.

use serde_json::{Value, json};

use super::*;
use crate::provider::{
    dialogue::Setup,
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
async fn a_question_a_tool_and_an_answer_take_two_exchanges() {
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
            let Step::Calls { calls, .. } = client.converse(&mut dialogue).await.unwrap() else {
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
            let Step::Answer { text, .. } = client.converse(&mut dialogue).await.unwrap() else {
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
    let before = dialogue.request().unwrap();

    let permit = client.slot.try_acquire().unwrap();
    assert_eq!(
        client.converse(&mut dialogue).await.err(),
        Some(TransportError::Busy)
    );
    drop(permit);

    let serving = async {
        let (mut stream, _, _) = server.request().await;
        stream
            .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    };
    let (result, ()) = tokio::join!(client.converse(&mut dialogue), serving);
    assert_eq!(result.err(), Some(ProviderError::Unavailable.into()));
    assert_eq!(dialogue.request().unwrap(), before);
}

#[tokio::test]
async fn a_dialogue_of_the_other_protocol_is_never_sent() {
    let server = Server::new().await;
    let client = server.provider(Protocol::ChatCompletions, HOST, DEADLINE);
    let mut dialogue = dialogue(Protocol::AnthropicMessages);
    assert_eq!(
        client.converse(&mut dialogue).await.err(),
        Some(ProviderError::InvalidRequest.into())
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), server.listener.accept())
            .await
            .is_err()
    );
}
