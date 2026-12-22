// SPDX-License-Identifier: GPL-3.0-or-later
//! Providers the AI Center offers by name, so a person types only the key
//! (docs/specs/interface/assistant.md, item 2.2). A provider enters the list only with an
//! address read in its own documentation.

use crate::ai_center::{AiConnection, AiProtocol};

/// One provider.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AiPreset {
    /// Stable name, sent by the form.
    pub id: &'static str,
    /// The provider's own name.
    pub name: &'static str,
    /// How its addresses are spoken to.
    pub protocol: AiProtocol,
    /// The complete address.
    pub endpoint: &'static str,
    /// Where a person gets a key.
    pub keys: &'static str,
}

const CHAT: AiProtocol = AiProtocol::ChatCompletions;

/// Addresses and key pages checked in each provider's documentation on 2026-12-22.
pub const PRESETS: [AiPreset; 7] = [
    AiPreset {
        id: "anthropic",
        name: "Anthropic",
        protocol: AiProtocol::AnthropicMessages,
        endpoint: "https://api.anthropic.com/v1/messages",
        keys: "https://platform.claude.com/keys/api-keys",
    },
    AiPreset {
        id: "openai",
        name: "OpenAI",
        protocol: CHAT,
        endpoint: "https://api.openai.com/v1/chat/completions",
        keys: "https://platform.openai.com/api-keys",
    },
    AiPreset {
        id: "gemini",
        name: "Google Gemini",
        protocol: CHAT,
        endpoint: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        keys: "https://aistudio.google.com/apikey",
    },
    AiPreset {
        id: "mistral",
        name: "Mistral",
        protocol: CHAT,
        endpoint: "https://api.mistral.ai/v1/chat/completions",
        keys: "https://console.mistral.ai/api-keys",
    },
    AiPreset {
        id: "deepseek",
        name: "DeepSeek",
        protocol: CHAT,
        endpoint: "https://api.deepseek.com/chat/completions",
        keys: "https://platform.deepseek.com/api_keys",
    },
    AiPreset {
        id: "groq",
        name: "Groq",
        protocol: CHAT,
        endpoint: "https://api.groq.com/openai/v1/chat/completions",
        keys: "https://console.groq.com/keys",
    },
    AiPreset {
        id: "openrouter",
        name: "OpenRouter",
        protocol: CHAT,
        endpoint: "https://openrouter.ai/api/v1/chat/completions",
        keys: "https://openrouter.ai/settings/keys",
    },
];

impl AiPreset {
    /// The provider with this stable name.
    #[must_use]
    pub fn named(id: &str) -> Option<&'static Self> {
        PRESETS.iter().find(|preset| preset.id == id)
    }

    /// The preset a saved connection came from.
    #[must_use]
    pub fn of(connection: &AiConnection) -> Option<&'static Self> {
        PRESETS.iter().find(|preset| {
            (preset.protocol, preset.endpoint)
                == (connection.protocol, connection.endpoint.as_str())
        })
    }

    /// The connection it stands for.
    #[must_use]
    pub fn connection(&self) -> AiConnection {
        AiConnection {
            provider: self.name.to_owned(),
            protocol: self.protocol,
            endpoint: self.endpoint.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_center::{AiCenterCommand, AiChange, AiSettings};

    #[test]
    fn every_preset_is_a_connection_the_settings_accept() {
        for preset in PRESETS {
            let connection = preset.connection();
            assert_eq!(AiPreset::of(&connection).unwrap().id, preset.id);
            assert_eq!(AiPreset::named(preset.id).unwrap().name, preset.name);
            assert!(preset.keys.starts_with("https://"));
            let command = AiCenterCommand {
                revision: 0,
                change: AiChange::Connect(connection),
            };
            AiSettings::default().after(&command).unwrap();
        }
    }
}
