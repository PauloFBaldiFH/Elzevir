// SPDX-License-Identifier: GPL-3.0-or-later
//! The AI Center of a running server (docs/specs/interface/assistant.md, section 2):
//! joins the saved choices with the key file and puts every change in force at once.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use elzevir_ai::provider::{
    ChatDialect, Protocol,
    transport::{HttpsProvider, valid_endpoint},
};
use elzevir_app::{
    ai_center::{
        AiCenterCommand, AiCenterError, AiCenterStore as _, AiChange, AiConnection, AiDialect,
        AiFunction, AiProtocol, AiRefusal, AiSettings,
    },
    ai_control::{
        AiControl, AiControlError, AiListing, AiState, AiTest, AiView, KeyShown, Waiting,
    },
    assistant::host::Destination,
    staff::StaffId,
};
use elzevir_store::ElzevirStore;
use elzevir_web::{AssistantStation, PhotoStation};
use jiff::Timestamp;

use crate::{
    ai_key::{KeyError, KeyFile},
    assistant_host::Host,
    capture_provider::{CaptureProvider, Quota},
};

mod asking;
mod own;
pub(crate) use asking::failure;
pub use asking::{Internet, Provider};

#[cfg(test)]
mod tests;

// A model that reasons takes longer than the 30 seconds a profile of the file starts with.
const DEADLINE: Duration = Duration::from_mins(1);

impl From<KeyError> for AiControlError {
    fn from(error: KeyError) -> Self {
        match error {
            KeyError::Invalid => Self::InvalidKey,
            _ => Self::KeyFile,
        }
    }
}

/// The AI Center of one institution. Clones share everything.
#[derive(Clone)]
pub struct AiCenter(Arc<Parts>);

struct Parts {
    folder: PathBuf,
    key: KeyFile,
    store: Arc<ElzevirStore>,
    station: PhotoStation,
    assistant: AssistantStation,
    quota: Quota,
    provider: Arc<dyn Provider>,
    // The key file and the database change together, one administrator at a time.
    now: Mutex<Now>,
    // One connection test at a time: each one may be billed.
    asking: tokio::sync::Mutex<()>,
}

/// What is known only while the server runs. Lists and tests are of one address.
#[derive(Default)]
struct Now {
    state: AiState,
    address: String,
    listing: Option<AiListing>,
    test: Option<AiTest>,
    own: BTreeMap<StaffId, own::Known>,
}

impl AiCenter {
    /// Joins the parts. Call [`Self::apply`] to put the saved choices in force.
    #[must_use]
    pub fn new(
        folder: &Path,
        store: Arc<ElzevirStore>,
        (station, assistant): (PhotoStation, AssistantStation),
        quota: Quota,
        provider: Arc<dyn Provider>,
    ) -> Self {
        Self(Arc::new(Parts {
            folder: folder.to_owned(),
            key: KeyFile::of(folder),
            store,
            station,
            assistant,
            quota,
            provider,
            now: Mutex::default(),
            asking: tokio::sync::Mutex::default(),
        }))
    }

    /// Puts the saved choices in force. On any failure every function is off.
    ///
    /// # Errors
    /// Says what kept AI from starting.
    pub fn apply(&self) -> Result<AiState, AiControlError> {
        let mut now = self.0.alone();
        // A key of a person that cannot be used does not keep the library's from serving.
        let own = self.0.apply_own();
        let state = self.0.apply(&mut now)?;
        own.map(|()| state)
    }
}

impl Parts {
    fn alone(&self) -> MutexGuard<'_, Now> {
        // What is inside is only shown, so a panic elsewhere leaves nothing half made.
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn apply(&self, now: &mut Now) -> Result<AiState, AiControlError> {
        let result = self.open();
        if !matches!(result, Ok(AiState::On)) {
            self.station.close();
            self.assistant.close();
        }
        now.state = *result.as_ref().unwrap_or(&AiState::Failed);
        result
    }

    fn open(&self) -> Result<AiState, AiControlError> {
        let settings = self.store.ai_settings()?;
        let Some(connection) = settings.connection.as_ref().filter(|_| settings.enabled) else {
            return Ok(AiState::Off);
        };
        let Some(stored) = self.key.read()? else {
            return Ok(AiState::NoKey);
        };
        let Some(key) = stored.for_address(&connection.endpoint) else {
            return Ok(AiState::KeyForAnotherAddress);
        };
        let client = client(connection, settings.dialect, key)?;
        // Opening it again ends the conversations: another provider or model must not
        // receive what this one was told.
        if let Some(model) = settings.serving(AiFunction::Conversation) {
            let host = Host::new(
                (client.clone(), Arc::clone(&self.provider)),
                (
                    Destination {
                        provider: connection.provider.clone(),
                        model: model.to_owned(),
                        own_key: false,
                    },
                    settings.patrons,
                ),
                Arc::clone(&self.store),
                self.quota.clone(),
            )
            .map_err(|_| AiControlError::NotStarted)?;
            self.assistant.open(Arc::new(host));
        } else {
            self.assistant.close();
        }
        if let Some(photos) = settings.serving(AiFunction::Photos) {
            CaptureProvider::new(
                client,
                &connection.provider,
                Some(photos),
                settings.serving(AiFunction::Suggestions),
            )
            .map_err(|_| AiControlError::NotStarted)?
            .open(&self.station, Arc::clone(&self.store), self.quota.clone())
            .map_err(|_| AiControlError::NotStarted)?;
        } else {
            self.station.close();
        }
        Ok(AiState::On)
    }

    /// Saves changes and puts what was saved in force, also when only some of them were.
    fn saving<T>(
        &self,
        now: &mut Now,
        save: impl FnOnce() -> Result<T, AiControlError>,
    ) -> Result<T, AiControlError> {
        let saved = save();
        let applied = self.apply(now);
        let saved = saved?;
        applied.map(|_| saved)
    }

    fn save(
        &self,
        actor: StaffId,
        revision: i64,
        change: AiChange,
    ) -> Result<AiSettings, AiControlError> {
        let command = AiCenterCommand { revision, change };
        Ok(self.store.change_ai(actor, command)?)
    }

    fn has_key_for(&self, address: &str) -> Result<bool, KeyError> {
        Ok(self
            .key
            .read()?
            .is_some_and(|key| key.for_address(address).is_some()))
    }

    fn connect(
        &self,
        actor: StaffId,
        revision: i64,
        connection: AiConnection,
        typed: Option<&str>,
    ) -> Result<(), AiControlError> {
        let mut now = self.alone();
        let address = connection.endpoint.clone();
        if !valid_endpoint(&address) {
            return Err(AiCenterError::Refused(AiRefusal::InvalidAddress).into());
        }
        let staged = typed
            .map(|key| self.key.stage(&address, key, Timestamp::now()))
            .transpose()?;
        if staged.is_none() && !self.has_key_for(&address)? {
            return Err(AiControlError::NoKey);
        }
        let before = self.store.ai_settings()?;
        let same = before.connection.as_ref() == Some(&connection);
        if same && staged.is_none() {
            return Ok(());
        }
        self.saving(&mut now, || {
            let mut revision = revision;
            if !same {
                revision = self
                    .save(actor, revision, AiChange::Connect(connection))?
                    .revision;
            }
            if let Some(staged) = staged {
                // A damaged file is also replaced.
                let replaced = !matches!(self.key.read(), Ok(None));
                // The writer checks the person and the revision before the key takes its
                // place.
                self.save(actor, revision, AiChange::KeySaved { replaced })?;
                staged.publish()?;
            }
            Ok(())
        })?;
        if before.patrons && !same {
            // Another company may have turned the questions about patrons off, for all.
            self.apply_own()?;
        }
        // What another key or another address answered says nothing about this one.
        now.address = address;
        now.listing = None;
        now.test = None;
        Ok(())
    }

    fn remove_key(&self, actor: StaffId, revision: i64) -> Result<(), AiControlError> {
        let mut now = self.alone();
        self.saving(&mut now, || {
            self.save(actor, revision, AiChange::KeyRemoved)
        })?;
        self.key.remove()?;
        now.listing = None;
        now.test = None;
        Ok(())
    }

    fn change(
        &self,
        actor: StaffId,
        revision: i64,
        change: AiChange,
    ) -> Result<AiSettings, AiControlError> {
        let mut now = self.alone();
        match &change {
            AiChange::Connect(_) | AiChange::KeySaved { .. } | AiChange::KeyRemoved => {
                return Err(AiControlError::KeyOperation);
            }
            AiChange::TurnOn => {
                // With no provider the settings give the clearer refusal.
                if let Some(connection) = self.store.ai_settings()?.connection
                    && !self.has_key_for(&connection.endpoint)?
                {
                    return Err(AiControlError::NoKey);
                }
            }
            // The limits are read at each request, so the readers in service can stay.
            AiChange::Limits(_) => return self.save(actor, revision, change),
            AiChange::OwnKeys(_) => {
                let settings = self.save(actor, revision, change)?;
                self.apply_own()?;
                return Ok(settings);
            }
            // Also for the conversations that a key of a person's own answers.
            AiChange::TurnOff | AiChange::Patrons(_) => {
                let settings = self.saving(&mut now, || self.save(actor, revision, change))?;
                self.apply_own()?;
                return Ok(settings);
            }
            _ => {}
        }
        self.saving(&mut now, || self.save(actor, revision, change))
    }

    fn view(&self) -> Result<AiView, AiControlError> {
        let now = self.alone();
        let settings = self.store.ai_settings()?;
        let address = settings.connection.as_ref().map(|c| c.endpoint.as_str());
        let known = address == Some(now.address.as_str());
        Ok(AiView {
            key: shown(&self.key, address),
            state: now.state,
            file_limit: self.quota.file,
            listing: now.listing.clone().filter(|_| known),
            test: now.test.clone().filter(|_| known),
            settings,
        })
    }
}

/// What the owner of a key may know of it, given the address it would go to.
fn shown(file: &KeyFile, address: Option<&str>) -> KeyShown {
    match file.read() {
        Ok(None) => KeyShown::None,
        Ok(Some(key)) => KeyShown::Saved {
            ending: key.ending().map(str::to_owned),
            saved_at: key.saved_at(),
            in_use: address.is_some_and(|address| key.for_address(address).is_some()),
        },
        Err(_) => KeyShown::Unusable,
    }
}

fn client(
    connection: &AiConnection,
    dialect: AiDialect,
    key: &str,
) -> Result<HttpsProvider, AiControlError> {
    let protocol = match connection.protocol {
        AiProtocol::ChatCompletions => Protocol::ChatCompletions,
        AiProtocol::AnthropicMessages => Protocol::AnthropicMessages,
    };
    let dialect = match dialect {
        AiDialect::OpenAi => ChatDialect::OpenAi,
        AiDialect::Compatible => ChatDialect::Compatible,
    };
    HttpsProvider::new(protocol, &connection.endpoint, key, DEADLINE)
        .map(|client| client.with_chat_dialect(dialect))
        .map_err(|_| AiControlError::NotStarted)
}

impl AiControl for AiCenter {
    fn view(&self) -> Result<AiView, AiControlError> {
        self.0.view()
    }

    fn connect(
        &self,
        actor: StaffId,
        revision: i64,
        connection: AiConnection,
        key: Option<&str>,
    ) -> Result<(), AiControlError> {
        self.0.connect(actor, revision, connection, key)
    }

    fn remove_key(&self, actor: StaffId, revision: i64) -> Result<(), AiControlError> {
        self.0.remove_key(actor, revision)
    }

    fn change(
        &self,
        actor: StaffId,
        revision: i64,
        change: AiChange,
    ) -> Result<AiSettings, AiControlError> {
        self.0.change(actor, revision, change)
    }

    fn list_models(&self) -> Waiting<'_, Result<(), AiControlError>> {
        Box::pin(self.0.list_models())
    }

    fn test(&self, actor: StaffId) -> Waiting<'_, Result<(), AiControlError>> {
        Box::pin(self.0.test(actor))
    }
}
