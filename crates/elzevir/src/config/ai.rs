// SPDX-License-Identifier: GPL-3.0-or-later
//! Opt-in institution provider configuration. No credential is part of the TOML.
use std::{fmt, path::Path, sync::Arc, time::Duration};

use elzevir::{
    ai_center::{AiCenter, Internet},
    ai_key::KeyFile,
    capture_provider::{CaptureProvider, Quota},
};
use elzevir_ai::provider::{
    Protocol,
    transport::{HttpsProvider, TransportError, valid_endpoint},
    valid_model,
};
use elzevir_app::ai_control::AiState;
use elzevir_app::ai_settings::CaptureSettings;
use elzevir_store::ElzevirStore;
use elzevir_web::AppState;
use elzevir_web_templates::CaptureOption;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// Optional provider profile. Credentials are resolved only at the process boundary.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Profile {
    enabled: bool,
    provider: String,
    protocol: String,
    endpoint: String,
    credential: String,
    vision_model: Option<String>,
    text_model: Option<String>,
    timeout_seconds: Option<u64>,
}

impl fmt::Debug for Profile {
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

/// The host policy and its immutable public choices for one server lifetime.
#[derive(Debug)]
pub(crate) struct Section {
    primary: Profile,
    alternatives: Vec<Profile>,
    daily_limit: Option<u32>,
    /// Whether the file has any AI table, which takes the decision from the screen.
    in_file: bool,
}

impl Section {
    pub(super) fn new(
        primary: Option<Profile>,
        alternatives: Vec<Profile>,
        daily_limit: Option<u32>,
    ) -> Result<Self, String> {
        if alternatives.len() > 8 {
            return Err("too many AI profiles".into());
        }
        Ok(Self {
            in_file: primary.is_some() || !alternatives.is_empty(),
            primary: primary.unwrap_or_default(),
            alternatives,
            daily_limit,
        })
    }

    /// Attach only the selected approved reader. Keep the admin page available
    /// even if the provider, credential or selected fingerprint is unavailable.
    pub(crate) fn attach(
        &self,
        state: AppState,
        store: &Arc<ElzevirStore>,
        (folder, zone, instance): (&Path, &TimeZone, &str),
    ) -> AppState {
        let mut state = state
            .with_capture_writer(Arc::clone(store) as _)
            .with_ai_limits(Arc::clone(store) as _);
        let quota = Quota {
            file: self.daily_limit,
            zone: zone.clone(),
        };
        if !self.in_file {
            let center = AiCenter::new(
                folder,
                Arc::clone(store),
                (state.photo_station(), state.assistant_station()),
                quota.clone(),
                Arc::new(Internet),
            );
            if !matches!(center.apply(), Ok(AiState::On | AiState::Off)) {
                crate::logging::emit(instance, crate::logging::Event::CaptureUnavailable);
            }
            state = state.with_ai_center(Arc::new(center));
        }
        let mut options = Vec::new();
        let mut default = None;
        let mut active = None;
        if self.primary.enabled {
            let profiles = std::iter::once(&self.primary).chain(&self.alternatives);
            let mut available = Vec::new();
            for (position, profile) in profiles.clone().enumerate() {
                if !profile.enabled
                    || profile.validate().is_err()
                    || profiles
                        .clone()
                        .filter(|p| p.enabled && p.provider == profile.provider)
                        .count()
                        != 1
                {
                    continue;
                }
                let Some(vision) = &profile.vision_model else {
                    continue;
                };
                let id = profile.fingerprint();
                if position == 0 {
                    default = Some(id.clone());
                }
                options.push(CaptureOption {
                    id: id.clone(),
                    provider: profile.provider.clone(),
                    protocol: profile.protocol.clone(),
                    vision: vision.clone(),
                    text: profile.text_model.clone(),
                    seconds: profile.timeout_seconds.unwrap_or(30),
                });
                available.push((id, profile));
            }
            let warn = || crate::logging::emit(instance, crate::logging::Event::CaptureUnavailable);
            match store.selection() {
                Ok(choice) => {
                    if let Some(id) = choice.effective(default.as_deref()) {
                        if let Some((_, profile)) = available.iter().find(|(key, _)| key == id)
                            && let Ok(Some(provider)) = profile.resolve()
                            && provider
                                .open(&state.photo_station(), Arc::clone(store), quota)
                                .is_ok()
                        {
                            active = Some(id.to_owned());
                        } else {
                            warn();
                        }
                    } else if choice.revision == 0 && self.primary.vision_model.is_some() {
                        warn();
                    }
                }
                Err(_) => warn(),
            }
        }
        state.with_capture_settings_and_limit(
            Arc::clone(store) as _,
            options,
            default,
            active,
            self.daily_limit,
        )
    }
}

impl Profile {
    // Frame each variable-length field independently. A rotated key keeps the same profile.
    fn fingerprint(&self) -> String {
        let mut hash = Sha256::new();
        for value in [
            self.provider.as_str(),
            self.protocol.as_str(),
            self.endpoint.as_str(),
            self.credential.as_str(),
            self.vision_model.as_deref().unwrap_or_default(),
            self.text_model.as_deref().unwrap_or_default(),
        ] {
            hash.update((value.len() as u64).to_be_bytes());
            hash.update(value);
        }
        hash.update(self.timeout_seconds.unwrap_or(30).to_be_bytes());
        format!("{:x}", hash.finalize())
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

fn read(directory: &Path) -> Result<Option<Profile>, Failure> {
    let path = directory.join("elzevir.toml");
    let text = super::read_limited(&path, super::MAX_CONFIG).map_err(|_| Failure::Configuration)?;
    let config = super::parse(text.as_deref().unwrap_or_default(), &path)
        .map_err(|_| Failure::Configuration)?;
    // Alternatives alone also take the decision from the screen, with the default off.
    let alternatives = !config.ai_profiles.is_empty();
    Ok(config.ai.or_else(|| alternatives.then(Profile::default)))
}

/// Return only local readiness. No service probes, DNS lookups or exchanges.
pub(crate) fn report(directory: &Path) -> Value {
    let checked = read(directory).and_then(|section| {
        let Some(section) = section else {
            return Ok(None);
        };
        let client = section.resolve()?;
        Ok(Some((section, client)))
    });
    match checked {
        // With no table in the file, the choice is on the screen and in the database,
        // which this check does not open.
        Ok(None) => match KeyFile::of(directory).read() {
            Ok(None) => json!({"ai":"disabled", "text":false, "vision":false}),
            Ok(Some(_)) => json!({"ai":"set_on_screen", "key":"saved"}),
            Err(error) => json!({"ai":"set_on_screen", "key":error.to_string()}),
        },
        Ok(Some((section, Some(_)))) => json!({
            "ai": "ready", "text": section.text_model.is_some(), "vision": section.vision_model.is_some()
        }),
        Ok(Some((_, None))) => json!({"ai":"disabled", "text":false, "vision":false}),
        Err(error) => json!({"ai":error.to_string(), "text":false, "vision":false}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Profile {
        Profile {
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
            let settings = Profile {
                credential: alias.into(),
                ..profile()
            };
            assert!(matches!(
                settings.client(no_read),
                Err(Failure::Configuration)
            ));
        }
        for settings in [
            Profile {
                vision_model: None,
                text_model: None,
                ..profile()
            },
            Profile {
                provider: " ".into(),
                ..profile()
            },
            Profile {
                protocol: "unknown".into(),
                ..profile()
            },
            Profile {
                text_model: Some("bad\nname".into()),
                ..profile()
            },
            Profile {
                vision_model: Some("x".repeat(257)),
                ..profile()
            },
            Profile {
                timeout_seconds: Some(0),
                ..profile()
            },
            Profile {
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
        let settings = Profile {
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
