// SPDX-License-Identifier: GPL-3.0-or-later
//! What a conversation costs, with the instructions and the tools that Elzevir sends
//! (docs/specs/interface/assistant.md, section 4, item 18). There is no provider here: the
//! size of each request, in bytes, stands for its tokens, and the cache is played by the
//! rules that Anthropic documents.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_ai::provider::dialogue::{Dialogue, Setup, Step};
use elzevir_ai::provider::tools::{Tool as ProviderTool, ToolOutput};
use elzevir_ai::provider::{ChatDialect, Protocol};
use elzevir_app::assistant::tools::Tool;
use elzevir_app::assistant::{STEP_TOKENS, TURNS_SENT, instructions};
use serde_json::{Value, json};

/// What a byte costs when it goes to the cache and when it comes from it, in hundredths of
/// the ordinary price. The reading is the dearest among the models.
const WRITTEN: usize = 125;
const READ: usize = 10;

fn dialogue(protocol: Protocol) -> Dialogue {
    let tools = Tool::offered(true).map(|tool| {
        let offer = tool.offer();
        ProviderTool::new(offer.name, offer.description, offer.schema).unwrap()
    });
    let setup = Setup {
        model: "fictional-talker".into(),
        instructions: instructions(true),
        tools: tools.collect(),
        output_tokens: STEP_TOKENS,
    };
    Dialogue::new(protocol, setup).unwrap()
}

/// The parts of a request in the order the provider reads them, and whether each is marked.
fn parts(body: &Value) -> Vec<(String, bool)> {
    let list = |value: &Value| value.as_array().unwrap().clone();
    let mut parts = [list(&body["tools"]), list(&body["system"])].concat();
    for message in list(&body["messages"]) {
        parts.extend(list(&message["content"]));
    }
    parts
        .into_iter()
        .map(|mut part| {
            let marked = part.as_object_mut().unwrap().remove("cache_control");
            (part.to_string(), marked.is_some())
        })
        .collect()
}

fn size(parts: &[String]) -> usize {
    parts.iter().map(String::len).sum()
}

/// Asks `questions`, each answered after two rounds of tools, and says what each turn cost
/// without the cache and with it.
fn costs(questions: usize) -> Vec<(usize, usize)> {
    let mut dialogue = dialogue(Protocol::AnthropicMessages);
    let mut kept: Vec<Vec<String>> = Vec::new();
    let found: Vec<_> = (1..=10)
        .map(|n| {
            json!({"record":format!("r{n}"),"title":"A fictional title of the usual size",
                "by":"Fictional, Author","year":1999,"available":2})
        })
        .collect();
    let found = json!({"total":10,"records":found}).to_string();
    let mut turns = Vec::new();
    for turn in 1..=questions {
        // Each question is another one, or an old turn that leaves would seem to stay.
        let question = format!("Do you have a book about the sea, for a child of {turn}?");
        dialogue.ask(&question).unwrap();
        let (mut whole, mut with_cache) = (0, 0);
        for step in 0..3 {
            let body = dialogue.request(ChatDialect::OpenAi).unwrap();
            let parts = parts(&serde_json::from_slice(&body).unwrap());
            let marks = parts.iter().enumerate().filter(|(_, (_, marked))| *marked);
            let ends: Vec<_> = marks.map(|(at, _)| at + 1).collect();
            let texts: Vec<_> = parts.into_iter().map(|(text, _)| text).collect();
            let hit = kept.iter().filter(|one| texts.starts_with(one));
            let read = size(hit.max_by_key(|one| one.len()).map_or(&[], Vec::as_slice));
            let marked = size(&texts[..*ends.last().unwrap()]);
            let all = size(&texts);
            whole += all * 100;
            with_cache += read * READ + (marked - read) * WRITTEN + (all - marked) * 100;
            kept.extend(ends.iter().map(|&end| texts[..end].to_vec()));

            let block = if step < 2 {
                json!({"type":"tool_use","id":"c1","name":"search_catalog",
                    "input":{"text":"sea"}})
            } else {
                json!({"type":"text","text":"There are ten. The first is [r1]."})
            };
            let reason = if step < 2 { "tool_use" } else { "end_turn" };
            let reply = json!({"type":"message","role":"assistant","stop_reason":reason,
                "content":[block]});
            let next = dialogue.receive(200, reply.to_string().as_bytes()).unwrap();
            match next {
                Step::Calls { .. } => dialogue
                    .answer_calls(vec![ToolOutput {
                        call: "c1".into(),
                        content: found.clone(),
                        failed: false,
                    }])
                    .unwrap(),
                Step::Answer { .. } => assert_eq!(step, 2),
            }
        }
        dialogue.keep_last(TURNS_SENT).unwrap();
        turns.push((whole / 100, with_cache / 100));
    }
    turns
}

#[test]
fn the_cache_takes_more_than_half_of_the_cost_of_reading() {
    let turns = costs(8);
    for (n, (before, after)) in turns.iter().enumerate() {
        let left = after * 100 / before;
        println!(
            "question {}: {before} before, {after} after, {left}%",
            n + 1
        );
        assert!(left < 60, "question {}: {left}%", n + 1);
    }
}

#[test]
fn a_request_begins_as_the_one_before_it_in_both_protocols() {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let fixed = |dialogue: &mut Dialogue, question: &str| {
            dialogue.ask(question).unwrap();
            let body = dialogue.request(ChatDialect::OpenAi).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            let first = match protocol {
                Protocol::ChatCompletions => body["messages"][0].clone(),
                Protocol::AnthropicMessages => body["system"].clone(),
            };
            (body["tools"].clone(), first)
        };
        // Two conversations, of two people, on any day.
        let one = fixed(&mut dialogue(protocol), "Where is the atlas?");
        assert_eq!(one, fixed(&mut dialogue(protocol), "Who wrote this?"));
    }
}
