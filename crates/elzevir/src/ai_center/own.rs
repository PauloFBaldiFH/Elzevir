// SPDX-License-Identifier: GPL-3.0-or-later
//! The keys that people have of their own (docs/specs/interface/assistant.md, item 2.11).
//! Each operation reaches only what belongs to the person who asks for it.

use std::{collections::BTreeSet, sync::Arc};

use elzevir_ai::provider::transport::valid_endpoint;
use elzevir_app::{
    ai_center::{AiCenterError, AiCenterStore as _, AiConnection, AiFunction, AiRefusal},
    ai_control::{AiControlError, AiListing, AiTest, KeyShown, Waiting},
    assistant::host::Destination,
    own_ai_key::{OwnAi, OwnAiChange, OwnAiCommand, OwnAiKeys, OwnAiStore as _, OwnAiView},
    staff::StaffId,
};
use jiff::Timestamp;

use super::{
    AiCenter, Parts,
    asking::{Round, blocking, listing, tested},
    client,
};
use crate::{
    ai_key::{KeyFile, Secrets},
    assistant_host::Host,
};

/// What is known of a person's provider only while the server runs.
#[derive(Default)]
pub(super) struct Known {
    address: String,
    listing: Option<AiListing>,
    test: Option<AiTest>,
}

impl Parts {
    fn own_of(&self, who: StaffId) -> Result<OwnAi, AiControlError> {
        let all = self.store.own_ai()?;
        Ok(all
            .into_iter()
            .find_map(|(whose, own)| (whose == who).then_some(own))
            .unwrap_or_default())
    }

    pub(super) fn file_of(&self, own: &OwnAi) -> Option<KeyFile> {
        let name = own.key_file.as_deref()?;
        Some(KeyFile::own(&self.folder, Secrets::OwnKeys, name))
    }

    /// Puts every person's key in service, and erases the files that belong to nobody.
    pub(super) fn apply_own(&self) -> Result<(), AiControlError> {
        let offered = self.store.ai_settings()?.own_keys;
        let all = self.store.own_ai()?;
        self.assistant.offer_own_keys(offered);
        for (who, own) in all.iter().filter(|_| offered) {
            // One that cannot be used says so on the page of its owner.
            self.serve(*who, own).ok();
        }
        self.sweep(&all)
    }

    fn sweep(&self, all: &[(StaffId, OwnAi)]) -> Result<(), AiControlError> {
        let kept: Vec<&str> = all
            .iter()
            .filter_map(|(_, own)| own.key_file.as_deref())
            .collect();
        Ok(KeyFile::keep_only(&self.folder, Secrets::OwnKeys, &kept)?)
    }

    fn serve(&self, who: StaffId, own: &OwnAi) -> Result<(), AiControlError> {
        let host = self.own_host(own);
        let host = host.map(|host| host.map(|host| Arc::new(host) as _));
        self.assistant.serve(who, host.clone().unwrap_or_default());
        host.map(drop)
    }

    fn own_host(&self, own: &OwnAi) -> Result<Option<Host>, AiControlError> {
        let (Some(model), Some(file)) = (own.serving(), self.file_of(own)) else {
            return Ok(None);
        };
        let Some(connection) = own.settings.connection.as_ref() else {
            return Ok(None);
        };
        let stored = file.read()?.ok_or(AiControlError::NoKey)?;
        let key = stored
            .for_address(&connection.endpoint)
            .ok_or(AiControlError::NoKey)?;
        let client = client(connection, own.settings.dialect, key)?;
        let destination = Destination {
            provider: connection.provider.clone(),
            model: model.to_owned(),
            own_key: true,
        };
        Host::new(
            (client, Arc::clone(&self.provider)),
            // The library's choice, whoever pays (item 2.12).
            (destination, self.store.ai_settings()?.patrons),
            Arc::clone(&self.store),
            self.quota.clone(),
        )
        .map(Some)
        .map_err(|_| AiControlError::NotStarted)
    }

    fn change_own(
        &self,
        who: StaffId,
        revision: i64,
        change: OwnAiChange,
    ) -> Result<OwnAi, AiControlError> {
        let command = OwnAiCommand { revision, change };
        Ok(self.store.change_own_ai(who, command)?)
    }

    fn own_view(&self, who: StaffId) -> Result<OwnAiView, AiControlError> {
        let now = self.alone();
        let own = self.own_of(who)?;
        let address = own
            .settings
            .connection
            .as_ref()
            .map(|c| c.endpoint.as_str());
        let known = now
            .own
            .get(&who)
            .filter(|known| address == Some(known.address.as_str()));
        Ok(OwnAiView {
            key: self
                .file_of(&own)
                .map_or(KeyShown::None, |file| super::shown(&file, address)),
            offered: self.store.ai_settings()?.own_keys,
            listing: known.and_then(|known| known.listing.clone()),
            test: known.and_then(|known| known.test.clone()),
            own,
        })
    }

    fn connect_own(
        &self,
        who: StaffId,
        revision: i64,
        connection: AiConnection,
        typed: Option<&str>,
        opens: bool,
    ) -> Result<(), AiControlError> {
        let mut now = self.alone();
        if !valid_endpoint(&connection.endpoint) {
            return Err(AiCenterError::Refused(AiRefusal::InvalidAddress).into());
        }
        let before = self.own_of(who)?;
        let Some(typed) = typed else {
            // Saving the same provider again is not a change. Another one needs its key.
            return (before.settings.connection == Some(connection))
                .then_some(())
                .ok_or(AiControlError::NoKey);
        };
        // The drawn name is new, so the key in use stays until the change is saved.
        let file = KeyFile::draw(&self.folder, Secrets::OwnKeys)?;
        let written = KeyFile::own(&self.folder, Secrets::OwnKeys, &file);
        written
            .stage(&connection.endpoint, typed, Timestamp::now())?
            .publish()?;
        let change = OwnAiChange::KeySaved {
            connection,
            file,
            opens,
        };
        let own = match self.change_own(who, revision, change) {
            Ok(own) => own,
            Err(error) => {
                written.remove()?;
                return Err(error);
            }
        };
        now.own.remove(&who);
        if opens {
            return self.apply_own();
        }
        self.serve(who, &own)?;
        self.sweep(&self.store.own_ai()?)
    }

    fn remove_own(&self, who: StaffId, revision: i64) -> Result<(), AiControlError> {
        let mut now = self.alone();
        self.change_own(who, revision, OwnAiChange::KeyRemoved)?;
        self.assistant.serve(who, None);
        now.own.remove(&who);
        self.sweep(&self.store.own_ai()?)
    }

    fn own_round(&self, who: StaffId) -> Result<Round, AiControlError> {
        let own = self.own_of(who)?;
        let file = self.file_of(&own).ok_or(AiControlError::NoKey)?;
        let connection = own.settings.connection.ok_or(AiControlError::NoKey)?;
        let stored = file.read()?.ok_or(AiControlError::NoKey)?;
        let key = stored
            .for_address(&connection.endpoint)
            .ok_or(AiControlError::NoKey)?;
        Ok(Round {
            client: client(&connection, own.settings.dialect, key)?,
            address: connection.endpoint,
            models: own
                .settings
                .conversation
                .model
                .into_iter()
                .collect::<BTreeSet<_>>(),
        })
    }

    async fn list_own(self: &Arc<Self>, who: StaffId) -> Result<(), AiControlError> {
        let round = blocking(self, move |parts| parts.own_round(who)).await?;
        let listing = listing(self.provider.models(round.client).await);
        blocking(self, move |parts| {
            let known = Known {
                address: round.address,
                listing: Some(listing),
                test: None,
            };
            parts.alone().own.insert(who, known);
            Ok(())
        })
        .await
    }

    async fn test_own(self: &Arc<Self>, who: StaffId) -> Result<(), AiControlError> {
        let _one = self.asking.try_lock().map_err(|_| AiControlError::Busy)?;
        let round = blocking(self, move |parts| parts.own_round(who)).await?;
        let model = round.models.into_iter().next();
        let model = model.ok_or(AiControlError::NoModel)?;
        let probe = self.provider.probe(round.client, model.clone()).await;
        let one = tested(model, &probe);
        let listing = listing(probe.models);
        blocking(self, move |parts| {
            let mut now = parts.alone();
            let own = parts.own_of(who)?;
            let same = |own: &OwnAi| {
                let now = own.settings.connection.as_ref();
                now.is_some_and(|now| now.endpoint == round.address)
                    && own.settings.of(AiFunction::Conversation).model.as_ref() == Some(&one.model)
            };
            // Chosen again while the test ran: what it proved is of something else.
            if !same(&own) {
                return Ok(());
            }
            if let Some(tools) = one.calls_tools() {
                let change = OwnAiChange::Tested {
                    model: one.model.clone(),
                    tools,
                    dialect: one.dialect,
                };
                let own = parts.change_own(who, own.settings.revision, change)?;
                parts.serve(who, &own)?;
            }
            let known = Known {
                address: round.address,
                listing: Some(listing),
                test: Some(AiTest {
                    at: Timestamp::now(),
                    models: vec![one],
                }),
            };
            now.own.insert(who, known);
            Ok(())
        })
        .await
    }
}

impl OwnAiKeys for AiCenter {
    fn own(&self, who: StaffId) -> Result<OwnAiView, AiControlError> {
        self.0.own_view(who)
    }

    fn own_keys(&self) -> Result<usize, AiControlError> {
        Ok(self.0.store.own_ai()?.len())
    }

    fn connect_own(
        &self,
        who: StaffId,
        revision: i64,
        connection: AiConnection,
        key: Option<&str>,
        opens: bool,
    ) -> Result<(), AiControlError> {
        self.0.connect_own(who, revision, connection, key, opens)
    }

    fn choose_own(&self, who: StaffId, revision: i64, model: String) -> Result<(), AiControlError> {
        let _now = self.0.alone();
        let own = self
            .0
            .change_own(who, revision, OwnAiChange::Model { model })?;
        self.0.serve(who, &own)
    }

    fn remove_own(&self, who: StaffId, revision: i64) -> Result<(), AiControlError> {
        self.0.remove_own(who, revision)
    }

    fn list_own(&self, who: StaffId) -> Waiting<'_, Result<(), AiControlError>> {
        Box::pin(self.0.list_own(who))
    }

    fn test_own(&self, who: StaffId) -> Waiting<'_, Result<(), AiControlError>> {
        Box::pin(self.0.test_own(who))
    }
}
