// SPDX-License-Identifier: GPL-3.0-or-later
//! A dialogue's exchange: a short queue, then the reply as it is written.

use std::sync::Arc;

use reqwest::header::CONTENT_TYPE;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::{HttpsProvider, ProviderError, TransportError, io_error, read_whole};
use crate::provider::{
    dialogue::{Dialogue, MAX_REPLY_BYTES, Step},
    events::EventReader,
};

/// Dialogue exchanges an institution runs at once.
const RUNNING: usize = 3;
/// Exchanges that may wait for a place.
const WAITING: usize = 6;

/// What a caller can show while an exchange runs. It has no Debug, since it
/// carries what the model wrote.
pub enum Progress<'a> {
    /// Every place is taken, and this exchange waits for one.
    Waiting,
    /// A place was found after waiting, and the request goes.
    Sending,
    /// The next piece of the visible text, provisional until the step returns.
    Text(&'a str),
}

/// Places for dialogues, apart from the single place of the other exchanges.
#[derive(Clone)]
pub(super) struct Lanes {
    // Everyone inside, running or waiting.
    admitted: Arc<Semaphore>,
    pub(super) running: Arc<Semaphore>,
}

impl Lanes {
    pub(super) fn new() -> Self {
        Self {
            admitted: Arc::new(Semaphore::new(RUNNING + WAITING)),
            running: Arc::new(Semaphore::new(RUNNING)),
        }
    }

    // The permits go back when the exchange ends or is dropped.
    async fn enter(
        &self,
        on_progress: &mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Result<[OwnedSemaphorePermit; 2], TransportError> {
        let busy = |_| TransportError::Busy;
        let admitted = Arc::clone(&self.admitted)
            .try_acquire_owned()
            .map_err(busy)?;
        let running = if let Ok(permit) = Arc::clone(&self.running).try_acquire_owned() {
            permit
        } else {
            on_progress(Progress::Waiting);
            // Waiters are served in order. The semaphore is never closed.
            let place = Arc::clone(&self.running).acquire_owned().await;
            let place = place.map_err(|_| TransportError::Busy)?;
            on_progress(Progress::Sending);
            place
        };
        Ok([admitted, running])
    }
}

impl HttpsProvider {
    /// Sends the request a dialogue is waiting on, hands over the text as it is
    /// written, and adds the finished reply to the dialogue. The deadline covers
    /// the wait for a place too. A failure or a dropped future leaves the dialogue
    /// as it was, and the pieces already handed over have no value then.
    ///
    /// # Errors
    ///
    /// Reports a full queue, deadline, secure transport or protocol failure, and
    /// refuses a dialogue of the other protocol.
    pub async fn converse(
        &self,
        dialogue: &mut Dialogue,
        mut on_progress: impl FnMut(Progress<'_>) + Send,
    ) -> Result<Step, TransportError> {
        if dialogue.protocol() != self.protocol {
            return Err(ProviderError::InvalidRequest.into());
        }
        let request = dialogue.request(self.dialect)?;
        let body = tokio::time::timeout(self.timeout, async {
            let _places = self.lanes.enter(&mut on_progress).await?;
            self.reply(request, &mut on_progress).await
        })
        .await
        .map_err(|_| TransportError::Timeout)??;
        Ok(dialogue.receive(200, &body)?)
    }

    async fn reply(
        &self,
        request: Vec<u8>,
        on_progress: &mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Result<Vec<u8>, TransportError> {
        let mut response = self.exchange(self.post(request)).await?;
        let by_events = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|kind| kind.as_bytes().get(..17))
            .is_some_and(|kind| kind.eq_ignore_ascii_case(b"text/event-stream"));
        if !by_events {
            return read_whole(response, MAX_REPLY_BYTES).await;
        }
        let mut reader = EventReader::new(self.protocol);
        while let Some(chunk) = response.chunk().await.map_err(|error| io_error(&error))? {
            if reader.push(&chunk, &mut |text| on_progress(Progress::Text(text)))? {
                break;
            }
        }
        Ok(reader.finish()?)
    }
}
