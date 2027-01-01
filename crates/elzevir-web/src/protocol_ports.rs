// SPDX-License-Identifier: GPL-3.0-or-later
//! The servers other libraries' programs ask over HTTP: OAI-PMH (docs/specs/opac/oai-pmh.md)
//! and SRU (docs/specs/opac/sru.md).

use std::sync::Arc;

use elzevir_app::harvest_sources::HarvestSources;
use elzevir_app::oai::{OaiCatalog, OaiSetEditor};

use crate::{AppState, OaiRepository, SelfCheckTerminals, SruServer};

/// The protocols this library answers, each address answering 404 without its own, and the
/// sets the staff offers for harvest.
#[derive(Clone, Default)]
pub(crate) struct ProtocolPorts {
    /// OAI-PMH, at `/oai`.
    pub oai: Option<OaiRepository>,
    /// The sets, which the staff keeps with OAI-PMH on or off.
    pub sets: Option<Arc<dyn OaiSetEditor>>,
    /// The repositories the library harvests.
    pub sources: Option<Arc<dyn HarvestSources>>,
    /// SRU, at `/sru`.
    pub sru: Option<SruServer>,
    /// The self-check terminals, which the staff keeps with SIP2 on or off.
    pub self_check: Option<SelfCheckTerminals>,
    /// The records as other programs read them, for a record as data and the site map.
    pub public_records: Option<Arc<dyn OaiCatalog>>,
}

impl AppState {
    /// Opens the OAI-PMH repository at `/oai`.
    #[must_use]
    pub fn with_oai(mut self, repository: OaiRepository) -> Self {
        self.protocols.oai = Some(repository);
        self
    }

    /// Lets the staff keep the sets offered for harvest.
    #[must_use]
    pub fn with_oai_sets(mut self, sets: Arc<dyn OaiSetEditor>) -> Self {
        self.protocols.sets = Some(sets);
        self
    }

    /// Lets the staff harvest other repositories.
    #[must_use]
    pub fn with_harvest_sources(mut self, sources: Arc<dyn HarvestSources>) -> Self {
        self.protocols.sources = Some(sources);
        self
    }

    /// Opens the SRU server at `/sru`.
    #[must_use]
    pub fn with_sru(mut self, server: SruServer) -> Self {
        self.protocols.sru = Some(server);
        self
    }

    /// Lets the staff keep the self-check terminals and see what they are doing.
    #[must_use]
    pub fn with_self_check(mut self, terminals: SelfCheckTerminals) -> Self {
        // The number of wrong passwords the library chose goes on (items 18a and 21b).
        terminals.sign_ins.wait_as(&self.sign_ins);
        self.sign_ins = Arc::clone(&terminals.sign_ins);
        terminals.attempts.wait_as(&self.attempts);
        self.attempts = Arc::clone(&terminals.attempts);
        self.protocols.self_check = Some(terminals);
        self
    }

    /// Connects the records the programs of others read at the addresses of the OPAC
    /// (docs/specs/opac/record-as-data.md and docs/specs/opac/found-by-search-engines.md, item
    /// 14). Without them no record answers as data and there is no site map.
    #[must_use]
    pub fn with_public_records(mut self, records: Arc<dyn OaiCatalog>) -> Self {
        self.protocols.public_records = Some(records);
        self
    }
}
