// SPDX-License-Identifier: GPL-3.0-or-later
//! The servers other libraries' programs ask over HTTP: OAI-PMH (docs/specs/opac/oai-pmh.md)
//! and SRU (docs/specs/opac/sru.md).

use crate::{AppState, OaiRepository, SruServer};

/// The protocols this library answers; each address answers 404 without its own.
#[derive(Clone, Default)]
pub(crate) struct ProtocolPorts {
    /// OAI-PMH, at `/oai`.
    pub oai: Option<OaiRepository>,
    /// SRU, at `/sru`.
    pub sru: Option<SruServer>,
}

impl AppState {
    /// Opens the OAI-PMH repository at `/oai`.
    #[must_use]
    pub fn with_oai(mut self, repository: OaiRepository) -> Self {
        self.protocols.oai = Some(repository);
        self
    }

    /// Opens the SRU server at `/sru`.
    #[must_use]
    pub fn with_sru(mut self, server: SruServer) -> Self {
        self.protocols.sru = Some(server);
        self
    }
}
