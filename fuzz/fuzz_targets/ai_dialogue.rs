// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_ai::provider::{
    ChatDialect, Protocol,
    dialogue::{Dialogue, MAX_REPLY_BYTES, Setup, Step},
    tools::{Tool, ToolOutput},
};
use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};

// The reply of a provider is untrusted: whatever arrives, either it is refused and
// the history stays, or it is a finished step whose replay is a valid request.
fuzz_target!(|bytes: &[u8]| {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let tool = Tool::new("search", "Searches.", json!({"type":"object"})).unwrap();
        let mut dialogue = Dialogue::new(
            protocol,
            Setup {
                model: "fuzz".into(),
                instructions: "instructions".into(),
                tools: vec![tool],
                output_tokens: 1,
            },
        )
        .unwrap();
        dialogue.ask("question").unwrap();
        let before = dialogue.request(ChatDialect::OpenAi).unwrap();
        match dialogue.receive(200, bytes) {
            Err(_) => assert_eq!(dialogue.request(ChatDialect::OpenAi).unwrap(), before),
            Ok(Step::Answer { text, .. }) => {
                assert!(bytes.len() <= MAX_REPLY_BYTES && !text.trim().is_empty());
                dialogue.ask("next").unwrap();
                replays(&dialogue);
            }
            Ok(Step::Calls { calls, .. }) => {
                assert!((1..=8).contains(&calls.len()));
                assert!(calls.iter().all(|call| call.name == "search"));
                let outputs = calls.into_iter().map(|call| ToolOutput {
                    call: call.id,
                    content: "result".into(),
                    failed: false,
                });
                dialogue.answer_calls(outputs.collect()).unwrap();
                replays(&dialogue);
            }
        }
    }
});

// Escaping can take a long reply over the request limit, which is a refusal too.
fn replays(dialogue: &Dialogue) {
    if let Ok(body) = dialogue.request(ChatDialect::OpenAi) {
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert!(body["messages"].as_array().unwrap().len() >= 3);
    }
}
