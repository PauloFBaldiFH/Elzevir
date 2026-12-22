// SPDX-License-Identifier: GPL-3.0-or-later
//! The AI Center of a running server (docs/specs/interface/assistant.md, section 2):
//! joins the saved choices with the key file and puts every change in force at once.

use std::{
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use elzevir_ai::provider::{
    ChatDialect, Protocol,
    transport::{HttpsProvider, TransportError, valid_endpoint},
};
use elzevir_app::{
    ai_center::{
        AiCenterCommand, AiCenterError, AiCenterStore as _, AiChange, AiDialect, AiFunction,
        AiProtocol, AiRefusal, AiSettings,
    },
    staff::StaffId,
};
use elzevir_store::{ElzevirStore, StoreError};
use elzevir_web::PhotoStation;
use jiff::Timestamp;

use crate::{
    ai_key::{KeyError, KeyFile, StoredKey},
    capture_provider::{CaptureProvider, Quota},
};

// A model that reasons takes longer than the 30 seconds a profile of the file starts with.
const DEADLINE: Duration = Duration::from_mins(1);

/// Whether AI answers now, and when it does not, what is missing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AiState {
    /// The library left it off.
    Off,
    /// Turned on, with no key saved.
    NoKey,
    /// Turned on, with a key saved for another address.
    KeyForAnotherAddress,
    /// In service.
    On,
}

/// Why the AI Center did not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum CenterError {
    /// The settings refused the change or could not be reached.
    #[error(transparent)]
    Settings(#[from] AiCenterError),
    /// The key file refused.
    #[error(transparent)]
    Key(#[from] KeyError),
    /// AI cannot be turned on without a key for the address chosen.
    #[error("no key for the provider chosen")]
    NoKey,
    /// A key is changed only together with its file.
    #[error("the key has operations of its own")]
    KeyOperation,
    /// The secure client could not be prepared.
    #[error(transparent)]
    Provider(#[from] TransportError),
    /// The catalog could not serve the photo station.
    #[error("catalog unavailable")]
    Catalog(#[from] StoreError),
}

/// The AI Center of one institution. Its methods read files and wait for the writer, so
/// they run on a blocking thread. None of them contacts the provider.
pub struct AiCenter {
    key: KeyFile,
    store: Arc<ElzevirStore>,
    station: PhotoStation,
    quota: Quota,
    // The key file and the database change together, one administrator at a time.
    changing: Mutex<()>,
}

impl AiCenter {
    /// Joins the parts. Call [`Self::apply`] to put the saved choices in force.
    #[must_use]
    pub fn new(
        folder: &Path,
        store: Arc<ElzevirStore>,
        station: PhotoStation,
        quota: Quota,
    ) -> Self {
        Self {
            key: KeyFile::of(folder),
            store,
            station,
            quota,
            changing: Mutex::new(()),
        }
    }

    /// The choices in force.
    ///
    /// # Errors
    /// Storage failure.
    pub fn settings(&self) -> Result<AiSettings, CenterError> {
        Ok(self.store.ai_settings()?)
    }

    /// The key saved, to show its end and its date.
    ///
    /// # Errors
    /// A file that cannot be used.
    pub fn key(&self) -> Result<Option<StoredKey>, KeyError> {
        self.key.read()
    }

    /// Puts the saved choices in force. On any failure every function is off.
    ///
    /// # Errors
    /// Says what kept AI from starting.
    pub fn apply(&self) -> Result<AiState, CenterError> {
        let result = self.open();
        if !matches!(result, Ok(AiState::On)) {
            self.station.close();
        }
        result
    }

    fn open(&self) -> Result<AiState, CenterError> {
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
        let protocol = match connection.protocol {
            AiProtocol::ChatCompletions => Protocol::ChatCompletions,
            AiProtocol::AnthropicMessages => Protocol::AnthropicMessages,
        };
        let dialect = match settings.dialect {
            AiDialect::OpenAi => ChatDialect::OpenAi,
            AiDialect::Compatible => ChatDialect::Compatible,
        };
        let client = HttpsProvider::new(protocol, &connection.endpoint, key, DEADLINE)?
            .with_chat_dialect(dialect);
        if let Some(photos) = settings.serving(AiFunction::Photos) {
            CaptureProvider::new(
                client,
                &connection.provider,
                Some(photos),
                settings.serving(AiFunction::Suggestions),
            )?
            .open(&self.station, Arc::clone(&self.store), self.quota.clone())?;
        } else {
            self.station.close();
        }
        Ok(AiState::On)
    }

    /// Saves one change that is not about the key, and puts it in force.
    ///
    /// # Errors
    /// A refused change saves nothing.
    pub fn change(
        &self,
        actor: StaffId,
        revision: i64,
        change: AiChange,
    ) -> Result<AiSettings, CenterError> {
        let _alone = self.alone();
        match &change {
            AiChange::KeySaved { .. } | AiChange::KeyRemoved => {
                return Err(CenterError::KeyOperation);
            }
            AiChange::Connect(connection) if !valid_endpoint(&connection.endpoint) => {
                return Err(AiCenterError::Refused(AiRefusal::InvalidAddress).into());
            }
            AiChange::TurnOn if !self.has_key()? => return Err(CenterError::NoKey),
            _ => {}
        }
        self.commit(actor, revision, change)
    }

    /// Saves the key typed for the address in the settings, in place of any other.
    ///
    /// # Errors
    /// Refuses text that cannot be a key and an account without permission. The key there
    /// was stays.
    pub fn save_key(
        &self,
        actor: StaffId,
        revision: i64,
        typed: &str,
    ) -> Result<AiSettings, CenterError> {
        let _alone = self.alone();
        let settings = self.store.ai_settings()?;
        let connection = settings
            .connection
            .ok_or(AiCenterError::Refused(AiRefusal::NoProvider))?;
        let staged = self
            .key
            .stage(&connection.endpoint, typed, Timestamp::now())?;
        // A damaged file is also replaced.
        let replaced = !matches!(self.key.read(), Ok(None));
        // The writer checks the permission and the revision before the key takes its place.
        let saved = self.store.change_ai(
            actor,
            AiCenterCommand {
                revision,
                change: AiChange::KeySaved { replaced },
            },
        )?;
        staged.publish()?;
        self.apply()?;
        Ok(saved)
    }

    /// Turns AI off and erases the key.
    ///
    /// # Errors
    /// An account without permission erases nothing.
    pub fn remove_key(&self, actor: StaffId, revision: i64) -> Result<AiSettings, CenterError> {
        let _alone = self.alone();
        let saved = self.commit(actor, revision, AiChange::KeyRemoved)?;
        self.key.remove()?;
        Ok(saved)
    }

    fn commit(
        &self,
        actor: StaffId,
        revision: i64,
        change: AiChange,
    ) -> Result<AiSettings, CenterError> {
        // The limits are read at each request, so the readers in service can stay.
        let same_readers = matches!(change, AiChange::Limits(_));
        let saved = self
            .store
            .change_ai(actor, AiCenterCommand { revision, change })?;
        if !same_readers {
            self.apply()?;
        }
        Ok(saved)
    }

    fn has_key(&self) -> Result<bool, CenterError> {
        let settings = self.store.ai_settings()?;
        // With no provider the settings give the clearer refusal.
        let Some(connection) = settings.connection else {
            return Ok(true);
        };
        Ok(self
            .key
            .read()?
            .is_some_and(|key| key.for_address(&connection.endpoint).is_some()))
    }

    fn alone(&self) -> std::sync::MutexGuard<'_, ()> {
        // The guard protects no value, so a panic elsewhere leaves nothing half made.
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
