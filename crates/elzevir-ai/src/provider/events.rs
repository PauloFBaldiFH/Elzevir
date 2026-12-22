// SPDX-License-Identifier: GPL-3.0-or-later
//! Server-sent events of a dialogue's reply, put back together into the whole
//! reply. The rules about what a reply may contain stay in one place, the
//! dialogue, which reads the result as if it had come whole.

use serde_json::{Map, Value, json};

use super::{Protocol, ProviderError, check_status, dialogue::MAX_REPLY_BYTES};

/// Maximum bytes of one stream on the wire. Every piece carries its own envelope,
/// so a stream is many times longer than the reply it holds.
pub const MAX_STREAM_BYTES: usize = 8 * 1024 * 1024;

/// Reads one stream of events, in whatever pieces the network delivers.
/// It has no Debug, since it holds what the model wrote.
pub struct EventReader {
    assembly: Assembly,
    received: usize,
    line: Vec<u8>,
    data: Vec<u8>,
    // Reassembled bytes so far, checked before they are kept.
    kept: usize,
    finished: bool,
}

enum Assembly {
    Chat(Box<ChatParts>),
    Messages(Box<MessageParts>),
}

impl EventReader {
    /// A reader for one reply in the given protocol.
    #[must_use]
    pub fn new(protocol: Protocol) -> Self {
        Self {
            assembly: match protocol {
                Protocol::ChatCompletions => Assembly::Chat(Box::default()),
                Protocol::AnthropicMessages => Assembly::Messages(Box::default()),
            },
            received: 0,
            line: Vec::new(),
            data: Vec::new(),
            kept: 0,
            finished: false,
        }
    }

    /// Takes the next bytes and hands each piece of visible text to `on_text`.
    /// Returns whether the provider said that the reply is finished, after which
    /// nothing more needs to be read. The pieces are provisional until the
    /// dialogue accepts the whole reply.
    ///
    /// # Errors
    ///
    /// Refuses malformed events, an error sent by the provider and excess size.
    pub fn push(
        &mut self,
        bytes: &[u8],
        on_text: &mut dyn FnMut(&str),
    ) -> Result<bool, ProviderError> {
        self.received = self.received.saturating_add(bytes.len());
        if self.received > MAX_STREAM_BYTES {
            return Err(ProviderError::TooLarge);
        }
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            if self.finished {
                break;
            }
            if self.line.len() + self.data.len() + piece.len() > MAX_REPLY_BYTES {
                return Err(ProviderError::TooLarge);
            }
            self.line.extend_from_slice(piece);
            if self.line.ends_with(b"\n") {
                let line = std::mem::take(&mut self.line);
                self.end_line(line.trim_ascii_end(), on_text)?;
            }
        }
        Ok(self.finished)
    }

    // Only `data` lines matter: the type of an event is also inside its data.
    fn end_line(
        &mut self,
        line: &[u8],
        on_text: &mut dyn FnMut(&str),
    ) -> Result<(), ProviderError> {
        if let Some(value) = line.strip_prefix(b"data:") {
            if !self.data.is_empty() {
                self.data.push(b'\n');
            }
            self.data.extend_from_slice(value.trim_ascii_start());
            return Ok(());
        }
        if !line.is_empty() || self.data.is_empty() {
            return Ok(());
        }
        let data = std::mem::take(&mut self.data);
        if data == b"[DONE]" && matches!(self.assembly, Assembly::Chat(_)) {
            self.finished = true;
            return Ok(());
        }
        let event: Map<String, Value> =
            serde_json::from_slice(&data).map_err(|_| ProviderError::InvalidReply)?;
        // No event keeps more than it brought, so this bounds the reassembled reply.
        let text = match &mut self.assembly {
            Assembly::Chat(parts) => parts.add(event, &mut self.kept)?,
            Assembly::Messages(parts) => {
                let (text, finished) = parts.add(event, &mut self.kept)?;
                self.finished = finished;
                text
            }
        };
        if self.kept > MAX_REPLY_BYTES {
            return Err(ProviderError::TooLarge);
        }
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            on_text(&text);
        }
        Ok(())
    }

    /// The whole reply, as the provider would have sent it without events.
    ///
    /// # Errors
    ///
    /// Refuses a stream that ended before the reply did.
    pub fn finish(self) -> Result<Vec<u8>, ProviderError> {
        let whole = match self.assembly {
            Assembly::Chat(parts) => parts.whole(),
            Assembly::Messages(parts) if self.finished => parts.whole(),
            Assembly::Messages(_) => Err(ProviderError::Incomplete),
        }?;
        serde_json::to_vec(&whole).map_err(|_| ProviderError::InvalidReply)
    }
}

/// Adds a piece to a text field, creating it when it is missing or null.
fn append(fields: &mut Map<String, Value>, name: &str, piece: &str, kept: &mut usize) {
    *kept += piece.len();
    match fields.get_mut(name) {
        Some(Value::String(text)) => text.push_str(piece),
        _ => {
            fields.insert(name.to_owned(), piece.into());
        }
    }
}

fn text_of(value: Value) -> Result<String, ProviderError> {
    match value {
        Value::String(text) => Ok(text),
        _ => Err(ProviderError::InvalidReply),
    }
}

fn object_of(value: Option<Value>) -> Result<Map<String, Value>, ProviderError> {
    match value {
        Some(Value::Object(fields)) => Ok(fields),
        _ => Err(ProviderError::InvalidReply),
    }
}

fn list_of(value: Value) -> Result<Vec<Value>, ProviderError> {
    match value {
        Value::Array(items) => Ok(items),
        _ => Err(ProviderError::InvalidReply),
    }
}

// Metadata is kept as it came. Its size counts, so it cannot pile up unseen.
fn keep(fields: &mut Map<String, Value>, name: String, value: Value, kept: &mut usize) {
    *kept += name.len() + value.to_string().len();
    fields.insert(name, value);
}

#[derive(Default)]
struct ChatParts {
    message: Map<String, Value>,
    calls: Vec<ChatCallParts>,
    // Reasoning entries with the index that joins their pieces, when there is one.
    reasoning: Vec<(Option<u64>, Map<String, Value>)>,
    finish_reason: Option<String>,
    usage: Option<Value>,
}

#[derive(Default)]
struct ChatCallParts {
    index: Option<u64>,
    fields: Map<String, Value>,
    name: String,
    arguments: String,
}

impl ChatParts {
    fn add(
        &mut self,
        mut chunk: Map<String, Value>,
        kept: &mut usize,
    ) -> Result<Option<String>, ProviderError> {
        if let Some(error) = present(chunk.remove("error")) {
            let status = error.get("code").and_then(Value::as_u64);
            let status = status.and_then(|code| u16::try_from(code).ok());
            let refused = status.and_then(|code| check_status(code).err());
            return Err(refused.unwrap_or(ProviderError::Unavailable));
        }
        if let Some(usage) = present(chunk.remove("usage")) {
            self.usage = Some(usage);
        }
        let mut choices = list_of(chunk.remove("choices").ok_or(ProviderError::InvalidReply)?)?;
        // The chunk with the token counts has no choice.
        let Some(choice) = choices.pop() else {
            return Ok(None);
        };
        let mut choice = object_of(Some(choice))?;
        if !choices.is_empty() || choice.get("index").is_some_and(|index| *index != 0) {
            return Err(ProviderError::InvalidReply);
        }
        if let Some(reason) = present(choice.remove("finish_reason")) {
            self.finish_reason = Some(text_of(reason)?);
        }
        let mut shown = None;
        for (name, value) in object_of(choice.remove("delta"))? {
            if value.is_null() {
                continue;
            }
            match name.as_str() {
                "content" => {
                    let piece = text_of(value)?;
                    append(&mut self.message, "content", &piece, kept);
                    shown = Some(piece);
                }
                "refusal" | "reasoning_content" | "reasoning" => {
                    append(&mut self.message, &name, &text_of(value)?, kept);
                }
                "role" | "function_call" => keep(&mut self.message, name, value, kept),
                "tool_calls" => {
                    for piece in list_of(value)? {
                        self.add_call(object_of(Some(piece))?, kept)?;
                    }
                }
                "reasoning_details" => {
                    for piece in list_of(value)? {
                        self.add_reasoning(object_of(Some(piece))?, kept)?;
                    }
                }
                // Provider metadata, which a request does not define either.
                _ => {}
            }
        }
        Ok(shown)
    }

    fn add_call(
        &mut self,
        mut piece: Map<String, Value>,
        kept: &mut usize,
    ) -> Result<(), ProviderError> {
        let index = piece.remove("index").and_then(|index| index.as_u64());
        // Some compatible servers leave the index out. A new identifier then starts a call.
        let known = if index.is_some() {
            self.calls.iter().position(|call| call.index == index)
        } else {
            let id = piece.get("id").filter(|id| !id.is_null() && **id != "");
            let last = self.calls.len().checked_sub(1);
            last.filter(|at| {
                let fields = self.calls.get(*at).map(|call| &call.fields);
                id.is_none() || fields.and_then(|fields| fields.get("id")) == id
            })
        };
        let at = known.unwrap_or_else(|| {
            self.calls.push(ChatCallParts {
                index,
                ..ChatCallParts::default()
            });
            self.calls.len() - 1
        });
        let call = self.calls.get_mut(at).ok_or(ProviderError::InvalidReply)?;
        if let Some(function) = present(piece.remove("function")) {
            let mut function = object_of(Some(function))?;
            if let Some(name) = present(function.remove("name")) {
                let name = text_of(name)?;
                // The name comes once, or again in every piece.
                if !name.is_empty() {
                    call.name = name;
                    *kept += call.name.len();
                }
            }
            if let Some(arguments) = present(function.remove("arguments")) {
                let arguments = text_of(arguments)?;
                *kept += arguments.len();
                call.arguments.push_str(&arguments);
            }
        }
        for (name, value) in piece {
            if !value.is_null() && value != "" {
                keep(&mut call.fields, name, value, kept);
            }
        }
        Ok(())
    }

    fn add_reasoning(
        &mut self,
        piece: Map<String, Value>,
        kept: &mut usize,
    ) -> Result<(), ProviderError> {
        let index = piece.get("index").and_then(Value::as_u64);
        let known = self
            .reasoning
            .iter_mut()
            .find(|(at, fields)| index.is_some() && *at == index && same_type(fields, &piece));
        let Some((_, fields)) = known else {
            *kept += Value::Object(piece.clone()).to_string().len();
            self.reasoning.push((index, piece));
            return Ok(());
        };
        for (name, value) in piece {
            match (name.as_str(), value) {
                (_, Value::Null) => {}
                ("text" | "summary" | "data", value) => {
                    append(fields, &name, &text_of(value)?, kept);
                }
                (_, value) => keep(fields, name, value, kept),
            }
        }
        Ok(())
    }

    fn whole(self) -> Result<Value, ProviderError> {
        let reason = self.finish_reason.ok_or(ProviderError::Incomplete)?;
        let mut message = self.message;
        message.entry("role").or_insert_with(|| "assistant".into());
        if !self.calls.is_empty() {
            let calls = self.calls.into_iter().map(|call| {
                let mut fields = call.fields;
                let function = json!({"name":call.name,"arguments":call.arguments});
                fields.insert("function".to_owned(), function);
                Value::Object(fields)
            });
            message.insert("tool_calls".to_owned(), calls.collect());
        }
        if !self.reasoning.is_empty() {
            let details = self.reasoning.into_iter().map(|(_, fields)| fields.into());
            message.insert(
                "reasoning_details".to_owned(),
                Value::Array(details.collect()),
            );
        }
        Ok(json!({
            "choices":[{"finish_reason":reason,"message":message}],
            "usage":self.usage,
        }))
    }
}

fn same_type(left: &Map<String, Value>, right: &Map<String, Value>) -> bool {
    left.get("type") == right.get("type")
}

fn present(value: Option<Value>) -> Option<Value> {
    value.filter(|value| !value.is_null())
}

#[derive(Default)]
struct MessageParts {
    message: Option<Map<String, Value>>,
    blocks: Vec<Block>,
}

struct Block {
    fields: Map<String, Value>,
    // Pieces of the JSON text of a tool's input.
    input: String,
}

impl MessageParts {
    /// The visible text the event brought and whether it ended the reply.
    fn add(
        &mut self,
        mut event: Map<String, Value>,
        kept: &mut usize,
    ) -> Result<(Option<String>, bool), ProviderError> {
        let kind = text_of(event.remove("type").ok_or(ProviderError::InvalidReply)?)?;
        let index = event.get("index").and_then(Value::as_u64);
        let index = index.and_then(|index| usize::try_from(index).ok());
        match kind.as_str() {
            "message_start" if self.message.is_none() => {
                let message = object_of(event.remove("message"))?;
                *kept += Value::Object(message.clone()).to_string().len();
                self.message = Some(message);
            }
            "content_block_start" if self.message.is_some() => {
                if index != Some(self.blocks.len()) {
                    return Err(ProviderError::InvalidReply);
                }
                let fields = object_of(event.remove("content_block"))?;
                *kept += Value::Object(fields.clone()).to_string().len();
                let text = match (fields.get("type"), fields.get("text")) {
                    (Some(kind), Some(Value::String(text))) if kind == "text" => Some(text.clone()),
                    _ => None,
                };
                self.blocks.push(Block {
                    fields,
                    input: String::new(),
                });
                return Ok((text, false));
            }
            "content_block_delta" => {
                let block = index.and_then(|index| self.blocks.get_mut(index));
                let block = block.ok_or(ProviderError::InvalidReply)?;
                return Ok((block.add(object_of(event.remove("delta"))?, kept)?, false));
            }
            "message_delta" => {
                let message = self.message.as_mut().ok_or(ProviderError::InvalidReply)?;
                for (name, value) in object_of(event.remove("delta"))? {
                    keep(message, name, value, kept);
                }
                // The counts are cumulative, so the last ones replace the first.
                if let Some(Value::Object(counts)) = event.remove("usage") {
                    let usage = message.entry("usage").or_insert_with(|| json!({}));
                    if let Value::Object(usage) = usage {
                        for (name, value) in counts {
                            keep(usage, name, value, kept);
                        }
                    }
                }
            }
            "message_stop" => return Ok((None, true)),
            "error" => {
                let error = event.get("error").and_then(|error| error.get("type"));
                return Err(match error.and_then(Value::as_str) {
                    Some("overloaded_error" | "api_error") => ProviderError::Unavailable,
                    Some("rate_limit_error") => ProviderError::RateLimited,
                    Some("authentication_error" | "permission_error") => {
                        ProviderError::Unauthorized
                    }
                    _ => ProviderError::InvalidReply,
                });
            }
            "message_start" | "content_block_start" => return Err(ProviderError::InvalidReply),
            // The end of a block says nothing new, and the provider may add events.
            _ => {}
        }
        Ok((None, false))
    }

    fn whole(self) -> Result<Value, ProviderError> {
        let mut message = self.message.ok_or(ProviderError::Incomplete)?;
        let mut content = Vec::with_capacity(self.blocks.len());
        for Block { mut fields, input } in self.blocks {
            if !input.is_empty() {
                // A cut reply can hold half of an input. Its stop reason explains
                // more than broken JSON does, and the dialogue reads it first.
                let input = serde_json::from_str(&input).unwrap_or(Value::Null);
                fields.insert("input".to_owned(), input);
            }
            content.push(Value::Object(fields));
        }
        message.insert("content".to_owned(), Value::Array(content));
        Ok(Value::Object(message))
    }
}

impl Block {
    fn add(
        &mut self,
        mut delta: Map<String, Value>,
        kept: &mut usize,
    ) -> Result<Option<String>, ProviderError> {
        let kind = text_of(delta.remove("type").ok_or(ProviderError::InvalidReply)?)?;
        let (delta_field, block_kind) = match kind.as_str() {
            "text_delta" => ("text", "text"),
            "input_json_delta" => ("partial_json", "tool_use"),
            "thinking_delta" => ("thinking", "thinking"),
            "signature_delta" => ("signature", "thinking"),
            _ => return Err(ProviderError::UnsupportedContent),
        };
        if self.fields.get("type").and_then(Value::as_str) != Some(block_kind) {
            return Err(ProviderError::InvalidReply);
        }
        let piece = delta.remove(delta_field);
        let piece = text_of(piece.ok_or(ProviderError::InvalidReply)?)?;
        match delta_field {
            "partial_json" => {
                *kept += piece.len();
                self.input.push_str(&piece);
                Ok(None)
            }
            "text" => {
                append(&mut self.fields, "text", &piece, kept);
                Ok(Some(piece))
            }
            _ => {
                append(&mut self.fields, delta_field, &piece, kept);
                Ok(None)
            }
        }
    }
}
