// SPDX-License-Identifier: GPL-3.0-or-later
//! Dialogues with tools against a simulated provider, in both protocols.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_ai::provider::{
    ChatDialect, Protocol, ProviderError,
    dialogue::{Dialogue, MAX_REPLY_BYTES, MAX_REQUEST_BYTES, Setup, Step},
    tools::{Tool, ToolOutput},
};
use serde_json::{Value, json};

const FORMATS: [Protocol; 2] = [Protocol::ChatCompletions, Protocol::AnthropicMessages];

const NAMES: [&str; 2] = ["search_catalog", "open_help"];

fn schema() -> Value {
    json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"]})
}

fn tool(name: &str) -> Tool {
    Tool::new(name, "Searches the fictional catalog.", schema()).unwrap()
}

fn setup() -> Setup {
    Setup {
        model: "pilot".into(),
        instructions: "trusted".into(),
        tools: NAMES.map(tool).to_vec(),
        output_tokens: 900,
    }
}

fn dialogue(protocol: Protocol) -> Dialogue {
    Dialogue::new(protocol, setup()).unwrap()
}

/// The provider's reply asking for the given calls, with reasoning attached.
fn calls(protocol: Protocol, calls: &[(&str, &str, Value)]) -> Value {
    match protocol {
        Protocol::ChatCompletions => json!({
            "id":"r1",
            "choices":[{"index":0,"finish_reason":"tool_calls","message":{
                "role":"assistant","content":null,"refusal":null,"annotations":[],
                "reasoning_content":"private reasoning",
                "tool_calls":calls.iter().map(|(id,name,input)| json!({
                    "id":id,"type":"function",
                    "function":{"name":name,"arguments":input.to_string()},
                    "extra_content":{"google":{"thought_signature":"sig"}}
                })).collect::<Vec<_>>()}}],
            "usage":{"prompt_tokens":20,"completion_tokens":5}
        }),
        Protocol::AnthropicMessages => {
            let mut content = vec![json!({"type":"thinking","thinking":"","signature":"sig"})];
            content.extend(calls.iter().map(
                |(id, name, input)| json!({"type":"tool_use","id":id,"name":name,"input":input}),
            ));
            json!({"type":"message","role":"assistant","stop_reason":"tool_use",
                "content":content,"usage":{"input_tokens":20,"output_tokens":5}})
        }
    }
}

fn answer(protocol: Protocol, text: &str) -> Value {
    match protocol {
        Protocol::ChatCompletions => json!({"choices":[{"finish_reason":"stop","message":{
            "role":"assistant","content":text,"reasoning_content":"why"}}]}),
        Protocol::AnthropicMessages => json!({"type":"message","role":"assistant",
            "stop_reason":"end_turn","content":[
                {"type":"thinking","thinking":"","signature":"end"},
                {"type":"text","text":text}]}),
    }
}

fn receive(dialogue: &mut Dialogue, body: &Value) -> Result<Step, ProviderError> {
    dialogue.receive(200, body.to_string().as_bytes())
}

fn sent(dialogue: &Dialogue) -> Value {
    serde_json::from_slice(&dialogue.request(ChatDialect::OpenAi).unwrap()).unwrap()
}

/// What was sent, without the marks of the provider's cache, which move.
fn unmarked(dialogue: &Dialogue) -> Value {
    fn clear(value: &mut Value) {
        match value {
            Value::Array(all) => all.iter_mut().for_each(clear),
            Value::Object(fields) => {
                fields.remove("cache_control");
                fields.values_mut().for_each(clear);
            }
            _ => {}
        }
    }
    let mut body = sent(dialogue);
    clear(&mut body);
    body
}

fn output(call: &str, content: &str) -> ToolOutput {
    ToolOutput {
        call: call.into(),
        content: content.into(),
        failed: false,
    }
}

fn expect_answer(step: Step) -> String {
    match step {
        Step::Answer { text, .. } => text,
        Step::Calls { .. } => panic!("expected an answer"),
    }
}

#[test]
fn encodes_the_closed_list_of_tools_by_protocol() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        dialogue.ask("Where is the atlas?").unwrap();
        let description = "Searches the fictional catalog.";
        let expected = match protocol {
            Protocol::ChatCompletions => json!({
                "model":"pilot","stream":true,"max_completion_tokens":900,
                "stream_options":{"include_usage":true},
                "messages":[{"role":"system","content":"trusted"},
                    {"role":"user","content":"Where is the atlas?"}],
                "tools":(NAMES.map(|name| json!({"type":"function",
                    "function":{"name":name,"description":description,"parameters":schema()}})))
            }),
            Protocol::AnthropicMessages => json!({
                "model":"pilot","stream":true,"max_tokens":900,
                "system":[{"type":"text","text":"trusted","cache_control":{"type":"ephemeral"}}],
                "messages":[{"role":"user","content":[{"type":"text",
                    "text":"Where is the atlas?","cache_control":{"type":"ephemeral"}}]}],
                "tools":(NAMES.map(|name| json!({
                    "name":name,"description":description,"input_schema":schema()})))
            }),
        };
        assert_eq!(sent(&dialogue), expected);
    }
}

#[test]
fn the_marks_of_the_cache_stay_at_the_two_ends_and_out_of_the_history() {
    let marks = |body: &Value| body.to_string().matches("cache_control").count();
    let mut dialogue = dialogue(Protocol::AnthropicMessages);
    for turn in 0..3 {
        dialogue.ask("q").unwrap();
        let called = calls(
            Protocol::AnthropicMessages,
            &[
                ("c1", "search_catalog", json!({"text":"a"})),
                ("c2", "open_help", json!({"text":"b"})),
            ],
        );
        for step in 0..2 {
            let body = sent(&dialogue);
            assert_eq!(marks(&body), 2, "turn {turn}, step {step}: {body}");
            let last = |list: &Value| list.as_array().unwrap().last().unwrap().clone();
            let end = last(&last(&body["messages"])["content"]);
            assert_eq!(end["cache_control"], json!({"type":"ephemeral"}));
            assert_eq!(last(&body["system"])["cache_control"], end["cache_control"]);
            if step == 0 {
                receive(&mut dialogue, &called).unwrap();
                let results = vec![output("c1", "one"), output("c2", "two")];
                dialogue.answer_calls(results).unwrap();
            }
        }
        receive(&mut dialogue, &answer(Protocol::AnthropicMessages, "Done.")).unwrap();
    }
}

#[test]
fn the_compatible_dialect_spells_the_limit_as_other_servers_document() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        dialogue.ask("q").unwrap();
        let body = dialogue.request(ChatDialect::Compatible).unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["max_tokens"], 900);
        assert_eq!(body["stream"], true);
        assert!(body.get("max_completion_tokens").is_none());
        assert!(body.get("stream_options").is_none());
    }
}

#[test]
fn three_turns_with_two_tool_calls_keep_the_history_append_only() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        let mut earlier: Vec<Value> = Vec::new();
        let mut only_grows = |dialogue: &Dialogue| {
            let messages = unmarked(dialogue)["messages"].as_array().unwrap().clone();
            assert!(messages.len() > earlier.len());
            assert_eq!(messages[..earlier.len()], earlier[..]);
            earlier = messages;
        };

        dialogue.ask("Do you have the atlas?").unwrap();
        only_grows(&dialogue);
        let step = receive(
            &mut dialogue,
            &calls(
                protocol,
                &[("c1", "search_catalog", json!({"text":"atlas"}))],
            ),
        )
        .unwrap();
        let Step::Calls {
            calls: asked,
            usage,
            ..
        } = step
        else {
            panic!("expected a call");
        };
        assert_eq!(usage.unwrap().input_tokens, 20);
        assert_eq!(asked.len(), 1);
        assert_eq!(
            (asked[0].id.as_str(), asked[0].name.as_str()),
            ("c1", "search_catalog")
        );
        assert_eq!(asked[0].arguments.get("text"), Some(&json!("atlas")));
        dialogue
            .answer_calls(vec![output("c1", "2 copies")])
            .unwrap();
        only_grows(&dialogue);
        assert_eq!(
            expect_answer(receive(&mut dialogue, &answer(protocol, "Yes, two.")).unwrap()),
            "Yes, two."
        );

        dialogue.ask("How do I lend one?").unwrap();
        only_grows(&dialogue);
        receive(
            &mut dialogue,
            &calls(protocol, &[("c2", "open_help", json!({"text":"lend"}))]),
        )
        .unwrap();
        dialogue
            .answer_calls(vec![ToolOutput {
                failed: true,
                ..output("c2", "No such page.")
            }])
            .unwrap();
        only_grows(&dialogue);
        receive(&mut dialogue, &answer(protocol, "I could not find it.")).unwrap();

        dialogue.ask("Thank you.").unwrap();
        only_grows(&dialogue);
        receive(&mut dialogue, &answer(protocol, "Good work.")).unwrap();
    }
}

#[test]
fn the_assistant_message_goes_back_as_it_came() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        dialogue.ask("q").unwrap();
        let body = calls(
            protocol,
            &[
                ("c1", "search_catalog", json!({"text":"a"})),
                ("c2", "open_help", json!({"text":"b"})),
            ],
        );
        receive(&mut dialogue, &body).unwrap();
        // Results may arrive in any order and leave in the order of the calls.
        dialogue
            .answer_calls(vec![
                ToolOutput {
                    failed: true,
                    ..output("c2", "two")
                },
                output("c1", "one"),
            ])
            .unwrap();
        let messages = unmarked(&dialogue)["messages"].clone();
        match protocol {
            Protocol::ChatCompletions => {
                let source = &body["choices"][0]["message"];
                assert_eq!(
                    messages[2],
                    json!({"role":"assistant","content":null,
                        "reasoning_content":"private reasoning",
                        "tool_calls":source["tool_calls"]})
                );
                assert_eq!(
                    messages[3],
                    json!({"role":"tool","tool_call_id":"c1","content":"one"})
                );
                assert_eq!(
                    messages[4],
                    json!({"role":"tool","tool_call_id":"c2","content":"two"})
                );
            }
            Protocol::AnthropicMessages => {
                assert_eq!(
                    messages[1],
                    json!({"role":"assistant","content":body["content"]})
                );
                assert_eq!(
                    messages[2],
                    json!({"role":"user","content":[
                        {"type":"tool_result","tool_use_id":"c1","content":"one","is_error":false},
                        {"type":"tool_result","tool_use_id":"c2","content":"two","is_error":true}]})
                );
            }
        }
    }
}

#[test]
fn text_beside_a_call_is_delivered_with_it() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        dialogue.ask("q").unwrap();
        let mut body = calls(protocol, &[("c1", "open_help", json!({}))]);
        match protocol {
            Protocol::ChatCompletions => {
                body["choices"][0]["message"]["content"] = json!("Looking.");
                // Some compatible servers finish with "stop" and an empty argument string.
                body["choices"][0]["finish_reason"] = json!("stop");
                body["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"] = json!("");
            }
            Protocol::AnthropicMessages => body["content"]
                .as_array_mut()
                .unwrap()
                .insert(1, json!({"type":"text","text":"Looking."})),
        }
        let Step::Calls { text, calls, .. } = receive(&mut dialogue, &body).unwrap() else {
            panic!("expected a call");
        };
        assert_eq!(text, "Looking.");
        assert!(calls[0].arguments.is_empty());
    }
}

#[test]
fn forgetting_old_turns_removes_whole_turns_and_bound_reasoning() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        for (question, call) in [("one", "c1"), ("two", "c2"), ("three", "c3")] {
            dialogue.ask(question).unwrap();
            receive(
                &mut dialogue,
                &calls(protocol, &[(call, "open_help", json!({}))]),
            )
            .unwrap();
            assert_eq!(dialogue.keep_last(1), Err(ProviderError::InvalidRequest));
            dialogue.answer_calls(vec![output(call, "found")]).unwrap();
            receive(&mut dialogue, &answer(protocol, "ok")).unwrap();
        }
        // Nothing to forget leaves the reasoning where it is.
        dialogue.keep_last(3).unwrap();
        dialogue.ask("four").unwrap();
        assert!(sent(&dialogue).to_string().contains("\"one\""));
        assert!(
            protocol == Protocol::ChatCompletions
                || sent(&dialogue).to_string().contains("signature")
        );
        dialogue.discard_turn();

        dialogue.keep_last(2).unwrap();
        dialogue.ask("five").unwrap();
        let body = sent(&dialogue);
        let messages = body["messages"].as_array().unwrap();
        let first = usize::from(protocol == Protocol::ChatCompletions);
        assert_eq!(
            messages[first],
            match protocol {
                Protocol::ChatCompletions => json!({"role":"user","content":"two"}),
                Protocol::AnthropicMessages => {
                    json!({"role":"user","content":[{"type":"text","text":"two"}]})
                }
            }
        );
        let text = body.to_string();
        assert!(!text.contains("\"four\"") && !text.contains("c1"));
        match protocol {
            Protocol::ChatCompletions => assert!(text.contains("private reasoning")),
            Protocol::AnthropicMessages => {
                assert!(!text.contains("thinking") && text.contains("tool_use"));
            }
        }
        dialogue.discard_turn();
        dialogue.keep_last(0).unwrap();
        dialogue.ask("six").unwrap();
        assert_eq!(
            sent(&dialogue)["messages"].as_array().unwrap().len(),
            first + 1
        );
    }
}

#[test]
fn only_the_next_valid_move_is_accepted() {
    let refused = Err(ProviderError::InvalidRequest);
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        assert_eq!(
            dialogue.request(ChatDialect::OpenAi).err(),
            Some(ProviderError::InvalidRequest)
        );
        assert!(receive(&mut dialogue, &answer(protocol, "unasked")).is_err());
        assert_eq!(dialogue.answer_calls(vec![]), refused);
        assert_eq!(dialogue.ask("  "), refused);
        assert_eq!(dialogue.ask(&"q".repeat(16 * 1024 + 1)), refused);

        dialogue.ask("q").unwrap();
        assert_eq!(dialogue.ask("again"), refused);
        assert_eq!(dialogue.answer_calls(vec![]), refused);
        let two = calls(
            protocol,
            &[
                ("c1", "open_help", json!({})),
                ("c2", "open_help", json!({})),
            ],
        );
        receive(&mut dialogue, &two).unwrap();
        assert!(dialogue.request(ChatDialect::OpenAi).is_err());
        assert_eq!(dialogue.ask("again"), refused);
        for wrong in [
            vec![],
            vec![output("c1", "x")],
            vec![output("c1", "x"), output("c1", "x")],
            vec![output("c1", "x"), output("other", "x")],
            vec![output("c1", "x"), output("c2", "x"), output("c2", "x")],
            vec![output("c1", "x"), output("c2", " ")],
            vec![output("c1", "x"), output("c2", &"x".repeat(16 * 1024 + 1))],
        ] {
            assert_eq!(dialogue.answer_calls(wrong), refused);
        }
        dialogue
            .answer_calls(vec![output("c1", "x"), output("c2", "x")])
            .unwrap();
        receive(&mut dialogue, &answer(protocol, "done")).unwrap();
    }
}

#[test]
fn a_refused_reply_changes_nothing_and_the_turn_can_be_discarded() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        dialogue.ask("q").unwrap();
        let before = dialogue.request(ChatDialect::OpenAi).unwrap();
        let unknown = calls(protocol, &[("c1", "delete_everything", json!({}))]);
        assert_eq!(
            receive(&mut dialogue, &unknown).err(),
            Some(ProviderError::UnknownTool)
        );
        assert_eq!(
            dialogue.receive(503, b"private").err(),
            Some(ProviderError::Unavailable)
        );
        assert_eq!(dialogue.request(ChatDialect::OpenAi).unwrap(), before);
        dialogue.discard_turn();
        dialogue.ask("other").unwrap();
        assert!(!sent(&dialogue).to_string().contains("\"q\""));
    }
}

fn refusal(protocol: Protocol, body: &Value) -> Option<ProviderError> {
    let mut dialogue = dialogue(protocol);
    dialogue.ask("q").unwrap();
    receive(&mut dialogue, body).err()
}

#[test]
fn malformed_and_excessive_calls_are_refused_in_both_protocols() {
    for protocol in FORMATS {
        let same = calls(
            protocol,
            &[
                ("c1", "open_help", json!({})),
                ("c1", "open_help", json!({})),
            ],
        );
        assert_eq!(refusal(protocol, &same), Some(ProviderError::InvalidReply));
        let many = |count: usize| {
            let ids: Vec<String> = (0..count).map(|i| format!("c{i}")).collect();
            let list: Vec<_> = ids
                .iter()
                .map(|id| (id.as_str(), "open_help", json!({})))
                .collect();
            calls(protocol, &list)
        };
        assert_eq!(refusal(protocol, &many(8)), None);
        assert_eq!(refusal(protocol, &many(9)), Some(ProviderError::TooLarge));
        let sized = |len| {
            calls(
                protocol,
                &[("c1", "open_help", json!({"text":"x".repeat(len)}))],
            )
        };
        assert_eq!(refusal(protocol, &sized(8000)), None);
        assert_eq!(
            refusal(protocol, &sized(8192)),
            Some(ProviderError::TooLarge)
        );
        for id in [String::new(), "i".repeat(257)] {
            assert_eq!(
                refusal(protocol, &calls(protocol, &[(&id, "open_help", json!({}))])),
                Some(ProviderError::InvalidReply)
            );
        }
        for input in [json!([]), json!("text"), json!(1), Value::Null] {
            assert_eq!(
                refusal(protocol, &calls(protocol, &[("c1", "open_help", input)])),
                Some(ProviderError::InvalidReply)
            );
        }
        assert_eq!(
            refusal(protocol, &answer(protocol, " ")),
            Some(ProviderError::InvalidReply)
        );
    }
}

#[test]
fn completion_fields_decide_whether_a_call_may_run() {
    let chat = Protocol::ChatCompletions;
    let valid = calls(chat, &[("c1", "open_help", json!({}))]);
    let message = |key: &str, value: Value| {
        let mut body = valid.clone();
        body["choices"][0]["message"][key] = value;
        body
    };
    let finish = |reason: &str| {
        let mut body = valid.clone();
        body["choices"][0]["finish_reason"] = json!(reason);
        body
    };
    let mut broken = valid.clone();
    broken["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"] = json!("{\"te");
    let mut custom = valid.clone();
    custom["choices"][0]["message"]["tool_calls"][0]["type"] = json!("custom");
    for (body, expected) in [
        (finish("length"), ProviderError::Incomplete),
        (
            finish("insufficient_system_resource"),
            ProviderError::Incomplete,
        ),
        (finish("content_filter"), ProviderError::Refused),
        (finish("function_call"), ProviderError::UnsupportedContent),
        (message("refusal", json!("no")), ProviderError::Refused),
        (
            message("function_call", json!({})),
            ProviderError::UnsupportedContent,
        ),
        (
            message("tool_calls", json!([])),
            ProviderError::InvalidReply,
        ),
        (
            message("tool_calls", Value::Null),
            ProviderError::InvalidReply,
        ),
        (message("role", json!("user")), ProviderError::InvalidReply),
        (broken, ProviderError::InvalidReply),
        (custom, ProviderError::UnsupportedContent),
    ] {
        assert_eq!(refusal(chat, &body), Some(expected), "{body}");
    }

    let messages = Protocol::AnthropicMessages;
    let valid = calls(messages, &[("c1", "open_help", json!({}))]);
    let stop = |reason: Value| {
        let mut body = valid.clone();
        body["stop_reason"] = reason;
        body
    };
    let mut absent = answer(messages, "text");
    absent["stop_reason"] = json!("tool_use");
    let mut foreign = valid.clone();
    foreign["content"][0]["type"] = json!("server_tool_use");
    for (body, expected) in [
        (stop(json!("max_tokens")), ProviderError::Incomplete),
        (stop(json!("pause_turn")), ProviderError::Incomplete),
        (
            stop(json!("schema_enforcement_failed")),
            ProviderError::Incomplete,
        ),
        (stop(Value::Null), ProviderError::Incomplete),
        (stop(json!("refusal")), ProviderError::Refused),
        (stop(json!("end_turn")), ProviderError::InvalidReply),
        (absent, ProviderError::InvalidReply),
        (foreign, ProviderError::UnsupportedContent),
    ] {
        assert_eq!(refusal(messages, &body), Some(expected), "{body}");
    }
}

#[test]
fn every_truncation_and_the_wrong_protocol_are_refused() {
    for protocol in FORMATS {
        let bytes = calls(protocol, &[("c1", "open_help", json!({"text":"é"}))])
            .to_string()
            .into_bytes();
        let mut dialogue = dialogue(protocol);
        dialogue.ask("q").unwrap();
        for end in 0..bytes.len() {
            assert_eq!(
                dialogue.receive(200, &bytes[..end]).err(),
                Some(ProviderError::InvalidReply)
            );
        }
        let other = if protocol == FORMATS[0] {
            FORMATS[1]
        } else {
            FORMATS[0]
        };
        assert_eq!(
            refusal(protocol, &answer(other, "text")),
            Some(ProviderError::InvalidReply)
        );
        let mut padded = answer(protocol, "x").to_string().into_bytes();
        padded.resize(MAX_REPLY_BYTES + 1, b' ');
        assert_eq!(
            dialogue.receive(200, &padded).err(),
            Some(ProviderError::TooLarge)
        );
        assert!(dialogue.receive(200, &padded[..MAX_REPLY_BYTES]).is_ok());
    }
    let duplicate = br#"{"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"a","content":"b"}}]}"#;
    let mut dialogue = dialogue(Protocol::ChatCompletions);
    dialogue.ask("q").unwrap();
    assert!(dialogue.receive(200, duplicate).is_err());
}

#[test]
fn a_history_over_the_body_limit_is_refused_until_it_is_trimmed() {
    for protocol in FORMATS {
        let mut dialogue = dialogue(protocol);
        let long = "q".repeat(16 * 1024);
        let mut turns = 0;
        let over = loop {
            dialogue.ask(&long).unwrap();
            match dialogue.request(ChatDialect::OpenAi) {
                Ok(body) => assert!(body.len() <= MAX_REQUEST_BYTES),
                Err(error) => break error,
            }
            receive(&mut dialogue, &answer(protocol, "ok")).unwrap();
            turns += 1;
        };
        assert_eq!((over, turns), (ProviderError::TooLarge, 31));
        dialogue.discard_turn();
        dialogue.keep_last(5).unwrap();
        dialogue.ask(&long).unwrap();
        assert!(dialogue.request(ChatDialect::OpenAi).is_ok());
    }
}

#[test]
fn tools_and_setup_are_checked_before_any_request() {
    let long = "d".repeat(2049);
    let wide = json!({"type":"object","description":"x".repeat(4096)});
    for (name, description, schema) in [
        ("", "d", schema()),
        ("with space", "d", schema()),
        ("acentuação", "d", schema()),
        (&"n".repeat(65), "d", schema()),
        ("ok", " ", schema()),
        ("ok", &long, schema()),
        ("ok", "d", json!([])),
        ("ok", "d", json!({"type":"string"})),
        ("ok", "d", wide),
    ] {
        assert_eq!(
            Tool::new(name, description, schema).err(),
            Some(ProviderError::InvalidRequest)
        );
    }
    assert!(Tool::new(&"n".repeat(64), "d", schema()).is_ok());

    let invalid: [fn(&mut Setup); 7] = [
        |s| s.model = " ".into(),
        |s| s.instructions = "\n".into(),
        |s| s.instructions = "s".repeat(8193),
        |s| s.tools = vec![tool("same"), tool("same")],
        |s| s.tools = (0..33).map(|i| tool(&format!("t{i}"))).collect(),
        |s| s.output_tokens = 0,
        |s| s.output_tokens = 16_385,
    ];
    for change in invalid {
        let mut setup = setup();
        change(&mut setup);
        assert_eq!(
            Dialogue::new(Protocol::ChatCompletions, setup).err(),
            Some(ProviderError::InvalidRequest)
        );
    }
    // Without tools the field is absent, since an empty list is refused by some providers.
    for protocol in FORMATS {
        let mut setup = setup();
        setup.tools.clear();
        let mut dialogue = Dialogue::new(protocol, setup).unwrap();
        dialogue.ask("q").unwrap();
        assert!(sent(&dialogue).get("tools").is_none());
    }
}
