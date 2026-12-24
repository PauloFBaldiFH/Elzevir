// SPDX-License-Identifier: GPL-3.0-or-later
//! A dialogue of turns with tools, kept in memory and append-only by construction.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{
    ChatDialect, OutputLimit, Protocol, ProviderError, Usage, check_status, response,
    tools::{Tool, ToolCall, ToolOutput, encode_outputs},
    valid_model,
};

/// Maximum encoded request of a dialogue, its whole history included.
pub const MAX_REQUEST_BYTES: usize = 512 * 1024;
/// Maximum reply to a dialogue request, reasoning included.
pub const MAX_REPLY_BYTES: usize = 256 * 1024;

const MAX_INSTRUCTIONS: usize = 8 * 1024;
const MAX_TEXT: usize = 16 * 1024;
const MAX_TOOLS: usize = 32;
const MAX_CALLS: usize = 8;
const MAX_CALL_ID: usize = 256;
const MAX_OUTPUT_TOKENS: u32 = 16_384;

/// What stays the same through a whole dialogue.
pub struct Setup {
    /// Free-text model identifier.
    pub model: String,
    /// Trusted application instructions.
    pub instructions: String,
    /// The closed list of tools, possibly empty.
    pub tools: Vec<Tool>,
    /// Output limit of each reply, which also counts the model's reasoning.
    pub output_tokens: u32,
}

/// The model's next step. It has no Debug, since it carries what was said.
pub enum Step {
    /// The turn ended with this untrusted text.
    Answer {
        /// The answer, never blank.
        text: String,
        /// Usage supplied with the reply, if any.
        usage: Option<Usage>,
    },
    /// The model waits for the results of these calls, one or more.
    Calls {
        /// What the model wrote beside the calls, often empty.
        text: String,
        /// Calls to tools of the dialogue's list, each with its own identifier.
        calls: Vec<ToolCall>,
        /// Usage supplied with the reply, if any.
        usage: Option<Usage>,
    },
}

enum Waiting {
    Question,
    Reply,
    Results(Vec<String>),
}

/// Turns exchanged with one model. Providers refuse a history whose instructions,
/// tools or earlier messages changed, so none of them can be edited here.
/// It has no Debug, since it holds the whole conversation.
pub struct Dialogue {
    protocol: Protocol,
    setup: Setup,
    messages: Vec<Value>,
    // Where the question of each turn is in `messages`.
    turns: Vec<usize>,
    waiting: Waiting,
}

/// The parts of a reply that both protocols share, before any check of the calls.
pub(super) struct Reply {
    /// The assistant message to send back in later requests.
    pub message: Value,
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub usage: Option<Usage>,
}

impl Dialogue {
    /// Opens an empty dialogue. Nothing is sent.
    ///
    /// # Errors
    ///
    /// Refuses blank or excessive settings and two tools with one name.
    pub fn new(protocol: Protocol, setup: Setup) -> Result<Self, ProviderError> {
        let names: BTreeSet<_> = setup.tools.iter().map(Tool::name).collect();
        if !valid_model(&setup.model)
            || !within(&setup.instructions, MAX_INSTRUCTIONS)
            || setup.tools.len() > MAX_TOOLS
            || names.len() != setup.tools.len()
            || !(1..=MAX_OUTPUT_TOKENS).contains(&setup.output_tokens)
        {
            return Err(ProviderError::InvalidRequest);
        }
        Ok(Self {
            protocol,
            setup,
            messages: Vec::new(),
            turns: Vec::new(),
            waiting: Waiting::Question,
        })
    }

    /// The protocol whose messages this dialogue holds.
    #[must_use]
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// Opens a turn with the person's question.
    ///
    /// # Errors
    ///
    /// Refuses a blank or long question, or one asked while a turn is open.
    pub fn ask(&mut self, question: &str) -> Result<(), ProviderError> {
        if !matches!(self.waiting, Waiting::Question) || !within(question, MAX_TEXT) {
            return Err(ProviderError::InvalidRequest);
        }
        self.turns.push(self.messages.len());
        let content = match self.protocol {
            Protocol::ChatCompletions => json!(question),
            Protocol::AnthropicMessages => json!([{"type":"text","text":question}]),
        };
        self.messages.push(json!({"role":"user","content":content}));
        self.waiting = Waiting::Reply;
        Ok(())
    }

    /// Encodes the request the provider has to answer now, by events.
    ///
    /// # Errors
    ///
    /// Refuses when no reply is due, and when the history exceeds the byte cap.
    /// In the second case discard the turn, forget older ones and ask again.
    pub fn request(&self, dialect: ChatDialect) -> Result<Vec<u8>, ProviderError> {
        #[derive(serde::Serialize)]
        struct Body<'a> {
            model: &'a str,
            stream: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            system: Option<Value>,
            messages: Vec<&'a Value>,
            #[serde(skip_serializing_if = "Vec::is_empty")]
            tools: Vec<Value>,
            #[serde(skip_serializing_if = "Option::is_none")]
            stream_options: Option<Value>,
            #[serde(flatten)]
            limit: OutputLimit,
        }

        if !matches!(self.waiting, Waiting::Reply) {
            return Err(ProviderError::InvalidRequest);
        }
        let instructions = self.setup.instructions.as_str();
        let as_message = json!({"role":"system","content":instructions});
        let marked = self.messages.last().map(marked);
        let (system, first, last) = match self.protocol {
            Protocol::ChatCompletions => (None, Some(&as_message), self.messages.last()),
            Protocol::AnthropicMessages => {
                let end = json!([{"type":"text","text":instructions,"cache_control":cached()}]);
                (Some(end), None, marked.as_ref())
            }
        };
        let earlier = self.messages.len().saturating_sub(1);
        let counts = self.protocol == Protocol::ChatCompletions && dialect == ChatDialect::OpenAi;
        let body = serde_json::to_vec(&Body {
            model: &self.setup.model,
            stream: true,
            system,
            messages: first
                .into_iter()
                .chain(self.messages.iter().take(earlier))
                .chain(last)
                .collect(),
            tools: self
                .setup
                .tools
                .iter()
                .map(|tool| tool.encode(self.protocol))
                .collect(),
            stream_options: counts.then(|| json!({"include_usage":true})),
            limit: OutputLimit::new(self.protocol, dialect, self.setup.output_tokens),
        })
        .map_err(|_| ProviderError::InvalidRequest)?;
        if body.len() > MAX_REQUEST_BYTES {
            return Err(ProviderError::TooLarge);
        }
        Ok(body)
    }

    /// Reads the provider's whole reply to [`Self::request`] and adds it to the
    /// history. An [`super::events::EventReader`] makes one out of a stream.
    /// A refused reply adds nothing, so the same request can be sent again.
    ///
    /// # Errors
    ///
    /// Classifies HTTP refusals before parsing. Refuses unfinished, malformed or
    /// oversized replies and calls to a tool outside the list.
    pub fn receive(&mut self, status: u16, body: &[u8]) -> Result<Step, ProviderError> {
        if !matches!(self.waiting, Waiting::Reply) {
            return Err(ProviderError::InvalidRequest);
        }
        check_status(status)?;
        if body.len() > MAX_REPLY_BYTES {
            return Err(ProviderError::TooLarge);
        }
        let Reply {
            message,
            text,
            calls,
            usage,
        } = response::turn(self.protocol, body)?;
        self.check_calls(&calls)?;
        let step = if calls.is_empty() {
            if text.trim().is_empty() {
                return Err(ProviderError::InvalidReply);
            }
            self.waiting = Waiting::Question;
            Step::Answer { text, usage }
        } else {
            self.waiting = Waiting::Results(calls.iter().map(|call| call.id.clone()).collect());
            Step::Calls { text, calls, usage }
        };
        self.messages.push(message);
        Ok(step)
    }

    fn check_calls(&self, calls: &[ToolCall]) -> Result<(), ProviderError> {
        if calls.len() > MAX_CALLS {
            return Err(ProviderError::TooLarge);
        }
        let mut seen = BTreeSet::new();
        for call in calls {
            if call.id.is_empty() || call.id.len() > MAX_CALL_ID || !seen.insert(&call.id) {
                return Err(ProviderError::InvalidReply);
            }
            if !self.setup.tools.iter().any(|t| t.name() == call.name) {
                return Err(ProviderError::UnknownTool);
            }
        }
        Ok(())
    }

    /// Returns the results of every waiting call, in any order.
    ///
    /// # Errors
    ///
    /// Refuses a missing, repeated or unasked result, and a blank or long one.
    pub fn answer_calls(&mut self, mut outputs: Vec<ToolOutput>) -> Result<(), ProviderError> {
        let Waiting::Results(ids) = &self.waiting else {
            return Err(ProviderError::InvalidRequest);
        };
        if outputs.len() != ids.len() || outputs.iter().any(|o| !within(&o.content, MAX_TEXT)) {
            return Err(ProviderError::InvalidRequest);
        }
        outputs.sort_by_key(|output| ids.iter().position(|id| *id == output.call));
        if outputs
            .iter()
            .zip(ids)
            .any(|(output, id)| output.call != *id)
        {
            return Err(ProviderError::InvalidRequest);
        }
        self.messages
            .extend(encode_outputs(self.protocol, &outputs));
        self.waiting = Waiting::Reply;
        Ok(())
    }

    /// Drops the open turn, from its question on. Without an open turn, does nothing.
    pub fn discard_turn(&mut self) {
        if matches!(self.waiting, Waiting::Question) {
            return;
        }
        if let Some(start) = self.turns.pop() {
            self.messages.truncate(start);
        }
        self.waiting = Waiting::Question;
    }

    /// Forgets all but the last `count` turns.
    ///
    /// Messages binds its reasoning blocks to everything before them and refuses
    /// them once the start is cut, so they leave the turns that remain. Chat
    /// Completions keeps the reasoning, which `DeepSeek` requires back.
    ///
    /// # Errors
    ///
    /// Refuses while a turn is open, when its reasoning is still in use.
    pub fn keep_last(&mut self, count: usize) -> Result<(), ProviderError> {
        if !matches!(self.waiting, Waiting::Question) {
            return Err(ProviderError::InvalidRequest);
        }
        let forgotten = self.turns.len().saturating_sub(count);
        if forgotten == 0 {
            return Ok(());
        }
        let cut = self
            .turns
            .get(forgotten)
            .copied()
            .unwrap_or(self.messages.len());
        self.messages.drain(..cut);
        self.turns.drain(..forgotten);
        for start in &mut self.turns {
            *start -= cut;
        }
        if self.protocol == Protocol::AnthropicMessages {
            for message in &mut self.messages {
                if let Some(Value::Array(blocks)) = message.get_mut("content") {
                    blocks.retain(|block| {
                        !block
                            .get("type")
                            .and_then(Value::as_str)
                            .is_some_and(response::is_reasoning)
                    });
                }
            }
        }
        Ok(())
    }
}

/// The mark of a point up to which the provider may keep what it read, for some minutes.
fn cached() -> Value {
    json!({"type":"ephemeral"})
}

/// A message of Messages with that mark on its last block. The one in the history stays
/// without it, since the point moves with each request.
fn marked(message: &Value) -> Value {
    let mut message = message.clone();
    let blocks = message.get_mut("content").and_then(Value::as_array_mut);
    if let Some(Value::Object(last)) = blocks.and_then(|blocks| blocks.last_mut()) {
        last.insert("cache_control".to_owned(), cached());
    }
    message
}

fn within(text: &str, limit: usize) -> bool {
    text.len() <= limit && !text.trim().is_empty()
}
