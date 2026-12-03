// SPDX-License-Identifier: GPL-3.0-or-later
//! Response projections. Ignore provider metadata while checking fields that govern completion.

use serde::{Deserialize, de::IgnoredAny};

use super::{ProviderError, TextReply, Usage};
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
        usage: usage.map(|Object(u)| Usage {
            input_tokens: u.prompt_tokens,
            output_tokens: u.completion_tokens,
            cache_creation_input_tokens: None,
            cache_read_input_tokens: None,
        }),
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
