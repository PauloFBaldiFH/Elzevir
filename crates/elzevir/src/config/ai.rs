// SPDX-License-Identifier: GPL-3.0-or-later
//! Opt-in institution provider configuration. No credential is part of the TOML.
use std::{fmt, path::Path, sync::Arc, time::Duration};

use elzevir::capture_provider::CaptureProvider;
use elzevir_ai::provider::{
    Protocol,
    transport::{HttpsProvider, TransportError, valid_endpoint},
    valid_model,
};
use elzevir_store::ElzevirStore;
use elzevir_web::AppState;
use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

/// Optional provider profile. Credentials are resolved only at the process boundary.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Section {
    enabled: bool,
    provider: String,
    protocol: String,
    endpoint: String,
    credential: String,
    vision_model: Option<String>,
    text_model: Option<String>,
    timeout_seconds: Option<u64>,
}

impl fmt::Debug for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AI settings (redacted)")
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
enum Failure {
    #[error("invalid_configuration")]
    Configuration,
    #[error("destination_unapproved")]
    Destination,
    #[error("credential_unavailable")]
    Credential,
    #[error("trust_unavailable")]
    Trust,
}

fn valid_alias(alias: &str) -> bool {
    alias.len() <= 48
        && alias.starts_with(|c: char| c.is_ascii_uppercase())
        && alias
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

fn valid_destination(endpoint: &str) -> bool {
    endpoint.len() <= 2048
        && endpoint.starts_with("https://")
        && !endpoint.starts_with("https:///")
        && !endpoint.contains(['\\', '@'])
        && !endpoint
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
        && valid_endpoint(endpoint)
}

impl Section {
    /// Install optional staff readers before building the institution router.
    /// A local setup failure must leave ordinary cataloging available.
    pub(crate) fn attach(
        &self,
        state: AppState,
        store: &Arc<ElzevirStore>,
        instance: &str,
    ) -> AppState {
        if !self.enabled || self.vision_model.is_none() {
            return state;
        }
        if let Ok(Some(provider)) = self.resolve()
            && let Ok(configured) = provider.attach(state.clone(), Arc::clone(store))
        {
            return configured;
        }
        // No provider details, environment names or storage errors in service logs.
        crate::logging::emit(instance, crate::logging::Event::CaptureUnavailable);
        state
    }

    fn resolve(&self) -> Result<Option<CaptureProvider>, Failure> {
        // Missing and non-Unicode credentials are equally unusable.
        self.client(|name| std::env::var(name).ok())
    }

    fn validate(&self) -> Result<Protocol, Failure> {
        if !valid_model(&self.provider)
            || !valid_destination(&self.endpoint)
            || !valid_alias(&self.credential)
            || (self.text_model.is_none() && self.vision_model.is_none())
            || self
                .text_model
                .iter()
                .chain(&self.vision_model)
                .any(|model| !valid_model(model))
            || self
                .timeout_seconds
                .is_some_and(|seconds| !(1..=120).contains(&seconds))
        {
            return Err(Failure::Configuration);
        }
        match self.protocol.as_str() {
            "chat-completions" => Ok(Protocol::ChatCompletions),
            "anthropic-messages" => Ok(Protocol::AnthropicMessages),
            _ => Err(Failure::Configuration),
        }
    }

    fn client(
        &self,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<CaptureProvider>, Failure> {
        if !self.enabled {
            return Ok(None);
        }
        let protocol = self.validate()?;
        // A restored institution file alone must never redirect a host credential.
        let prefix = format!("ELZEVIR_AI_{}", self.credential);
        if env(&format!("{prefix}_ENDPOINT")).as_ref() != Some(&self.endpoint) {
            return Err(Failure::Destination);
        }
        let key = Zeroizing::new(env(&format!("{prefix}_KEY")).ok_or(Failure::Credential)?);
        let timeout = Duration::from_secs(self.timeout_seconds.unwrap_or(30));
        let client = HttpsProvider::new(protocol, &self.endpoint, &key, timeout).map_err(
            |err| match err {
                TransportError::Trust => Failure::Trust,
                _ => Failure::Credential,
            },
        )?;
        CaptureProvider::new(
            client,
            &self.provider,
            self.vision_model.as_deref(),
            self.text_model.as_deref(),
        )
        .map(Some)
        .map_err(|_| Failure::Configuration)
    }
}

fn read(directory: &Path) -> Result<Section, Failure> {
    let path = directory.join("elzevir.toml");
    let text = super::read_limited(&path, super::MAX_CONFIG).map_err(|_| Failure::Configuration)?;
    let config = super::parse(text.as_deref().unwrap_or_default(), &path)
        .map_err(|_| Failure::Configuration)?;
    Ok(config.ai.unwrap_or_default())
}

/// Return only local readiness. No service probes, DNS lookups or exchanges.
pub(crate) fn report(directory: &Path) -> Value {
    let checked = read(directory).and_then(|section| {
        let client = section.resolve()?;
        Ok((section, client))
    });
    match checked {
        Ok((section, Some(_))) => json!({
            "ai": "ready", "text": section.text_model.is_some(), "vision": section.vision_model.is_some()
        }),
        Ok((_, None)) => json!({"ai":"disabled", "text":false, "vision":false}),
        Err(error) => json!({"ai":error.to_string(), "text":false, "vision":false}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Section {
        Section {
            enabled: true,
            provider: "Example".into(),
            protocol: "chat-completions".into(),
            endpoint: "https://gateway.example.org/v1/chat/completions".into(),
            credential: "BRANCH_2".into(),
            vision_model: Some("model/vision".into()),
            text_model: Some("model/text".into()),
            timeout_seconds: None,
        }
    }

    #[test]
    fn disabled_or_invalid_profiles_never_read_the_environment() {
        let no_read = |_: &str| panic!("unexpected environment access");
        let mut settings = profile();
        settings.enabled = false;
        assert!(matches!(settings.client(no_read), Ok(None)));
        settings.enabled = true;
        for endpoint in [
            "http://example.org",
            "https:///api.example.org",
            "https://127.0.0.1",
            "https://abc.internal",
            "https://a@api.example.org",
            "https://api.example.org?token=example",
            "https://api.example.org/#part",
            "https://api.exam\nple.org",
        ] {
            settings.endpoint = endpoint.to_owned();
            assert!(matches!(
                settings.client(no_read),
                Err(Failure::Configuration)
            ));
        }
        for alias in ["", "a", "1", "KEY=other", "API-KEY", &"A".repeat(49)] {
            let settings = Section {
                credential: alias.into(),
                ..profile()
            };
            assert!(matches!(
                settings.client(no_read),
                Err(Failure::Configuration)
            ));
        }
        for settings in [
            Section {
                vision_model: None,
                text_model: None,
                ..profile()
            },
            Section {
                provider: " ".into(),
                ..profile()
            },
            Section {
                protocol: "unknown".into(),
                ..profile()
            },
            Section {
                text_model: Some("bad\nname".into()),
                ..profile()
            },
            Section {
                vision_model: Some("x".repeat(257)),
                ..profile()
            },
            Section {
                timeout_seconds: Some(0),
                ..profile()
            },
            Section {
                timeout_seconds: Some(121),
                ..profile()
            },
        ] {
            assert!(matches!(
                settings.client(no_read),
                Err(Failure::Configuration)
            ));
        }
    }

    #[test]
    fn a_different_host_pin_prevents_even_reading_the_key() {
        let settings = Section {
            text_model: Some("x".repeat(256)),
            timeout_seconds: Some(120),
            ..profile()
        };
        let result = settings.client(|name| {
            assert_eq!(name, "ELZEVIR_AI_BRANCH_2_ENDPOINT");
            Some("https://gateway.example.org/v1/different".into())
        });
        assert!(matches!(result, Err(Failure::Destination)));
        assert_eq!(format!("{settings:?}"), "AI settings (redacted)");
    }
}
