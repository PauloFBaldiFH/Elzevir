// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library chose in the AI Center (docs/specs/interface/assistant.md, section 2).
//!
//! The access key is not here: it stays in a file of the server and never reaches the
//! database, the audit log or a diagnosis. A change of the key is recorded without it.

use crate::staff::StaffId;
use serde::Serialize;

/// Longest address of a provider, in bytes.
pub const MAX_ENDPOINT: usize = 2048;
/// Longest name of a provider or a model, in bytes.
pub const MAX_NAME: usize = 256;

/// The three uses of a model, each turned on or off by the library, in the order the
/// screens list them.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AiFunction {
    /// Questions about the catalog and the system.
    Conversation,
    /// Reading photographs of a publication.
    Photos,
    /// Suggesting the missing fields of a photographic reading.
    Suggestions,
}

/// The two protocols that serve every provider.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AiProtocol {
    /// The protocol of `OpenAI` and of the providers compatible with it.
    ChatCompletions,
    /// The protocol of Anthropic.
    AnthropicMessages,
}

impl AiProtocol {
    /// The name used in the configuration and in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chat-completions",
            Self::AnthropicMessages => "anthropic-messages",
        }
    }

    /// The protocol of a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::ChatCompletions, Self::AnthropicMessages]
            .into_iter()
            .find(|protocol| protocol.as_str() == name)
    }
}

/// How a Chat Completions server names the output limit. The connection test finds it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AiDialect {
    /// The names `OpenAI` uses now.
    #[default]
    OpenAi,
    /// The older names most compatible providers document.
    Compatible,
}

impl AiDialect {
    /// The name used in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Compatible => "compatible",
        }
    }

    /// The dialect of a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::OpenAi, Self::Compatible]
            .into_iter()
            .find(|dialect| dialect.as_str() == name)
    }
}

/// Where requests go. The key belongs to exactly this address.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AiConnection {
    /// Name of the provider, shown to people.
    pub provider: String,
    /// Protocol spoken at the address.
    pub protocol: AiProtocol,
    /// Complete HTTPS address of the exchange.
    pub endpoint: String,
}

/// One use: its model, what the connection test proved, and the library's choice.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AiUse {
    /// Free text, as the provider names it.
    pub model: Option<String>,
    /// Whether the test showed that the model can serve this use. `None`: not tested.
    pub proven: Option<bool>,
    /// Whether the library turned the function on.
    pub on: bool,
}

/// Exchanges allowed in one day of the library. `None` is no limit; zero stops them all.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct AiLimits {
    /// Of the whole institution.
    pub institution: Option<u32>,
    /// Of each operator.
    pub operator: Option<u32>,
}

/// Everything the AI Center keeps in the database.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AiSettings {
    /// Increases with every change; a change names the revision the person saw.
    pub revision: i64,
    /// Whether the library turned AI on. It also takes a key and a function.
    pub enabled: bool,
    /// The provider, when one was chosen.
    pub connection: Option<AiConnection>,
    /// Dialect of a Chat Completions server.
    pub dialect: AiDialect,
    /// Conversation about the catalog and the system.
    pub conversation: AiUse,
    /// Reading photographs.
    pub photos: AiUse,
    /// Cataloging suggestions.
    pub suggestions: AiUse,
    /// Daily limits.
    pub limits: AiLimits,
    /// Whether people may use keys of their own (item 2.11).
    pub own_keys: bool,
    /// Whether the assistant may answer about patrons (item 2.12).
    pub patrons: bool,
}

/// One change made by an administrator, logged as it is.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AiChange {
    /// Chooses the provider and its address.
    Connect(AiConnection),
    /// Chooses the model of each use.
    Models {
        /// Of the conversation.
        conversation: Option<String>,
        /// Of the photographs.
        photos: Option<String>,
        /// Of the suggestions.
        suggestions: Option<String>,
    },
    /// Keeps what the connection test proved about one model.
    Tested {
        /// The model tested.
        model: String,
        /// Whether it called the test tool.
        tools: bool,
        /// Whether it read the test image.
        image: bool,
        /// Dialect of the answer.
        dialect: AiDialect,
    },
    /// Turns each function on or off.
    Functions {
        /// Conversation.
        conversation: bool,
        /// Photographs.
        photos: bool,
        /// Suggestions.
        suggestions: bool,
    },
    /// Sets the daily limits.
    Limits(AiLimits),
    /// Turns AI on.
    TurnOn,
    /// Turns AI off, with the keys that people have of their own. Every other choice stays.
    TurnOff,
    /// Lets people use keys of their own, or stops all of them.
    OwnKeys(bool),
    /// Accepts questions about patrons, or stops them.
    Patrons(bool),
    /// A key was saved in the server's file, for the address of the connection.
    KeySaved {
        /// Whether another key was there.
        replaced: bool,
    },
    /// The key was removed from the server's file. AI goes off.
    KeyRemoved,
}

impl AiChange {
    /// The name of the change in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Connect(_) => "ai.connect",
            Self::Models { .. } => "ai.models",
            Self::Tested { .. } => "ai.tested",
            Self::Functions { .. } => "ai.functions",
            Self::Limits(_) => "ai.limits",
            Self::TurnOn => "ai.turn_on",
            Self::TurnOff => "ai.turn_off",
            Self::OwnKeys(_) => "ai.own_keys",
            Self::Patrons(_) => "ai.patrons",
            Self::KeySaved { .. } => "ai.key_saved",
            Self::KeyRemoved => "ai.key_removed",
        }
    }
}

/// A change and the revision its author saw.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AiCenterCommand {
    /// Expected revision.
    pub revision: i64,
    /// What changes.
    pub change: AiChange,
}

/// Why a change was refused. Nothing was saved.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum AiRefusal {
    /// Another change was saved since the page was read.
    #[error("the AI settings changed: revision {current} is in force")]
    Stale {
        /// Revision in force.
        current: i64,
    },
    /// No provider was chosen yet.
    #[error("no provider chosen")]
    NoProvider,
    /// The name of the provider or of a model is empty, too long or has control characters.
    #[error("invalid provider or model name")]
    InvalidName,
    /// The address is not a complete HTTPS address.
    #[error("invalid provider address")]
    InvalidAddress,
    /// The function has no model.
    #[error("{0:?} has no model")]
    NoModel(AiFunction),
    /// The connection test has not shown that the model can do what the function needs.
    #[error("{function:?} needs a test that model {model} did not pass")]
    NotProven {
        /// The function.
        function: AiFunction,
        /// Its model.
        model: String,
    },
    /// Suggestions are asked for inside a photographic reading.
    #[error("suggestions need the photographs function")]
    SuggestionsNeedPhotos,
    /// AI cannot be on with every function off.
    #[error("no function is on")]
    NoFunction,
    /// The library does not let people use keys of their own.
    #[error("people may not use keys of their own")]
    OwnKeysNotOffered,
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= MAX_NAME && !name.chars().any(char::is_control)
}

fn valid_address(address: &str) -> bool {
    address.len() <= MAX_ENDPOINT
        && address
            .strip_prefix("https://")
            .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
        && !address.chars().any(|c| c.is_control() || c.is_whitespace())
}

impl AiUse {
    fn choose(&mut self, model: Option<String>) {
        if self.model != model {
            *self = Self {
                model,
                ..Self::default()
            };
        }
    }

    fn test(&mut self, model: &str, passed: bool) {
        if self.model.as_deref() == Some(model) {
            self.proven = Some(passed);
            // A model that stopped passing cannot keep serving.
            self.on &= passed;
        }
    }
}

impl AiSettings {
    /// The use of one function.
    #[must_use]
    pub const fn of(&self, function: AiFunction) -> &AiUse {
        match function {
            AiFunction::Conversation => &self.conversation,
            AiFunction::Photos => &self.photos,
            AiFunction::Suggestions => &self.suggestions,
        }
    }

    /// The model that serves a function now, when AI and the function are on.
    #[must_use]
    pub fn serving(&self, function: AiFunction) -> Option<&str> {
        let one = self.of(function);
        (self.enabled && one.on)
            .then_some(one.model.as_deref())
            .flatten()
    }

    /// The settings after a change, or why it cannot be made. The only place with the
    /// rules of the AI Center.
    ///
    /// # Errors
    ///
    /// Refuses a stale revision and anything that would leave a function on that cannot
    /// work.
    pub fn after(&self, command: &AiCenterCommand) -> Result<Self, AiRefusal> {
        if command.revision != self.revision {
            return Err(AiRefusal::Stale {
                current: self.revision,
            });
        }
        let mut next = self.clone();
        next.revision += 1;
        match &command.change {
            AiChange::Connect(connection) => next.connect(connection)?,
            AiChange::Models {
                conversation,
                photos,
                suggestions,
            } => {
                next.connected()?;
                for (one, model) in [
                    (&mut next.conversation, conversation),
                    (&mut next.photos, photos),
                    (&mut next.suggestions, suggestions),
                ] {
                    if model.as_deref().is_some_and(|name| !valid_name(name)) {
                        return Err(AiRefusal::InvalidName);
                    }
                    one.choose(model.clone());
                }
            }
            AiChange::Tested {
                model,
                tools,
                image,
                dialect,
            } => {
                next.connected()?;
                next.dialect = *dialect;
                next.conversation.test(model, *tools);
                next.photos.test(model, *image);
            }
            AiChange::Functions {
                conversation,
                photos,
                suggestions,
            } => {
                next.conversation.on = *conversation;
                next.photos.on = *photos;
                next.suggestions.on = *suggestions;
                next.functions_can_work()?;
            }
            AiChange::Limits(limits) => next.limits = *limits,
            AiChange::TurnOn => {
                next.connected()?;
                if !next.any_function() {
                    return Err(AiRefusal::NoFunction);
                }
                next.enabled = true;
            }
            AiChange::TurnOff => {
                next.enabled = false;
                next.own_keys = false;
            }
            // Only the key of the library is gone.
            AiChange::KeyRemoved => next.enabled = false,
            AiChange::OwnKeys(on) => next.own_keys = *on,
            AiChange::Patrons(on) => next.patrons = *on,
            AiChange::KeySaved { .. } => next.connected()?,
        }
        // Suggestions live inside a photographic reading, so they go off with it.
        next.suggestions.on &= next.photos.on;
        next.enabled &= next.any_function();
        Ok(next)
    }

    fn connect(&mut self, connection: &AiConnection) -> Result<(), AiRefusal> {
        if !valid_name(&connection.provider) {
            return Err(AiRefusal::InvalidName);
        }
        if !valid_address(&connection.endpoint) {
            return Err(AiRefusal::InvalidAddress);
        }
        let same = self.connection.as_ref().is_some_and(|now| {
            (now.protocol, &now.endpoint) == (connection.protocol, &connection.endpoint)
        });
        if !same {
            self.dialect = AiDialect::default();
            // The library accepted to send numbers about patrons to another company.
            self.patrons = false;
            for one in [
                &mut self.conversation,
                &mut self.photos,
                &mut self.suggestions,
            ] {
                *one = AiUse::default();
            }
        }
        self.connection = Some(connection.clone());
        Ok(())
    }

    fn connected(&self) -> Result<(), AiRefusal> {
        self.connection
            .is_some()
            .then_some(())
            .ok_or(AiRefusal::NoProvider)
    }

    fn any_function(&self) -> bool {
        self.conversation.on || self.photos.on || self.suggestions.on
    }

    fn functions_can_work(&self) -> Result<(), AiRefusal> {
        if self.suggestions.on && !self.photos.on {
            return Err(AiRefusal::SuggestionsNeedPhotos);
        }
        for (function, needs_proof) in [
            (AiFunction::Conversation, true),
            (AiFunction::Photos, true),
            // A plain question is all it takes, and every model answers one.
            (AiFunction::Suggestions, false),
        ] {
            let one = self.of(function);
            if !one.on {
                continue;
            }
            let model = one.model.clone().ok_or(AiRefusal::NoModel(function))?;
            if needs_proof && one.proven != Some(true) {
                return Err(AiRefusal::NotProven { function, model });
            }
        }
        Ok(())
    }
}

/// Failures of the store of the AI Center.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum AiCenterError {
    /// The account may not change the AI Center.
    #[error("administration required")]
    Denied,
    /// The change breaks a rule.
    #[error(transparent)]
    Refused(#[from] AiRefusal),
    /// The settings could not be read or saved.
    #[error("AI settings unavailable")]
    Unavailable,
}

/// The settings of one institution, read from its database and changed by its writer.
pub trait AiCenterStore: Send + Sync {
    /// The settings in force.
    ///
    /// # Errors
    /// Storage failure. Never replaced by the default.
    fn ai_settings(&self) -> Result<AiSettings, AiCenterError>;

    /// Saves one change and returns the settings after it.
    ///
    /// # Errors
    /// Refuses an account without permission, a stale revision and a broken rule.
    fn change_ai(
        &self,
        actor: StaffId,
        command: AiCenterCommand,
    ) -> Result<AiSettings, AiCenterError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(settings: &AiSettings, change: AiChange) -> Result<AiSettings, AiRefusal> {
        settings.after(&AiCenterCommand {
            revision: settings.revision,
            change,
        })
    }

    fn connection(endpoint: &str) -> AiConnection {
        AiConnection {
            provider: "Example".into(),
            protocol: AiProtocol::ChatCompletions,
            endpoint: endpoint.into(),
        }
    }

    fn functions(conversation: bool, photos: bool, suggestions: bool) -> AiChange {
        AiChange::Functions {
            conversation,
            photos,
            suggestions,
        }
    }

    fn tested(tools: bool, image: bool) -> AiChange {
        AiChange::Tested {
            model: "one".into(),
            tools,
            image,
            dialect: AiDialect::Compatible,
        }
    }

    /// Connected, with the model `one` in the three uses, tested and turned on.
    fn running() -> AiSettings {
        let one = || Some("one".to_owned());
        [
            AiChange::Connect(connection("https://api.example.org/v1/chat/completions")),
            AiChange::Models {
                conversation: one(),
                photos: one(),
                suggestions: one(),
            },
            tested(true, true),
            functions(true, true, true),
            AiChange::TurnOn,
        ]
        .into_iter()
        .fold(AiSettings::default(), |settings, next| {
            change(&settings, next).unwrap()
        })
    }

    #[test]
    fn from_nothing_to_on_each_step_opens_the_next() {
        let nothing = AiSettings::default();
        assert_eq!(
            change(&nothing, AiChange::TurnOn),
            Err(AiRefusal::NoProvider)
        );
        let connected = change(
            &nothing,
            AiChange::Connect(connection("https://api.example.org/v1/chat/completions")),
        )
        .unwrap();
        assert_eq!(
            change(&connected, AiChange::TurnOn),
            Err(AiRefusal::NoFunction)
        );
        assert_eq!(
            change(&connected, functions(true, false, false)),
            Err(AiRefusal::NoModel(AiFunction::Conversation))
        );
        let on = running();
        assert_eq!(on.revision, 5);
        assert_eq!(on.dialect, AiDialect::Compatible);
        assert_eq!(on.serving(AiFunction::Conversation), Some("one"));
        assert_eq!(on.serving(AiFunction::Suggestions), Some("one"));
    }

    #[test]
    fn a_function_needs_the_proof_of_its_own_model() {
        let mut settings = running();
        settings = change(&settings, functions(false, false, false)).unwrap();
        assert!(!settings.enabled, "AI cannot stay on with nothing to do");
        settings = change(&settings, tested(true, false)).unwrap();
        assert_eq!(
            change(&settings, functions(true, true, false)),
            Err(AiRefusal::NotProven {
                function: AiFunction::Photos,
                model: "one".into()
            })
        );
        assert!(change(&settings, functions(true, false, false)).is_ok());
        assert_eq!(
            change(&settings, functions(true, false, true)),
            Err(AiRefusal::SuggestionsNeedPhotos)
        );
    }

    #[test]
    fn a_failed_test_turns_off_what_depended_on_it() {
        let after = change(&running(), tested(true, false)).unwrap();
        assert!(after.enabled && after.conversation.on);
        assert!(!after.photos.on && !after.suggestions.on);
        // A test of another model says nothing about this one.
        let other = AiChange::Tested {
            model: "two".into(),
            tools: false,
            image: false,
            dialect: AiDialect::Compatible,
        };
        assert!(change(&running(), other).unwrap().photos.on);
    }

    #[test]
    fn a_new_model_or_address_loses_the_old_proof() {
        let models = AiChange::Models {
            conversation: Some("two".into()),
            photos: Some("one".into()),
            suggestions: None,
        };
        let after = change(&running(), models).unwrap();
        assert_eq!(after.conversation.proven, None);
        assert!(!after.conversation.on && after.photos.on && !after.suggestions.on);

        let mut renamed = running().connection.unwrap();
        renamed.provider = "Another name".into();
        assert!(
            change(&running(), AiChange::Connect(renamed))
                .unwrap()
                .enabled
        );
        let moved = AiChange::Connect(connection("https://other.example.org/v1"));
        let after = change(&running(), moved).unwrap();
        assert!(!after.enabled);
        assert_eq!(after.photos, AiUse::default());
        assert_eq!(after.dialect, AiDialect::OpenAi);
    }

    #[test]
    fn off_and_a_removed_key_keep_the_other_choices() {
        for last in [AiChange::TurnOff, AiChange::KeyRemoved] {
            let off = change(&running(), last).unwrap();
            assert_eq!(off.serving(AiFunction::Photos), None);
            assert!(off.photos.on);
            assert!(change(&off, AiChange::TurnOn).unwrap().enabled);
        }
    }

    #[test]
    fn stale_or_malformed_changes_save_nothing() {
        let settings = running();
        assert_eq!(
            settings.after(&AiCenterCommand {
                revision: 4,
                change: AiChange::TurnOff
            }),
            Err(AiRefusal::Stale { current: 5 })
        );
        for address in [
            "",
            "http://api.example.org",
            "https://",
            "https:///v1",
            "https://api.example.org/v 1",
        ] {
            assert_eq!(
                change(&settings, AiChange::Connect(connection(address))),
                Err(AiRefusal::InvalidAddress),
                "{address}"
            );
        }
        for name in [" ", "a\nb", &"x".repeat(MAX_NAME + 1)] {
            let models = AiChange::Models {
                conversation: Some(name.to_owned()),
                photos: None,
                suggestions: None,
            };
            assert_eq!(change(&settings, models), Err(AiRefusal::InvalidName));
        }
    }
}
