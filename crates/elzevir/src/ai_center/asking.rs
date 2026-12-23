// SPDX-License-Identifier: GPL-3.0-or-later
//! What calls the provider: the list of models and the connection test
//! (docs/specs/interface/assistant.md, item 2.5), which send no data of the library, and
//! the conversation (section 4).

use std::{collections::BTreeSet, sync::Arc};

use elzevir_ai::provider::{
    ChatDialect, ProviderError,
    dialogue::{Dialogue, Step},
    transport::{Check, HttpsProvider, ModelList, Probe, Progress, TransportError},
};
use elzevir_app::{
    ai_center::{AiCenterStore as _, AiChange, AiDialect, AiFunction},
    ai_control::{
        AiCause, AiCheck, AiControlError, AiFailure, AiListing, AiTest, AiTested, Waiting,
    },
    staff::StaffId,
};
use jiff::Timestamp;
use tokio::task::spawn_blocking;

use super::{Parts, client};

/// Who answers the AI Center. Tests put a simulated one in place of [`Internet`].
pub trait Provider: Send + Sync {
    /// The list of models.
    fn models(&self, client: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>>;
    /// The test of one model.
    fn probe(&self, client: HttpsProvider, model: String) -> Waiting<'_, Probe>;
    /// The next step of a conversation, telling `hear` how it goes.
    fn converse<'a>(
        &'a self,
        client: &'a HttpsProvider,
        dialogue: &'a mut Dialogue,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>>;
}

/// The provider itself, over the network.
pub struct Internet;

impl Provider for Internet {
    fn models(&self, client: HttpsProvider) -> Waiting<'_, Result<ModelList, TransportError>> {
        Box::pin(async move { client.models().await })
    }

    fn probe(&self, client: HttpsProvider, model: String) -> Waiting<'_, Probe> {
        Box::pin(async move { client.probe(&model).await })
    }

    fn converse<'a>(
        &'a self,
        client: &'a HttpsProvider,
        dialogue: &'a mut Dialogue,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Step, TransportError>> {
        Box::pin(client.converse(dialogue, hear))
    }
}

/// What one round of questions needs.
pub(super) struct Round {
    pub(super) client: HttpsProvider,
    pub(super) address: String,
    pub(super) models: BTreeSet<String>,
}

pub(super) async fn blocking<T: Send + 'static>(
    parts: &Arc<Parts>,
    work: impl FnOnce(&Parts) -> Result<T, AiControlError> + Send + 'static,
) -> Result<T, AiControlError> {
    let parts = Arc::clone(parts);
    spawn_blocking(move || work(&parts))
        .await
        .unwrap_or(Err(AiControlError::NotStarted))
}

impl Parts {
    fn round(&self) -> Result<Round, AiControlError> {
        let settings = self.store.ai_settings()?;
        let connection = settings.connection.as_ref().ok_or(AiControlError::NoKey)?;
        let stored = self.key.read()?.ok_or(AiControlError::NoKey)?;
        let key = stored
            .for_address(&connection.endpoint)
            .ok_or(AiControlError::NoKey)?;
        Ok(Round {
            client: client(connection, settings.dialect, key)?,
            address: connection.endpoint.clone(),
            models: [
                AiFunction::Conversation,
                AiFunction::Photos,
                AiFunction::Suggestions,
            ]
            .into_iter()
            .filter_map(|function| settings.of(function).model.clone())
            .collect(),
        })
    }

    pub(super) async fn list_models(self: &Arc<Self>) -> Result<(), AiControlError> {
        let round = blocking(self, Self::round).await?;
        let names = self.provider.models(round.client).await;
        let listing = listing(names);
        blocking(self, move |parts| {
            let mut now = parts.alone();
            now.address = round.address;
            now.listing = Some(listing);
            Ok(())
        })
        .await
    }

    pub(super) async fn test(self: &Arc<Self>, actor: StaffId) -> Result<(), AiControlError> {
        let _one = self.asking.try_lock().map_err(|_| AiControlError::Busy)?;
        let round = blocking(self, Self::round).await?;
        if round.models.is_empty() {
            return Err(AiControlError::NoModel);
        }
        let mut names = Err(TransportError::NoModelList);
        let mut models = Vec::new();
        for model in round.models {
            let probe = self
                .provider
                .probe(round.client.clone(), model.clone())
                .await;
            models.push(tested(model, &probe));
            names = probe.models;
        }
        let listing = listing(names);
        blocking(self, move |parts| {
            let mut now = parts.alone();
            for one in &models {
                parts.keep(actor, &round.address, one)?;
            }
            now.address = round.address;
            now.listing = Some(listing);
            now.test = Some(AiTest {
                at: Timestamp::now(),
                models,
            });
            parts.apply(&mut now).map(|_| ())
        })
        .await
    }

    /// Keeps what a test proved, unless the address changed while it ran. A model no
    /// longer chosen changes nothing.
    fn keep(&self, actor: StaffId, address: &str, one: &AiTested) -> Result<(), AiControlError> {
        let settings = self.store.ai_settings()?;
        let same = settings
            .connection
            .as_ref()
            .is_some_and(|connection| connection.endpoint == address);
        if let Some((tools, image)) = one.proof().filter(|_| same) {
            let change = AiChange::Tested {
                model: one.model.clone(),
                tools,
                image,
                dialect: one.dialect,
            };
            self.save(actor, settings.revision, change)?;
        }
        Ok(())
    }
}

pub(super) fn listing(names: Result<ModelList, TransportError>) -> AiListing {
    AiListing {
        at: Timestamp::now(),
        names: names.map(|list| list.names).map_err(failure),
    }
}

pub(super) fn tested(model: String, probe: &Probe) -> AiTested {
    AiTested {
        model,
        answer: check(probe.answer),
        tool: check(probe.tool),
        image: check(probe.image),
        dialect: match probe.dialect {
            ChatDialect::OpenAi => AiDialect::OpenAi,
            ChatDialect::Compatible => AiDialect::Compatible,
        },
    }
}

fn check(check: Check) -> AiCheck {
    match check {
        Check::Passed => AiCheck::Passed,
        Check::NotShown => AiCheck::NotShown,
        Check::Skipped => AiCheck::Skipped,
        Check::Failed(error) => AiCheck::Failed(failure(error)),
    }
}

pub(crate) fn failure(error: TransportError) -> AiFailure {
    AiFailure {
        cause: match error {
            TransportError::Protocol(ProviderError::Unauthorized) => AiCause::Key,
            // 402: the account has no credit left.
            TransportError::Protocol(ProviderError::RateLimited | ProviderError::Http(402)) => {
                AiCause::Limit
            }
            TransportError::Protocol(ProviderError::Http(404)) => AiCause::NotFound,
            // The provider's own trouble says nothing about the model.
            TransportError::Protocol(ProviderError::Unavailable)
            | TransportError::Timeout
            | TransportError::Unreachable
            | TransportError::Connection => AiCause::Network,
            TransportError::Protocol(_) | TransportError::NoModelList => AiCause::Provider,
            TransportError::Configuration | TransportError::Trust | TransportError::Busy => {
                AiCause::Server
            }
        },
        detail: error.to_string(),
    }
}
