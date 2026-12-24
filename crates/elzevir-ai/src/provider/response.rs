// SPDX-License-Identifier: GPL-3.0-or-later
//! Response projections. Ignore provider metadata while checking fields that govern completion.

use serde::{Deserialize, de::IgnoredAny};
use serde_json::{Map, Value, json};

use super::{Protocol, ProviderError, TextReply, Usage, dialogue::Reply, tools::ToolCall};
use crate::wire::object;

#[derive(Deserialize)]
#[serde(transparent, bound(deserialize = "T: Deserialize<'de>"))]
struct Object<T>(#[serde(deserialize_with = "object")] T);

fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, ProviderError> {
    serde_json::from_slice::<Object<T>>(bytes)
        .map(|v| v.0)
        .map_err(|_| ProviderError::InvalidReply)
}

#[derive(Deserialize)]
struct Chat {
    choices: [Object<Choice>; 1],
    usage: Option<Object<ChatUsage>>,
}

#[derive(Deserialize)]
struct Choice {
    finish_reason: String,
    message: Object<Message>,
}

#[derive(Deserialize)]
struct Message {
    role: String,
    content: Option<String>,
    refusal: Option<IgnoredAny>,
    tool_calls: Option<IgnoredAny>,
    function_call: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct ChatUsage {
    prompt_tokens: u64,
    completion_tokens: u64,
    // Not every server has it, and nothing depends on its form.
    prompt_tokens_details: Option<Value>,
}

impl From<Object<ChatUsage>> for Usage {
    fn from(Object(usage): Object<ChatUsage>) -> Self {
        // Here the input includes what came from the cache. In Messages it does not.
        let cached = usage
            .prompt_tokens_details
            .and_then(|details| details.get("cached_tokens")?.as_u64())
            .filter(|&cached| cached <= usage.prompt_tokens);
        Self {
            input_tokens: usage.prompt_tokens - cached.unwrap_or(0),
            output_tokens: usage.completion_tokens,
            cache_creation_input_tokens: None,
            cache_read_input_tokens: cached,
        }
    }
}

pub(super) fn chat(bytes: &[u8]) -> Result<TextReply, ProviderError> {
    let Chat {
        choices: [Object(choice)],
        usage,
    } = decode(bytes)?;
    let message = choice.message.0;
    if message.role != "assistant" {
        return Err(ProviderError::InvalidReply);
    }
    if message.refusal.is_some() || choice.finish_reason == "content_filter" {
        return Err(ProviderError::Refused);
    }
    if message.function_call.is_some()
        || message.tool_calls.is_some()
        || matches!(
            choice.finish_reason.as_str(),
            "tool_calls" | "function_call"
        )
    {
        return Err(ProviderError::UnsupportedContent);
    }
    if choice.finish_reason != "stop" {
        return Err(ProviderError::Incomplete);
    }
    Ok(TextReply {
        text: message.content.ok_or(ProviderError::InvalidReply)?,
        usage: usage.map(Usage::from),
    })
}

#[derive(Deserialize)]
struct Messages {
    #[serde(rename = "type")]
    kind: String,
    role: String,
    stop_reason: Option<String>,
    content: Vec<Object<Block>>,
    usage: Option<Object<Usage>>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

/// Blocks that current models send without being asked. They are never shown.
pub(super) fn is_reasoning(kind: &str) -> bool {
    matches!(kind, "thinking" | "redacted_thinking")
}

pub(super) fn messages(bytes: &[u8]) -> Result<TextReply, ProviderError> {
    let reply: Messages = decode(bytes)?;
    if reply.kind != "message" || reply.role != "assistant" {
        return Err(ProviderError::InvalidReply);
    }
    match reply.stop_reason.as_deref() {
        Some("end_turn") => {}
        Some("refusal") => return Err(ProviderError::Refused),
        Some("tool_use") => return Err(ProviderError::UnsupportedContent),
        _ => return Err(ProviderError::Incomplete),
    }
    let mut text = String::new();
    for Object(block) in reply.content {
        if is_reasoning(&block.kind) {
            continue;
        }
        if block.kind != "text" {
            return Err(ProviderError::UnsupportedContent);
        }
        text.push_str(&block.text.ok_or(ProviderError::InvalidReply)?);
    }
    Ok(TextReply {
        text,
        usage: reply.usage.map(|Object(usage)| usage),
    })
}

/// Longest JSON object accepted as the arguments of one call.
const MAX_ARGUMENTS: usize = 8 * 1024;

/// Reads one reply of a dialogue. The dialogue checks the calls against its list.
pub(super) fn turn(protocol: Protocol, bytes: &[u8]) -> Result<Reply, ProviderError> {
    match protocol {
        Protocol::ChatCompletions => chat_turn(bytes),
        Protocol::AnthropicMessages => messages_turn(bytes),
    }
}

#[derive(Deserialize)]
struct ChatTurn {
    choices: [Object<TurnChoice>; 1],
    usage: Option<Object<ChatUsage>>,
}

#[derive(Deserialize)]
struct TurnChoice {
    finish_reason: String,
    message: Object<TurnMessage>,
}

// The fields kept as values go back to the provider as they came.
#[derive(Deserialize)]
struct TurnMessage {
    role: String,
    content: Option<String>,
    refusal: Option<IgnoredAny>,
    function_call: Option<IgnoredAny>,
    tool_calls: Option<Vec<Value>>,
    reasoning_content: Option<Value>,
    reasoning: Option<Value>,
    reasoning_details: Option<Value>,
}

#[derive(Deserialize)]
struct ChatCall {
    id: String,
    // Some compatible servers leave the type out.
    #[serde(rename = "type")]
    kind: Option<String>,
    function: Option<Object<ChatFunction>>,
}

#[derive(Deserialize)]
struct ChatFunction {
    name: String,
    arguments: String,
}

fn chat_turn(bytes: &[u8]) -> Result<Reply, ProviderError> {
    let ChatTurn {
        choices: [Object(choice)],
        usage,
    } = decode(bytes)?;
    let message = choice.message.0;
    if message.role != "assistant" {
        return Err(ProviderError::InvalidReply);
    }
    if message.refusal.is_some() || choice.finish_reason == "content_filter" {
        return Err(ProviderError::Refused);
    }
    if message.function_call.is_some() || choice.finish_reason == "function_call" {
        return Err(ProviderError::UnsupportedContent);
    }
    let wire_calls = message.tool_calls.unwrap_or_default();
    match choice.finish_reason.as_str() {
        "stop" => {}
        "tool_calls" if !wire_calls.is_empty() => {}
        "tool_calls" => return Err(ProviderError::InvalidReply),
        _ => return Err(ProviderError::Incomplete),
    }
    let calls = wire_calls
        .iter()
        .map(chat_call)
        .collect::<Result<Vec<_>, _>>()?;

    let mut replay = json!({"role":"assistant","content":message.content});
    if let Value::Object(fields) = &mut replay {
        let calls = (!wire_calls.is_empty()).then_some(Value::Array(wire_calls));
        for (name, value) in [
            ("tool_calls", calls),
            ("reasoning_content", message.reasoning_content),
            ("reasoning", message.reasoning),
            ("reasoning_details", message.reasoning_details),
        ] {
            if let Some(value) = value {
                fields.insert(name.to_owned(), value);
            }
        }
    }
    Ok(Reply {
        message: replay,
        text: message.content.unwrap_or_default(),
        calls,
        usage: usage.map(Usage::from),
    })
}

fn chat_call(wire: &Value) -> Result<ToolCall, ProviderError> {
    let Object(call) =
        Object::<ChatCall>::deserialize(wire).map_err(|_| ProviderError::InvalidReply)?;
    if call.kind.is_some_and(|kind| kind != "function") {
        return Err(ProviderError::UnsupportedContent);
    }
    let Object(function) = call.function.ok_or(ProviderError::InvalidReply)?;
    if function.arguments.len() > MAX_ARGUMENTS {
        return Err(ProviderError::TooLarge);
    }
    // An empty string is how some compatible servers write "no arguments".
    let arguments = if function.arguments.is_empty() {
        Map::new()
    } else {
        serde_json::from_str(&function.arguments).map_err(|_| ProviderError::InvalidReply)?
    };
    Ok(ToolCall {
        id: call.id,
        name: function.name,
        arguments,
    })
}

#[derive(Deserialize)]
struct MessagesTurn {
    #[serde(rename = "type")]
    kind: String,
    role: String,
    stop_reason: Option<String>,
    content: Vec<Value>,
    usage: Option<Object<Usage>>,
}

#[derive(Deserialize)]
struct TurnBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    id: Option<String>,
    name: Option<String>,
    input: Option<Map<String, Value>>,
}

fn messages_turn(bytes: &[u8]) -> Result<Reply, ProviderError> {
    let reply: MessagesTurn = decode(bytes)?;
    if reply.kind != "message" || reply.role != "assistant" {
        return Err(ProviderError::InvalidReply);
    }
    let announced = match reply.stop_reason.as_deref() {
        Some("end_turn") => false,
        Some("tool_use") => true,
        Some("refusal") => return Err(ProviderError::Refused),
        _ => return Err(ProviderError::Incomplete),
    };
    let mut text = String::new();
    let mut calls = Vec::new();
    for wire in &reply.content {
        let Object(block) =
            Object::<TurnBlock>::deserialize(wire).map_err(|_| ProviderError::InvalidReply)?;
        match block.kind.as_str() {
            "text" => text.push_str(&block.text.ok_or(ProviderError::InvalidReply)?),
            "tool_use" => {
                let (Some(id), Some(name), Some(arguments)) = (block.id, block.name, block.input)
                else {
                    return Err(ProviderError::InvalidReply);
                };
                if wire
                    .get("input")
                    .is_some_and(|input| input.to_string().len() > MAX_ARGUMENTS)
                {
                    return Err(ProviderError::TooLarge);
                }
                calls.push(ToolCall {
                    id,
                    name,
                    arguments,
                });
            }
            kind if is_reasoning(kind) => {}
            _ => return Err(ProviderError::UnsupportedContent),
        }
    }
    if announced == calls.is_empty() {
        return Err(ProviderError::InvalidReply);
    }
    Ok(Reply {
        message: json!({"role":"assistant","content":reply.content}),
        text,
        calls,
        usage: reply.usage.map(|Object(usage)| usage),
    })
}
