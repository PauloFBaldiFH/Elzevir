// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the scenarios of the assistant (docs/specs/interface/assistant.md, section 11)
//! against a real provider, over the fictional catalog of the tests, and says which ones
//! it answered well. Every question is a paid request: decision D7 of ADR 0028 asks for
//! an authorization each time.
//!
//!     ELZEVIR_TRIAL_ENDPOINT=https://… ELZEVIR_TRIAL_MODEL=… ELZEVIR_TRIAL_KEY=… \
//!         cargo run -p elzevir --example assistant-trial -- pt-BR
//!
//! `ELZEVIR_TRIAL_PROTOCOL` is `chat-completions` (when absent) or `anthropic-messages`.
//! With no endpoint, the simulated model answers and nothing leaves the computer.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "check tool: fails loudly"
)]

#[path = "../tests/assistant_site/mod.rs"]
mod assistant_site;
#[path = "../tests/fictional_catalog/mod.rs"]
mod fictional_catalog;
#[path = "../tests/scenario_suite/mod.rs"]
mod scenario_suite;

use std::io::Write as _;
use std::sync::Arc;

use assistant_site::{Connection, NOWHERE};
use elzevir::ai_center::Internet;
use elzevir_app::ai_center::AiProtocol;
use scenario_suite::{Simulated, Suite};

fn variable(name: &str) -> Option<String> {
    std::env::var(format!("ELZEVIR_TRIAL_{name}")).ok()
}

#[tokio::main]
async fn main() {
    let language = match std::env::args().nth(1).as_deref() {
        None | Some("pt-BR") => "pt-BR",
        Some("en") => "en",
        Some(_) => panic!("usage: assistant-trial [pt-BR|en]"),
    };
    let suite = if let Some(endpoint) = variable("ENDPOINT") {
        let protocol = match variable("PROTOCOL").as_deref() {
            None | Some("chat-completions") => AiProtocol::ChatCompletions,
            Some("anthropic-messages") => AiProtocol::AnthropicMessages,
            Some(_) => panic!("ELZEVIR_TRIAL_PROTOCOL is not a protocol"),
        };
        let connection = Connection {
            provider: "Trial",
            protocol,
            endpoint: &endpoint,
            model: &variable("MODEL").expect("ELZEVIR_TRIAL_MODEL"),
            key: &variable("KEY").expect("ELZEVIR_TRIAL_KEY"),
        };
        Suite::open(language, Arc::new(Internet), None, connection).await
    } else {
        let model = Simulated::default();
        Suite::open(language, Arc::new(model.clone()), Some(model), NOWHERE).await
    };
    let mut out = std::io::stdout().lock();
    let (mut asked, mut good) = (0, 0);
    suite
        .run(|scenario, wording, did, wrong| {
            asked += 1;
            if wrong.is_empty() {
                good += 1;
                writeln!(out, "ok   {}: {wording}", scenario.id).unwrap();
            } else {
                writeln!(out, "FAIL {}: {wording}", scenario.id).unwrap();
                for one in wrong {
                    writeln!(out, "     {one}").unwrap();
                }
                writeln!(out, "     answer: {}", did.answer).unwrap();
            }
        })
        .await;
    writeln!(out, "{good} of {asked}").unwrap();
}
