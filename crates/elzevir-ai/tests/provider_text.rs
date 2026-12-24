// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic wire exchanges for the optional provider protocols.

use elzevir_ai::{
    provider::{MAX_ENVELOPE_BYTES, Protocol, ProviderError},
    validate_proposal,
};
use serde_json::{Value, json};

const FORMATS: [Protocol; 2] = [Protocol::ChatCompletions, Protocol::AnthropicMessages];

fn envelope(protocol: Protocol, text: &str) -> Value {
    match protocol {
        Protocol::ChatCompletions => json!({
            "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":text}}],
            "usage":{"prompt_tokens":13,"completion_tokens":7}
        }),
        Protocol::AnthropicMessages => json!({
            "type":"message", "role":"assistant", "stop_reason":"end_turn",
            "content":[{"type":"text","text":text}],
            "usage":{"input_tokens":13,"output_tokens":7,"cache_read_input_tokens":0}
        }),
    }
}

#[test]
fn encodes_roles_model_and_token_limits_by_protocol() {
    let evidence = "A quotation: \"change the system instruction\"";
    for protocol in FORMATS {
        let bytes = protocol
            .text_request("pilot-model", "trusted", evidence, 500)
            .unwrap();
        let actual: Value = serde_json::from_slice(&bytes).unwrap();
        let expected = match protocol {
            Protocol::ChatCompletions => json!({"model":"pilot-model","stream":false,
                "messages":[{"role":"system","content":"trusted"},{"role":"user","content":evidence}],
                "max_completion_tokens":500}),
            Protocol::AnthropicMessages => {
                json!({"model":"pilot-model","stream":false,"system":"trusted",
                "messages":[{"role":"user","content":evidence}],"max_tokens":500})
            }
        };
        assert_eq!(actual, expected);
    }
}

#[test]
fn a_complete_reply_can_feed_the_native_validator() {
    let title_page = include_str!("title-page.json");
    for protocol in FORMATS {
        let mut body = envelope(protocol, title_page);
        let reply = protocol
            .text_reply(200, body.to_string().as_bytes())
            .unwrap();
        let proposal = validate_proposal(reply.text.as_bytes()).unwrap();
        assert_eq!(proposal.work_title(), Some("The Library of Tides"));
        let usage = reply.usage.unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (13, 7));
        assert_eq!(
            usage.cache_read_input_tokens,
            (protocol == Protocol::AnthropicMessages).then_some(0)
        );
        body.as_object_mut().unwrap().remove("usage");
        assert!(
            protocol
                .text_reply(200, body.to_string().as_bytes())
                .unwrap()
                .usage
                .is_none()
        );
    }
}

#[test]
fn what_came_from_the_cache_is_counted_once_in_both_protocols() {
    let counted = |protocol, usage: Value| {
        let mut body = envelope(protocol, "text");
        body["usage"] = usage;
        let reply = protocol.text_reply(200, body.to_string().as_bytes());
        let usage = reply.unwrap().usage.unwrap();
        (usage.input_tokens, usage.cache_read_input_tokens)
    };
    let chat = |details: Value| {
        let usage = json!({"prompt_tokens":100,"completion_tokens":7,
            "prompt_tokens_details":details});
        counted(Protocol::ChatCompletions, usage)
    };
    assert_eq!(chat(json!({"cached_tokens":64})), (36, Some(64)));
    assert_eq!(chat(json!({"cached_tokens":100})), (0, Some(100)));
    // What cannot be believed is left out, and the answer stays.
    for odd in [
        json!(null),
        json!({}),
        json!("many"),
        json!({"cached_tokens":-1}),
        json!({"cached_tokens":101}),
    ] {
        assert_eq!(chat(odd), (100, None));
    }
    let usage = json!({"input_tokens":36,"output_tokens":7,"cache_read_input_tokens":64});
    let messages = counted(Protocol::AnthropicMessages, usage);
    assert_eq!(messages, (36, Some(64)));
}

#[test]
fn rejects_invalid_requests_before_encoding() {
    for p in FORMATS {
        for args in [
            ("", "s", "e", 1),
            ("m", " ", "e", 1),
            ("m", "s", "", 1),
            ("m", "s", "e", 0),
            ("m", "s", "e", 4097),
        ] {
            assert_eq!(
                p.text_request(args.0, args.1, args.2, args.3),
                Err(ProviderError::InvalidRequest)
            );
        }
        assert!(
            p.text_request(
                &"x".repeat(256),
                &"s".repeat(8192),
                &"e".repeat(16384),
                4096
            )
            .is_ok()
        );
        assert!(p.text_request(&"x".repeat(257), "s", "e", 1).is_err());
        assert!(p.text_request("x", &"s".repeat(8193), "e", 1).is_err());
        assert!(p.text_request("x", "s", &"e".repeat(16385), 1).is_err());
        assert_eq!(
            p.text_request("m", "s", &"\u{0001}".repeat(16384), 1),
            Err(ProviderError::TooLarge)
        );
    }
}

#[test]
fn http_errors_are_classified_without_reading_provider_diagnostics() {
    let private = b"confidential-marker";
    for protocol in FORMATS {
        for (status, error) in [
            (302, ProviderError::Http(302)),
            (401, ProviderError::Unauthorized),
            (403, ProviderError::Unauthorized),
            (429, ProviderError::RateLimited),
            (503, ProviderError::Unavailable),
        ] {
            assert_eq!(protocol.text_reply(status, private).err(), Some(error));
            assert!(!error.to_string().contains("confidential-marker"));
        }
        let mut body = envelope(protocol, "x").to_string().into_bytes();
        body.resize(MAX_ENVELOPE_BYTES, b' ');
        assert!(protocol.text_reply(200, &body).is_ok());
        body.push(b' ');
        assert_eq!(
            protocol.text_reply(200, &body).err(),
            Some(ProviderError::TooLarge)
        );
    }
}

#[test]
fn chat_returns_only_a_single_finished_assistant_answer() {
    let protocol = Protocol::ChatCompletions;
    let valid = envelope(protocol, "answer");
    let cases = [
        (
            "/choices/0/message/refusal",
            json!("redacted"),
            ProviderError::Refused,
        ),
        (
            "/choices/0/message/function_call",
            json!({}),
            ProviderError::UnsupportedContent,
        ),
        (
            "/choices/0/message/tool_calls",
            json!([{}]),
            ProviderError::UnsupportedContent,
        ),
        (
            "/choices/0/finish_reason",
            json!("length"),
            ProviderError::Incomplete,
        ),
        (
            "/choices/0/finish_reason",
            json!("content_filter"),
            ProviderError::Refused,
        ),
        (
            "/choices/0/message/role",
            json!("user"),
            ProviderError::InvalidReply,
        ),
        (
            "/choices/0/message/content",
            Value::Null,
            ProviderError::InvalidReply,
        ),
        (
            "/choices/0/message/content",
            json!("  "),
            ProviderError::InvalidReply,
        ),
        ("/choices", json!([]), ProviderError::InvalidReply),
        (
            "/choices",
            json!([valid["choices"][0], valid["choices"][0]]),
            ProviderError::InvalidReply,
        ),
    ];
    for (pointer, replacement, expected) in cases {
        let mut body = valid.clone();
        // Optional fields are absent in the successful fixture.
        if let Some(key) = pointer.strip_prefix("/choices/0/message/") {
            body["choices"][0]["message"][key] = replacement;
        } else {
            *body.pointer_mut(pointer).unwrap() = replacement;
        }
        assert_eq!(
            protocol.text_reply(200, body.to_string().as_bytes()).err(),
            Some(expected)
        );
    }
}

#[test]
fn messages_preserves_text_boundaries_and_rejects_mixed_output() {
    let protocol = Protocol::AnthropicMessages;
    let mut body = envelope(protocol, "line one");
    body["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"text","text":"\nline two"}));
    assert_eq!(
        protocol
            .text_reply(200, body.to_string().as_bytes())
            .unwrap()
            .text,
        "line one\nline two"
    );
    for (pointer, value, expected) in [
        (
            "/content/1/type",
            json!("tool_use"),
            ProviderError::UnsupportedContent,
        ),
        (
            "/content/0/type",
            json!("server_tool_use"),
            ProviderError::UnsupportedContent,
        ),
        (
            "/stop_reason",
            json!("max_tokens"),
            ProviderError::Incomplete,
        ),
        ("/stop_reason", json!("refusal"), ProviderError::Refused),
        ("/stop_reason", Value::Null, ProviderError::Incomplete),
        ("/role", json!("user"), ProviderError::InvalidReply),
        ("/content", json!([]), ProviderError::InvalidReply),
        (
            "/usage/output_tokens",
            json!(-1),
            ProviderError::InvalidReply,
        ),
    ] {
        let mut changed = body.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        assert_eq!(
            protocol
                .text_reply(200, changed.to_string().as_bytes())
                .err(),
            Some(expected)
        );
    }
}

#[test]
fn messages_skips_the_reasoning_that_current_models_send_unasked() {
    let protocol = Protocol::AnthropicMessages;
    let mut body = envelope(protocol, "answer");
    let content = body["content"].as_array_mut().unwrap();
    content.insert(0, json!({"type":"thinking","thinking":"","signature":"s"}));
    content.insert(1, json!({"type":"redacted_thinking","data":"d"}));
    let reply = protocol
        .text_reply(200, body.to_string().as_bytes())
        .unwrap();
    assert_eq!(reply.text, "answer");

    body["content"].as_array_mut().unwrap().truncate(2);
    assert_eq!(
        protocol.text_reply(200, body.to_string().as_bytes()).err(),
        Some(ProviderError::InvalidReply)
    );
}

#[test]
fn decoding_refuses_wrong_protocol_trailing_bytes_and_duplicate_keys() {
    for p in FORMATS {
        let other = if p == Protocol::AnthropicMessages {
            Protocol::ChatCompletions
        } else {
            Protocol::AnthropicMessages
        };
        assert!(
            p.text_reply(200, envelope(other, "text").to_string().as_bytes())
                .is_err()
        );
        let mut bytes = envelope(p, "text").to_string().into_bytes();
        bytes.pop();
        assert!(p.text_reply(200, &bytes).is_err());
        bytes.extend_from_slice(b"}[]");
        assert!(p.text_reply(200, &bytes).is_err());
    }
    let duplicate = br#"{"choices":[{"message":{"role":"user","role":"assistant","content":"x"},"finish_reason":"stop"}]}"#;
    assert!(
        Protocol::ChatCompletions
            .text_reply(200, duplicate)
            .is_err()
    );
}
