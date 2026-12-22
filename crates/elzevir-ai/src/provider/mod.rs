// SPDX-License-Identifier: GPL-3.0-or-later
//! Non-streaming bodies for the two supported provider protocols: a single text
//! exchange and a [`dialogue`] with [`tools`].

use serde_json::json;
use thiserror::Error;

pub mod dialogue;
mod response;
pub mod tools;
pub mod transport;

/// Maximum encoded request or response body, independent of catalog proposal limits.
pub const MAX_ENVELOPE_BYTES: usize = 64 * 1024;

/// Wire protocol selected by the institution independently of the model identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Protocol {
    /// Chat Completions with system and user messages.
    ChatCompletions,
    /// Messages API with top-level system instructions.
    AnthropicMessages,
}

/// Counters reported by the provider for this request. No pricing is inferred.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize)]
pub struct Usage {
    /// The provider's input counter, whose cache accounting depends on the protocol.
    pub input_tokens: u64,
    /// The provider's output counter.
    pub output_tokens: u64,
    /// Input tokens written to an Anthropic cache, when reported separately.
    pub cache_creation_input_tokens: Option<u64>,
    /// Input tokens read from an Anthropic cache, when reported separately.
    pub cache_read_input_tokens: Option<u64>,
}

/// Complete provider text. The calling module must validate it for its purpose.
/// This type deliberately omits Debug to keep evidence out of diagnostics.
pub struct TextReply {
    /// Untrusted model output.
    pub text: String,
    /// Usage supplied with the response, if any.
    pub usage: Option<Usage>,
}

/// Protocol failures safe to report without disclosing prompts or credentials.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum ProviderError {
    /// An input is missing or outside its budget.
    #[error("invalid provider request")]
    InvalidRequest,
    /// The encoded body exceeds the protocol limit.
    #[error("provider body exceeds its limit")]
    TooLarge,
    /// Invalid JSON, a missing required field or the wrong response shape.
    #[error("invalid provider reply")]
    InvalidReply,
    /// A refusal or safety filter prevented completion.
    #[error("provider declined the request")]
    Refused,
    /// The provider stopped early or requested an unsupported continuation.
    #[error("incomplete provider reply")]
    Incomplete,
    /// The provider returned an unsupported content type or requested an action.
    #[error("unsupported provider content")]
    UnsupportedContent,
    /// The model asked for a tool outside the dialogue's list.
    #[error("provider asked for an unknown tool")]
    UnknownTool,
    /// The credential or its grant was refused.
    #[error("provider access denied")]
    Unauthorized,
    /// The provider throttled this request.
    #[error("provider rate limit reached")]
    RateLimited,
    /// Server-side failure.
    #[error("provider unavailable")]
    Unavailable,
    /// Other unsuccessful HTTP status. No body or headers are retained.
    #[error("unexpected provider HTTP status {0}")]
    Http(u16),
}

impl Protocol {
    /// Builds a non-streaming request, keeping application instructions separate from user data.
    ///
    /// # Errors
    ///
    /// Refuses blank fields, excessive inputs, and an encoded body above the byte cap.
    pub fn text_request(
        self,
        model: &str,
        instructions: &str,
        evidence: &str,
        output_tokens: u32,
    ) -> Result<Vec<u8>, ProviderError> {
        validate_input(model, instructions, evidence, output_tokens)?;
        let bytes = self.encode_request(
            model,
            instructions,
            serde_json::Value::from(evidence),
            output_tokens,
        )?;
        if bytes.len() > MAX_ENVELOPE_BYTES {
            return Err(ProviderError::TooLarge);
        }
        Ok(bytes)
    }

    // Serialize borrowed message content directly so inline images need no second JSON tree.
    fn encode_request(
        self,
        model: &str,
        instructions: &str,
        content: serde_json::Value,
        output_tokens: u32,
    ) -> Result<Vec<u8>, ProviderError> {
        #[derive(serde::Serialize)]
        struct Message {
            role: &'static str,
            content: serde_json::Value,
        }
        #[derive(serde::Serialize)]
        struct Body<'a> {
            model: &'a str,
            stream: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            system: Option<&'a str>,
            messages: Vec<Message>,
            #[serde(flatten)]
            limit: serde_json::Value,
        }

        let mut messages = Vec::with_capacity(2);
        let (system, limit) = match self {
            Self::ChatCompletions => {
                messages.push(Message {
                    role: "system",
                    content: instructions.into(),
                });
                (None, json!({"max_completion_tokens":output_tokens}))
            }
            Self::AnthropicMessages => (Some(instructions), json!({"max_tokens":output_tokens})),
        };
        messages.push(Message {
            role: "user",
            content,
        });
        serde_json::to_vec(&Body {
            model,
            stream: false,
            system,
            messages,
            limit,
        })
        .map_err(|_| ProviderError::InvalidRequest)
    }

    /// Decodes one complete response body received under the transport's byte limit.
    ///
    /// # Errors
    ///
    /// Classifies HTTP refusals before parsing. Rejects incomplete, tool-bearing,
    /// malformed, oversized or empty replies. Does not retry a billable request.
    pub fn text_reply(self, status: u16, body: &[u8]) -> Result<TextReply, ProviderError> {
        check_status(status)?;
        if body.len() > MAX_ENVELOPE_BYTES {
            return Err(ProviderError::TooLarge);
        }
        let reply = match self {
            Self::ChatCompletions => response::chat(body),
            Self::AnthropicMessages => response::messages(body),
        }?;
        if reply.text.trim().is_empty() {
            return Err(ProviderError::InvalidReply);
        }
        Ok(reply)
    }
}

fn check_status(status: u16) -> Result<(), ProviderError> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(ProviderError::Unauthorized),
        429 => Err(ProviderError::RateLimited),
        500..=599 => Err(ProviderError::Unavailable),
        code => Err(ProviderError::Http(code)),
    }
}

fn validate_input(
    model: &str,
    instructions: &str,
    evidence: &str,
    output_tokens: u32,
) -> Result<(), ProviderError> {
    if !valid_model(model)
        || instructions.len() > 8192
        || evidence.len() > 16384
        || !(1..=4096).contains(&output_tokens)
        || [instructions, evidence].iter().any(|v| v.trim().is_empty())
    {
        return Err(ProviderError::InvalidRequest);
    }
    Ok(())
}

/// Whether a free-text model name meets both protocols' input limits.
#[must_use]
pub fn valid_model(model: &str) -> bool {
    model.len() <= 256 && !model.trim().is_empty() && !model.chars().any(char::is_control)
}
