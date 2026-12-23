// SPDX-License-Identifier: GPL-3.0-or-later
//! A provider that answers what the test prepared and keeps what it was sent.
#![allow(
    dead_code,
    reason = "each test binary that declares this module uses only part of it"
)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use elzevir::ai_center::Provider;
use elzevir_ai::provider::ChatDialect;
use elzevir_ai::provider::dialogue::{Dialogue, Step};
use elzevir_ai::provider::transport::{
    Check, HttpsProvider, ModelList, Probe, Progress, TransportError,
};
use elzevir_app::ai_control::Waiting;
use serde_json::{Value, json};
use tokio::sync::Notify;

/// What the provider does with the next request.
pub(crate) enum Reply {
    Says(&'static str),
    Calls(&'static str, Value),
    Breaks(TransportError),
    /// Holds the reply until the test lets it go.
    Waits(Arc<Notify>, Box<Reply>),
    /// Writes this much before the rest.
    Writes(&'static str, Box<Reply>),
}

#[derive(Clone, Default)]
pub(crate) struct Simulated {
    replies: Arc<Mutex<VecDeque<Reply>>>,
    /// Every request, as the provider would read it.
    read: Arc<Mutex<Vec<String>>>,
}

impl Simulated {
    pub(crate) fn will(&self, replies: impl IntoIterator<Item = Reply>) {
        self.replies.lock().unwrap().extend(replies);
    }

    pub(crate) fn requests(&self) -> Vec<String> {
        self.read.lock().unwrap().clone()
    }

    /// What the last tool gave the model.
    pub(crate) fn given(&self) -> String {
        let request: Value = serde_json::from_str(self.requests().last().unwrap()).unwrap();
        let messages = request.pointer("/messages").and_then(Value::as_array);
        let last = messages.and_then(|all| all.last()).unwrap();
        assert_eq!(last.pointer("/role").unwrap(), "tool");
        let content = last.pointer("/content").and_then(Value::as_str);
        content.unwrap().to_owned()
    }
}

fn says(text: &str) -> Value {
    json!({ "choices": [{ "finish_reason": "stop",
        "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 7 } })
}

impl Provider for Simulated {
    fn models(&self, _: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        Box::pin(std::future::ready(Err(TransportError::NoModelList)))
    }

    fn probe(&self, _: HttpsProvider, _: String) -> Waiting<'_, Probe> {
        Box::pin(std::future::ready(Probe {
            models: Err(TransportError::NoModelList),
            answer: Check::Passed,
            tool: Check::Passed,
            image: Check::NotShown,
            dialect: ChatDialect::Compatible,
        }))
    }

    fn converse<'a>(
        &'a self,
        _: &'a HttpsProvider,
        dialogue: &'a mut Dialogue,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        Box::pin(async move {
            let request = dialogue.request(ChatDialect::Compatible)?;
            self.read
                .lock()
                .unwrap()
                .push(String::from_utf8(request).unwrap());
            let reply = self.replies.lock().unwrap().pop_front();
            let mut reply = reply.expect("no reply was prepared");
            loop {
                reply = match reply {
                    Reply::Waits(gate, held) => {
                        gate.notified().await;
                        *held
                    }
                    Reply::Writes(text, rest) => {
                        hear(Progress::Text(text));
                        *rest
                    }
                    last => {
                        reply = last;
                        break;
                    }
                };
            }
            let body = match reply {
                Reply::Says(text) => says(text),
                Reply::Calls(tool, arguments) => {
                    json!({ "choices": [{ "finish_reason": "tool_calls", "message": {
                        "role": "assistant", "content": null, "tool_calls": [{
                            "id": "call-1", "type": "function",
                            "function": { "name": tool, "arguments": arguments.to_string() },
                        }] } }] })
                }
                Reply::Breaks(error) => return Err(error),
                // Let go above.
                Reply::Waits(..) | Reply::Writes(..) => return Err(TransportError::Busy),
            };
            Ok(dialogue.receive(200, body.to_string().as_bytes())?)
        })
    }
}
