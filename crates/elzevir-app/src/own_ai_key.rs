// SPDX-License-Identifier: GPL-3.0-or-later
//! The provider that one person uses with a key of their own
//! (docs/specs/interface/assistant.md, item 2.11). Like the choices of the library, it
//! never holds the key: that stays in a file of the server.

use serde::Serialize;

use crate::ai_center::{
    AiCenterError, AiChange, AiConnection, AiDialect, AiFunction, AiRefusal, AiSettings,
};
use crate::ai_control::{AiControlError, AiListing, AiTest, KeyShown, Waiting};
use crate::staff::{Permission, StaffId};

/// What one person chose. The default is a person without a key.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnAi {
    /// The provider, the model of the conversation and what the test proved of it, under
    /// the rules of the AI Center. No other part of the settings is used.
    pub settings: AiSettings,
    /// Name of the file with the key, drawn for each key saved.
    pub key_file: Option<String>,
}

/// One change a person makes to what is theirs, logged as it is.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnAiChange {
    /// Saves a key, for this provider.
    KeySaved {
        /// The provider and its address.
        connection: AiConnection,
        /// Name of the file, which the log does not keep.
        #[serde(skip)]
        file: String,
        /// Whether this is also the library's first choice: it lets people use keys of
        /// their own, and takes the permission of the AI Center.
        opens: bool,
    },
    /// Chooses the model.
    Model {
        /// Its name.
        model: String,
    },
    /// Keeps what the connection test proved.
    Tested {
        /// The model tested.
        model: String,
        /// Whether it called the test tool.
        tools: bool,
        /// Dialect of the answer.
        dialect: AiDialect,
    },
    /// Forgets the provider and the key.
    KeyRemoved,
}

impl OwnAiChange {
    /// The name of the change in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::KeySaved { .. } => "ai.own_key_saved",
            Self::Model { .. } => "ai.own_model",
            Self::Tested { .. } => "ai.own_tested",
            Self::KeyRemoved => "ai.own_key_removed",
        }
    }
}

impl OwnAiChange {
    /// What the account needs. A key that is one's own can be taken away without the
    /// permission of the assistant.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::KeyRemoved => Permission::StaffInterface,
            _ => Permission::Assistant,
        }
    }
}

/// A change and the revision its author saw.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct OwnAiCommand {
    /// Expected revision.
    pub revision: i64,
    /// What changes.
    pub change: OwnAiChange,
}

impl OwnAi {
    /// The model that answers this person, once the test showed that it can.
    #[must_use]
    pub fn serving(&self) -> Option<&str> {
        let one = self.settings.of(AiFunction::Conversation);
        one.model
            .as_deref()
            .filter(|_| one.proven == Some(true) && self.key_file.is_some())
    }

    /// What is kept after a change, or `None` when nothing is.
    ///
    /// # Errors
    /// As the AI Center: a stale revision, or a provider or model that cannot be one.
    pub fn after(&self, command: &OwnAiCommand) -> Result<Option<Self>, AiRefusal> {
        let apply = |change| {
            self.settings.after(&crate::ai_center::AiCenterCommand {
                revision: command.revision,
                change,
            })
        };
        let (settings, key_file) = match &command.change {
            OwnAiChange::KeySaved {
                connection, file, ..
            } => (
                apply(AiChange::Connect(connection.clone()))?,
                Some(file.clone()),
            ),
            OwnAiChange::Model { model } => {
                let change = AiChange::Models {
                    conversation: Some(model.clone()),
                    photos: None,
                    suggestions: None,
                };
                (apply(change)?, self.key_file.clone())
            }
            OwnAiChange::Tested {
                model,
                tools,
                dialect,
            } => {
                let change = AiChange::Tested {
                    model: model.clone(),
                    tools: *tools,
                    image: false,
                    dialect: *dialect,
                };
                (apply(change)?, self.key_file.clone())
            }
            OwnAiChange::KeyRemoved => {
                apply(AiChange::TurnOff)?;
                return Ok(None);
            }
        };
        Ok(Some(Self { settings, key_file }))
    }
}

/// What everybody saved, read from the database and changed by its writer.
pub trait OwnAiStore: Send + Sync {
    /// What each person has, leaving out accounts that are gone or disabled.
    ///
    /// # Errors
    /// Storage failure.
    fn own_ai(&self) -> Result<Vec<(StaffId, OwnAi)>, AiCenterError>;

    /// Saves one change of what is `actor`'s and returns what is kept after it.
    ///
    /// # Errors
    /// Refuses an account without permission, a stale revision, a broken rule, and
    /// anything but a removal while the library does not let people use their own keys.
    fn change_own_ai(&self, actor: StaffId, command: OwnAiCommand) -> Result<OwnAi, AiCenterError>;
}

/// What the page of a person's own key shows. It cannot carry the key.
#[derive(Clone, Debug, Default)]
pub struct OwnAiView {
    /// What is saved.
    pub own: OwnAi,
    /// The key.
    pub key: KeyShown,
    /// Whether the library lets people use their own keys.
    pub offered: bool,
    /// The list of models, for the address saved.
    pub listing: Option<AiListing>,
    /// The last test, for the address saved.
    pub test: Option<AiTest>,
}

/// The keys of the people in the running server. As in the AI Center, the methods that
/// return at once run on a blocking thread, and each one touches only what is `who`'s.
pub trait OwnAiKeys: Send + Sync {
    /// Everything the page shows.
    ///
    /// # Errors
    /// Storage failure.
    fn own(&self, who: StaffId) -> Result<OwnAiView, AiControlError>;

    /// How many people have a key saved.
    ///
    /// # Errors
    /// Storage failure.
    fn own_keys(&self) -> Result<usize, AiControlError>;

    /// Saves the provider and its key. Without a key typed, the one saved stays, only for
    /// the same address. With `opens`, it also lets people use keys of their own.
    ///
    /// # Errors
    /// Nothing is saved for a refused provider, key, person or revision.
    fn connect_own(
        &self,
        who: StaffId,
        revision: i64,
        connection: AiConnection,
        key: Option<&str>,
        opens: bool,
    ) -> Result<(), AiControlError>;

    /// Chooses the model.
    ///
    /// # Errors
    /// A refused change saves nothing.
    fn choose_own(&self, who: StaffId, revision: i64, model: String) -> Result<(), AiControlError>;

    /// Erases the key and forgets the provider.
    ///
    /// # Errors
    /// A refused person or revision erases nothing.
    fn remove_own(&self, who: StaffId, revision: i64) -> Result<(), AiControlError>;

    /// Asks the provider for its list of models, which [`Self::own`] then shows.
    fn list_own(&self, who: StaffId) -> Waiting<'_, Result<(), AiControlError>>;

    /// Tests the model chosen and keeps what it proved. It sends no data of the library.
    fn test_own(&self, who: StaffId) -> Waiting<'_, Result<(), AiControlError>>;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "fixtures")]
    use super::*;
    use crate::ai_center::AiProtocol;

    fn saved(endpoint: &str, file: &str) -> OwnAiChange {
        OwnAiChange::KeySaved {
            connection: AiConnection {
                provider: "Example".into(),
                protocol: AiProtocol::ChatCompletions,
                endpoint: endpoint.into(),
            },
            file: file.into(),
            opens: false,
        }
    }

    fn next(own: &OwnAi, change: OwnAiChange) -> OwnAi {
        let revision = own.settings.revision;
        own.after(&OwnAiCommand { revision, change })
            .unwrap()
            .unwrap()
    }

    fn tested(tools: bool) -> OwnAiChange {
        OwnAiChange::Tested {
            model: "one".into(),
            tools,
            dialect: AiDialect::Compatible,
        }
    }

    #[test]
    fn a_key_serves_only_after_its_model_called_a_tool() {
        let one = OwnAiChange::Model {
            model: "one".into(),
        };
        let own = next(&OwnAi::default(), saved("https://a.example/v1", "first"));
        assert_eq!(own.serving(), None);
        let own = next(&own, one.clone());
        assert_eq!(own.serving(), None);
        assert_eq!(next(&own, tested(false)).serving(), None);
        let own = next(&own, tested(true));
        assert_eq!(own.serving(), Some("one"));

        // Another key of the same account keeps the model; another address does not.
        let replaced = next(&own, saved("https://a.example/v1", "second"));
        assert_eq!(replaced.serving(), Some("one"));
        assert_eq!(replaced.key_file.as_deref(), Some("second"));
        let moved = next(&own, saved("https://b.example/v1", "third"));
        assert_eq!(
            moved.settings.conversation,
            crate::ai_center::AiUse::default()
        );

        let gone = OwnAiCommand {
            revision: own.settings.revision,
            change: OwnAiChange::KeyRemoved,
        };
        assert_eq!(own.after(&gone), Ok(None));
        let stale = OwnAiCommand {
            revision: 0,
            change: one,
        };
        assert!(matches!(own.after(&stale), Err(AiRefusal::Stale { .. })));
    }

    #[test]
    fn a_model_needs_a_provider_first() {
        let command = OwnAiCommand {
            revision: 0,
            change: OwnAiChange::Model {
                model: "one".into(),
            },
        };
        let refused = OwnAi::default().after(&command);
        assert_eq!(refused, Err(AiRefusal::NoProvider));
    }

    #[test]
    fn the_log_does_not_name_the_file() {
        let text = serde_json::to_string(&saved("https://a.example/v1", "drawn-name")).unwrap();
        assert!(!text.contains("drawn-name"), "{text}");
    }
}
