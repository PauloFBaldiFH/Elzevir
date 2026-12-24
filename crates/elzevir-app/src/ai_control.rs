// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screens of the AI Center ask of the running server
//! (docs/specs/interface/assistant.md, section 2): see, choose, test and turn on or off.
//! No type here can carry a key back.

use std::{future::Future, pin::Pin};

use jiff::Timestamp;

use crate::ai_center::{AiCenterError, AiChange, AiConnection, AiDialect, AiSettings};
use crate::staff::StaffId;

/// Whether AI answers now, and when it does not, what is missing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AiState {
    /// The library left it off.
    #[default]
    Off,
    /// Turned on, with no key saved.
    NoKey,
    /// Turned on, with a key saved for another address.
    KeyForAnotherAddress,
    /// In service.
    On,
    /// Turned on, and something on the server keeps it from starting.
    Failed,
}

/// What a person may know of the saved key.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum KeyShown {
    /// There is none.
    #[default]
    None,
    /// One is saved.
    Saved {
        /// Its last characters, when it is long enough to show them.
        ending: Option<String>,
        /// When it was saved.
        saved_at: Timestamp,
        /// Whether it is for the address chosen.
        in_use: bool,
    },
    /// The file is there and cannot be used.
    Unusable,
}

/// Where the cause of a failure is, which says what to do about it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AiCause {
    /// The provider refused the key.
    Key,
    /// The provider was not reached, or did not answer in time.
    Network,
    /// The account has no quota left, or asked too much in a short time.
    Limit,
    /// The provider knows no such model or address.
    NotFound,
    /// The provider answered with something else.
    Provider,
    /// This server is not ready to call anyone.
    Server,
}

/// A failure, with the detail for whoever looks after the server. It holds no text that
/// came from the provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AiFailure {
    /// Where the cause is.
    pub cause: AiCause,
    /// Technical detail.
    pub detail: String,
}

/// How one step of the test ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AiCheck {
    /// The model did what was asked.
    Passed,
    /// The model answered without doing it.
    NotShown,
    /// Not tried, because the model did not answer a plain question.
    Skipped,
    /// The exchange failed.
    Failed(AiFailure),
}

/// What the test showed of one model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AiTested {
    /// The model.
    pub model: String,
    /// A plain question.
    pub answer: AiCheck,
    /// A call to a test tool.
    pub tool: AiCheck,
    /// The colors of a synthetic picture.
    pub image: AiCheck,
    /// The dialect of the last answer.
    pub dialect: AiDialect,
}

impl AiTested {
    /// What the test proved, as `(tool, image)`. A step lost to the network, the key or a
    /// limit proves nothing, for or against, and then nothing is kept.
    #[must_use]
    pub fn proof(&self) -> Option<(bool, bool)> {
        self.calls_tools().zip(self.image.sure())
    }

    /// What the test proved of calling a tool, by the same rule.
    #[must_use]
    pub fn calls_tools(&self) -> Option<bool> {
        (self.answer == AiCheck::Passed)
            .then(|| self.tool.sure())
            .flatten()
    }
}

impl AiCheck {
    fn sure(&self) -> Option<bool> {
        match self {
            Self::Passed => Some(true),
            Self::NotShown => Some(false),
            Self::Failed(failure) => {
                matches!(failure.cause, AiCause::Provider | AiCause::NotFound).then_some(false)
            }
            Self::Skipped => None,
        }
    }
}

/// The provider's list of models, a help for typing one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AiListing {
    /// When it was asked for.
    pub at: Timestamp,
    /// The names, or why there are none.
    pub names: Result<Vec<String>, AiFailure>,
}

/// The last connection test since the server started.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AiTest {
    /// When it ended.
    pub at: Timestamp,
    /// One result per model.
    pub models: Vec<AiTested>,
}

/// Everything the screen shows.
#[derive(Clone, Debug, Default)]
pub struct AiView {
    /// The choices saved.
    pub settings: AiSettings,
    /// The key.
    pub key: KeyShown,
    /// Whether AI answers.
    pub state: AiState,
    /// `ai_daily_limit` of `elzevir.toml`, which has precedence.
    pub file_limit: Option<u32>,
    /// The list of models, for the address in the settings.
    pub listing: Option<AiListing>,
    /// The last test, for the address in the settings.
    pub test: Option<AiTest>,
}

/// Why the AI Center did not do what was asked.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum AiControlError {
    /// The settings refused the change or could not be reached.
    #[error(transparent)]
    Settings(#[from] AiCenterError),
    /// The text typed cannot be a key.
    #[error("invalid key")]
    InvalidKey,
    /// The key file cannot be read or written.
    #[error("the key file cannot be used")]
    KeyFile,
    /// There is no key for the address chosen.
    #[error("no key for the provider chosen")]
    NoKey,
    /// A key is changed only together with its file.
    #[error("the key has operations of its own")]
    KeyOperation,
    /// Another test is running.
    #[error("another test is running")]
    Busy,
    /// No model was chosen to test.
    #[error("no model chosen")]
    NoModel,
    /// The change was saved and could not be put in force.
    #[error("AI could not be started")]
    NotStarted,
}

/// An answer that waits for the provider.
pub type Waiting<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The AI Center of the running server. The methods that return at once read files and
/// wait for the writer, so they run on a blocking thread.
pub trait AiControl: crate::own_ai_key::OwnAiKeys {
    /// Everything the screen shows.
    ///
    /// # Errors
    /// Storage failure.
    fn view(&self) -> Result<AiView, AiControlError>;

    /// Saves the provider and, when one was typed, its key. A new address needs a key.
    ///
    /// # Errors
    /// Nothing is saved for a refused provider, key, person or revision.
    fn connect(
        &self,
        actor: StaffId,
        revision: i64,
        connection: AiConnection,
        key: Option<&str>,
    ) -> Result<(), AiControlError>;

    /// Erases the key and turns AI off.
    ///
    /// # Errors
    /// A refused person or revision erases nothing.
    fn remove_key(&self, actor: StaffId, revision: i64) -> Result<(), AiControlError>;

    /// Saves any other change and returns the settings after it.
    ///
    /// # Errors
    /// A refused change saves nothing.
    fn change(
        &self,
        actor: StaffId,
        revision: i64,
        change: AiChange,
    ) -> Result<AiSettings, AiControlError>;

    /// Asks the provider for its list of models, which [`Self::view`] then shows. It is
    /// the first use of a new key, and it costs nothing.
    fn list_models(&self) -> Waiting<'_, Result<(), AiControlError>>;

    /// Tests every model chosen and keeps what each one proved. The provider may bill
    /// for it. It sends no data of the library.
    fn test(&self, actor: StaffId) -> Waiting<'_, Result<(), AiControlError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(cause: AiCause) -> AiCheck {
        AiCheck::Failed(AiFailure {
            cause,
            detail: String::new(),
        })
    }

    #[test]
    fn only_a_certain_answer_is_a_proof() {
        use AiCheck::{NotShown, Passed, Skipped};
        let proof = |answer, tool, image| {
            AiTested {
                model: "one".into(),
                answer,
                tool,
                image,
                dialect: AiDialect::OpenAi,
            }
            .proof()
        };
        assert_eq!(proof(Passed, Passed, Passed), Some((true, true)));
        assert_eq!(proof(Passed, NotShown, Passed), Some((false, true)));
        // A model that reads no image usually makes the provider refuse the request.
        assert_eq!(
            proof(Passed, Passed, failed(AiCause::Provider)),
            Some((true, false))
        );
        for cause in [AiCause::Network, AiCause::Limit, AiCause::Key] {
            assert_eq!(proof(Passed, Passed, failed(cause)), None);
        }
        assert_eq!(proof(NotShown, Skipped, Skipped), None);
        assert_eq!(proof(failed(AiCause::NotFound), Skipped, Skipped), None);
    }
}
