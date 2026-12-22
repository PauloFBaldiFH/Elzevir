// SPDX-License-Identifier: GPL-3.0-or-later
//! Tools offered to a model, its calls and their results. Nothing here runs a tool.

use serde_json::{Map, Value, json};

use super::{Protocol, ProviderError};

const MAX_NAME: usize = 64;
const MAX_DESCRIPTION: usize = 2 * 1024;
const MAX_SCHEMA: usize = 4 * 1024;

/// A tool the model may ask for. The schema guides the model and proves nothing
/// about the arguments that come back.
#[derive(Clone)]
pub struct Tool {
    name: String,
    description: String,
    schema: Value,
}

impl Tool {
    /// Declares a tool whose arguments are one JSON object.
    ///
    /// # Errors
    ///
    /// Refuses a name outside both protocols' alphabet, a blank or long
    /// description, and a schema that is too large or not an object schema.
    pub fn new(name: &str, description: &str, schema: Value) -> Result<Self, ProviderError> {
        let named = (1..=MAX_NAME).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
        if !named
            || description.trim().is_empty()
            || description.len() > MAX_DESCRIPTION
            || schema.get("type").and_then(Value::as_str) != Some("object")
            || schema.to_string().len() > MAX_SCHEMA
        {
            return Err(ProviderError::InvalidRequest);
        }
        Ok(Self {
            name: name.to_owned(),
            description: description.to_owned(),
            schema,
        })
    }

    /// The name the model uses to ask for this tool.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn encode(&self, protocol: Protocol) -> Value {
        let Self {
            name,
            description,
            schema,
        } = self;
        match protocol {
            Protocol::ChatCompletions => json!({"type":"function","function":{
                "name":name,"description":description,"parameters":schema}}),
            Protocol::AnthropicMessages => {
                json!({"name":name,"description":description,"input_schema":schema})
            }
        }
    }
}

/// The model's request to run one tool of the dialogue's list. The arguments are
/// untrusted: the caller decodes them into the tool's closed type and checks
/// permission. This type has no Debug, since the arguments carry what was asked.
pub struct ToolCall {
    /// The provider's identifier, to be returned with the result.
    pub id: String,
    /// A name from the dialogue's list.
    pub name: String,
    /// The JSON object the model wrote.
    pub arguments: Map<String, Value>,
}

/// What a tool returned, for the model to read. It has no Debug on purpose.
pub struct ToolOutput {
    /// The identifier of the call this answers.
    pub call: String,
    /// The result or the reason of a failure, as text.
    pub content: String,
    /// Whether the tool failed. Only Messages carries this mark on the wire.
    pub failed: bool,
}

/// Messages that return results, one per call and in the given order.
pub(super) fn encode_outputs(protocol: Protocol, outputs: &[ToolOutput]) -> Vec<Value> {
    match protocol {
        Protocol::ChatCompletions => outputs
            .iter()
            .map(|o| json!({"role":"tool","tool_call_id":o.call,"content":o.content}))
            .collect(),
        Protocol::AnthropicMessages => {
            let blocks: Vec<_> = outputs
                .iter()
                .map(|o| {
                    json!({"type":"tool_result","tool_use_id":o.call,
                        "content":o.content,"is_error":o.failed})
                })
                .collect();
            vec![json!({"role":"user","content":blocks})]
        }
    }
}
