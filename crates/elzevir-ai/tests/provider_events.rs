// SPDX-License-Identifier: GPL-3.0-or-later
//! Replies that arrive by events, in any split of the bytes.

#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_ai::provider::{
    ChatDialect, Protocol, ProviderError,
    dialogue::{Dialogue, MAX_REPLY_BYTES, Setup, Step},
    events::{EventReader, MAX_STREAM_BYTES},
    tools::{Tool, ToolOutput},
};
use serde_json::{Value, json};

const CHAT: Protocol = Protocol::ChatCompletions;
const MESSAGES: Protocol = Protocol::AnthropicMessages;

fn stream(events: &[Value]) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for event in events {
        if let Some(kind) = event.get("type").and_then(Value::as_str) {
            writeln!(text, "event: {kind}").unwrap();
        }
        write!(text, "data: {event}\n\n").unwrap();
    }
    text
}

fn chat_stream(events: &[Value]) -> String {
    stream(events) + "data: [DONE]\n\n"
}

fn delta(delta: &Value) -> Value {
    json!({"id":"r","object":"chat.completion.chunk","choices":[{"index":0,"delta":delta,"finish_reason":null}],"usage":null})
}

fn finish(reason: &str) -> Value {
    json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}]})
}

/// The reassembled reply and the pieces of text, delivered in chunks of `size` bytes.
fn read(
    protocol: Protocol,
    text: &str,
    size: usize,
) -> (Result<Vec<u8>, ProviderError>, Vec<String>) {
    let mut reader = EventReader::new(protocol);
    let mut shown = Vec::new();
    for chunk in text.as_bytes().chunks(size) {
        match reader.push(chunk, &mut |piece| shown.push(piece.to_owned())) {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) => return (Err(error), shown),
        }
    }
    (reader.finish(), shown)
}

fn error(protocol: Protocol, text: &str) -> Option<ProviderError> {
    read(protocol, text, 7).0.err()
}

fn dialogue(protocol: Protocol) -> Dialogue {
    let tool = |name| Tool::new(name, "A test tool.", json!({"type":"object"})).unwrap();
    let mut dialogue = Dialogue::new(
        protocol,
        Setup {
            model: "pilot".into(),
            instructions: "trusted".into(),
            tools: vec![tool("search"), tool("help")],
            output_tokens: 100,
        },
    )
    .unwrap();
    dialogue.ask("q").unwrap();
    dialogue
}

/// What goes back to the provider after the reply and the results of its calls.
fn replayed(protocol: Protocol, reply: &[u8]) -> Value {
    let mut dialogue = dialogue(protocol);
    match dialogue.receive(200, reply).unwrap() {
        Step::Answer { .. } => dialogue.ask("next").unwrap(),
        Step::Calls { calls, .. } => {
            let outputs = calls.into_iter().map(|call| ToolOutput {
                call: call.id,
                content: "found".into(),
                failed: false,
            });
            dialogue.answer_calls(outputs.collect()).unwrap();
        }
    }
    serde_json::from_slice(&dialogue.request(ChatDialect::OpenAi).unwrap()).unwrap()
}

fn chat_calls() -> String {
    chat_stream(&[
        delta(&json!({"role":"assistant","content":"","reasoning_content":"I will "})),
        delta(&json!({"reasoning_content":"look."})),
        delta(&json!({"content":"Um "})),
        delta(&json!({"content":"momento… é já."})),
        delta(
            &json!({"tool_calls":[{"index":0,"id":"c1","type":"function",
            "function":{"name":"search","arguments":""},
            "extra_content":{"google":{"thought_signature":"sig"}}}]}),
        ),
        delta(&json!({"tool_calls":[{"index":0,"function":{"arguments":"{\"text\":"}}]})),
        delta(
            &json!({"tool_calls":[{"index":1,"id":"c2","type":"function",
            "function":{"name":"help","arguments":"{}"}}]}),
        ),
        delta(&json!({"tool_calls":[{"index":0,"function":{"arguments":"\"atlas\"}"}}]})),
        finish("tool_calls"),
        json!({"choices":[],"usage":{"prompt_tokens":20,"completion_tokens":5}}),
    ])
}

fn messages_calls() -> String {
    stream(&[
        json!({"type":"message_start","message":{"id":"m","type":"message","role":"assistant",
            "content":[],"stop_reason":null,"usage":{"input_tokens":20,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,
            "content_block":{"type":"thinking","thinking":"","signature":""}}),
        json!({"type":"ping"}),
        json!({"type":"content_block_delta","index":0,
            "delta":{"type":"thinking_delta","thinking":""}}),
        json!({"type":"content_block_delta","index":0,
            "delta":{"type":"signature_delta","signature":"sig"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":1,
            "delta":{"type":"text_delta","text":"Um "}}),
        json!({"type":"content_block_delta","index":1,
            "delta":{"type":"text_delta","text":"momento… é já."}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"content_block_start","index":2,
            "content_block":{"type":"tool_use","id":"c1","name":"search","input":{}}}),
        json!({"type":"content_block_delta","index":2,
            "delta":{"type":"input_json_delta","partial_json":"{\"text\":"}}),
        json!({"type":"content_block_delta","index":2,
            "delta":{"type":"input_json_delta","partial_json":"\"atlas\"}"}}),
        json!({"type":"content_block_stop","index":2}),
        // A tool without arguments brings no piece, and a block can stay open.
        json!({"type":"content_block_start","index":3,
            "content_block":{"type":"tool_use","id":"c2","name":"help","input":{}}}),
        json!({"type":"some_future_event","index":9}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},
            "usage":{"output_tokens":5}}),
        json!({"type":"message_stop"}),
    ])
}

#[test]
fn a_stream_split_anywhere_gives_the_reply_that_would_come_whole() {
    let chat = json!({"choices":[{"finish_reason":"tool_calls","message":{
        "role":"assistant","content":"Um momento… é já.","reasoning_content":"I will look.",
        "tool_calls":[
            {"id":"c1","type":"function",
                "function":{"name":"search","arguments":"{\"text\":\"atlas\"}"},
                "extra_content":{"google":{"thought_signature":"sig"}}},
            {"id":"c2","type":"function","function":{"name":"help","arguments":"{}"}}]}}],
        "usage":{"prompt_tokens":20,"completion_tokens":5}});
    let messages = json!({"id":"m","type":"message","role":"assistant",
        "stop_reason":"tool_use","stop_sequence":null,
        "content":[
            {"type":"thinking","thinking":"","signature":"sig"},
            {"type":"text","text":"Um momento… é já."},
            {"type":"tool_use","id":"c1","name":"search","input":{"text":"atlas"}},
            {"type":"tool_use","id":"c2","name":"help","input":{}}],
        "usage":{"input_tokens":20,"output_tokens":5}});
    for (protocol, text, whole) in [
        (CHAT, chat_calls(), chat),
        (MESSAGES, messages_calls(), messages),
    ] {
        for (text, sizes) in [
            (text.clone(), vec![1, 2, 3, 5, 64, text.len()]),
            (text.replace('\n', "\r\n"), vec![1, 50]),
        ] {
            for size in sizes {
                let (reply, shown) = read(protocol, &text, size);
                let reply = reply.unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&reply).unwrap(), whole);
                assert_eq!(shown, ["Um ", "momento… é já."]);
                assert_eq!(
                    replayed(protocol, &reply),
                    replayed(protocol, whole.to_string().as_bytes())
                );
            }
        }
    }
}

#[test]
fn a_stream_cut_before_its_end_is_incomplete() {
    for (protocol, text, end) in [
        (CHAT, chat_calls(), "\"finish_reason\":\"tool_calls\""),
        (MESSAGES, messages_calls(), "\"type\":\"message_stop\""),
    ] {
        let end = text.find(end).unwrap();
        for cut in (0..end).filter(|cut| text.is_char_boundary(*cut)) {
            assert_eq!(
                error(protocol, text.get(..cut).unwrap()),
                Some(ProviderError::Incomplete)
            );
        }
    }
    // Some compatible servers leave the closing mark out.
    let unmarked = stream(&[delta(&json!({"content":"ok"})), finish("stop")]);
    assert!(read(CHAT, &unmarked, 9).0.is_ok());
    assert_eq!(
        error(CHAT, "data: [DONE]\n\n"),
        Some(ProviderError::Incomplete)
    );
}

#[test]
fn nothing_after_the_end_is_read() {
    for (protocol, text) in [(CHAT, chat_calls()), (MESSAGES, messages_calls())] {
        let longer = text.clone() + "data: not json\n\n";
        let mut reader = EventReader::new(protocol);
        assert_eq!(reader.push(longer.as_bytes(), &mut |_| {}), Ok(true));
        assert_eq!(
            reader.finish().unwrap(),
            read(protocol, &text, 11).0.unwrap()
        );
    }
}

#[test]
fn an_error_inside_the_stream_is_classified_without_its_text() {
    for (kind, expected) in [
        ("overloaded_error", ProviderError::Unavailable),
        ("api_error", ProviderError::Unavailable),
        ("rate_limit_error", ProviderError::RateLimited),
        ("authentication_error", ProviderError::Unauthorized),
        ("invalid_request_error", ProviderError::InvalidReply),
    ] {
        let event = json!({"type":"error","error":{"type":kind,"message":"private"}});
        assert_eq!(error(MESSAGES, &stream(&[event])), Some(expected));
    }
    for (body, expected) in [
        (
            json!({"code":429,"message":"private"}),
            ProviderError::RateLimited,
        ),
        (json!({"code":401}), ProviderError::Unauthorized),
        (json!({"code":"server_error"}), ProviderError::Unavailable),
        (json!({"code":200}), ProviderError::Unavailable),
        (json!("private"), ProviderError::Unavailable),
    ] {
        let events = [delta(&json!({"content":"a"})), json!({"error":body})];
        assert_eq!(error(CHAT, &stream(&events)), Some(expected));
    }
}

#[test]
fn malformed_events_are_refused() {
    let start = json!({"type":"message_start","message":{"type":"message","role":"assistant"}});
    let block = json!({"type":"content_block_start","index":0,
        "content_block":{"type":"text","text":""}});
    let piece = |index: u64, delta: Value| json!({"type":"content_block_delta","index":index,"delta":delta});
    let text = json!({"type":"text_delta","text":"a"});
    for (events, expected) in [
        (
            vec![start.clone(), start.clone()],
            ProviderError::InvalidReply,
        ),
        (vec![block.clone()], ProviderError::InvalidReply),
        (
            vec![start.clone(), piece(0, text.clone())],
            ProviderError::InvalidReply,
        ),
        (
            vec![start.clone(), block.clone(), block.clone()],
            ProviderError::InvalidReply,
        ),
        (
            vec![start.clone(), block.clone(), piece(1, text)],
            ProviderError::InvalidReply,
        ),
        (
            vec![
                start.clone(),
                block.clone(),
                piece(0, json!({"type":"input_json_delta","partial_json":"{"})),
            ],
            ProviderError::InvalidReply,
        ),
        (
            vec![
                start.clone(),
                block.clone(),
                piece(0, json!({"type":"text_delta","text":1})),
            ],
            ProviderError::InvalidReply,
        ),
        (
            vec![start, block, piece(0, json!({"type":"future_delta"}))],
            ProviderError::UnsupportedContent,
        ),
        (vec![json!({"index":0})], ProviderError::InvalidReply),
    ] {
        assert_eq!(
            error(MESSAGES, &stream(&events)),
            Some(expected),
            "{events:?}"
        );
    }
    let two = json!({"choices":[{"index":0,"delta":{}},{"index":1,"delta":{}}]});
    let second = json!({"choices":[{"index":1,"delta":{"content":"a"}}]});
    for text in [
        "data: {\n\n".to_owned(),
        "data: []\n\n".to_owned(),
        stream(&[json!({})]),
        stream(&[two]),
        stream(&[second]),
        stream(&[delta(&json!({"content":["a"]}))]),
        stream(&[delta(&json!({"tool_calls":{}}))]),
    ] {
        assert_eq!(
            error(CHAT, &text),
            Some(ProviderError::InvalidReply),
            "{text}"
        );
    }
    // Comments, other fields and events without data say nothing.
    let quiet = format!(
        ": keep-alive\n\nid: 1\nretry: 5\n\ndata:\n\n{}",
        chat_stream(&[delta(&json!({"content":"a"})), finish("stop")])
    );
    assert!(read(CHAT, &quiet, 4).0.is_ok());
}

#[test]
fn a_cut_or_refused_reply_keeps_its_reason_after_reassembly() {
    let refused = |protocol, text: &str| {
        let reply = read(protocol, text, 40).0.unwrap();
        dialogue(protocol).receive(200, &reply).err()
    };
    let half = json!({"tool_calls":[{"index":0,"id":"c1",
        "function":{"name":"search","arguments":"{\"te"}}]});
    for (events, expected) in [
        (
            vec![delta(&half), finish("length")],
            ProviderError::Incomplete,
        ),
        (
            vec![delta(&half), finish("tool_calls")],
            ProviderError::InvalidReply,
        ),
        (
            vec![delta(&json!({"refusal":"no"})), finish("stop")],
            ProviderError::Refused,
        ),
        (
            vec![delta(&json!({"content":"a"})), finish("content_filter")],
            ProviderError::Refused,
        ),
        (
            vec![
                delta(&json!({"function_call":{"name":"x"}})),
                finish("stop"),
            ],
            ProviderError::UnsupportedContent,
        ),
    ] {
        assert_eq!(refused(CHAT, &chat_stream(&events)), Some(expected));
    }
    let input = r#""partial_json":"\"atlas\"}""#;
    let cut = messages_calls().replace(input, r#""partial_json":"\"atl""#);
    assert_ne!(cut, messages_calls());
    assert_eq!(refused(MESSAGES, &cut), Some(ProviderError::InvalidReply));
    let cut = cut.replace(
        r#""stop_reason":"tool_use""#,
        r#""stop_reason":"max_tokens""#,
    );
    assert_eq!(refused(MESSAGES, &cut), Some(ProviderError::Incomplete));
}

#[test]
fn compatible_servers_may_leave_indexes_out_or_repeat_names() {
    let call = |id: Value, arguments: &str| {
        delta(&json!({"tool_calls":[{"id":id,"type":"function",
            "function":{"name":"search","arguments":arguments}}]}))
    };
    let text = chat_stream(&[
        call(json!("c1"), "{\"text\""),
        call(json!("c1"), ":\"a\""),
        call(Value::Null, "}"),
        call(json!("c2"), "{\"text\":"),
        call(json!(""), "\"b\"}"),
        finish("stop"),
    ]);
    let reply = read(CHAT, &text, 33).0.unwrap();
    let Step::Calls { calls, .. } = dialogue(CHAT).receive(200, &reply).unwrap() else {
        panic!("the reply has two calls");
    };
    let calls: Vec<_> = calls
        .iter()
        .map(|call| (call.id.as_str(), call.arguments.get("text")))
        .collect();
    assert_eq!(
        calls,
        [("c1", Some(&json!("a"))), ("c2", Some(&json!("b")))]
    );
}

#[test]
fn pieces_of_one_reasoning_entry_are_joined_for_the_replay() {
    let entry = |fields: Value| delta(&json!({"reasoning_details":[fields]}));
    let text = chat_stream(&[
        entry(json!({"type":"reasoning.text","index":0,"text":"one ","signature":null})),
        entry(json!({"type":"reasoning.text","index":0,"text":"two","signature":"sig"})),
        entry(json!({"type":"reasoning.encrypted","index":1,"data":"x"})),
        entry(json!({"type":"reasoning.summary","summary":"a"})),
        entry(json!({"type":"reasoning.summary","summary":"b"})),
        delta(&json!({"content":"ok"})),
        finish("stop"),
    ]);
    let reply = read(CHAT, &text, 33).0.unwrap();
    let request = replayed(CHAT, &reply);
    assert_eq!(
        request.pointer("/messages/2/reasoning_details"),
        Some(&json!([
            {"type":"reasoning.text","index":0,"text":"one two","signature":"sig"},
            {"type":"reasoning.encrypted","index":1,"data":"x"},
            {"type":"reasoning.summary","summary":"a"},
            {"type":"reasoning.summary","summary":"b"}]))
    );
}

#[test]
fn an_event_a_reply_and_a_stream_have_a_size_limit() {
    let endless = "data: ".to_owned() + &"x".repeat(MAX_REPLY_BYTES);
    assert_eq!(
        read(CHAT, &endless, 4096).0.err(),
        Some(ProviderError::TooLarge)
    );

    // Each field counts, also those that are never shown.
    for field in ["content", "reasoning_content"] {
        let piece = delta(&json!({field:"x".repeat(1024)}));
        let within = stream(&vec![piece.clone(); 256]);
        assert_eq!(
            read(CHAT, &within, 4096).0.err(),
            Some(ProviderError::Incomplete)
        );
        assert_eq!(
            read(CHAT, &stream(&vec![piece; 257]), 4096).0.err(),
            Some(ProviderError::TooLarge)
        );
    }

    let mut reader = EventReader::new(MESSAGES);
    let quiet = ": keep-alive\n".repeat(1000);
    let mut sent = 0;
    let refused = loop {
        sent += quiet.len();
        if let Err(error) = reader.push(quiet.as_bytes(), &mut |_| {}) {
            break error;
        }
    };
    assert_eq!(refused, ProviderError::TooLarge);
    assert!(sent > MAX_STREAM_BYTES && sent <= MAX_STREAM_BYTES + quiet.len());
}
