// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_ai::provider::{
    Protocol, ProviderError,
    dialogue::{Dialogue, Setup, Step},
    events::EventReader,
    tools::Tool,
};
use libfuzzer_sys::fuzz_target;
use serde_json::json;

// A stream gives the same result however the network splits it, and an answer the
// dialogue accepts is exactly the text that was handed over in pieces.
fuzz_target!(|bytes: &[u8]| {
    let Some((&size, bytes)) = bytes.split_first() else {
        return;
    };
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        let whole = read(protocol, bytes, bytes.len().max(1));
        let split = read(protocol, bytes, usize::from(size).max(1));
        assert!(whole == split);
        let (Ok(reply), shown) = whole else {
            continue;
        };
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
        if let Ok(Step::Answer { text, .. }) = dialogue.receive(200, &reply) {
            assert!(text == shown);
        }
    }
});

fn read(protocol: Protocol, bytes: &[u8], size: usize) -> (Result<Vec<u8>, ProviderError>, String) {
    let mut reader = EventReader::new(protocol);
    let mut shown = String::new();
    for chunk in bytes.chunks(size) {
        match reader.push(chunk, &mut |text| shown.push_str(text)) {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) => return (Err(error), shown),
        }
    }
    (reader.finish(), shown)
}
