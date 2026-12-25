// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of the servers records are copied from act through
//! (docs/specs/catalog/copy-cataloging.md).

use std::sync::Arc;

use elzevir_app::server_discovery::{Discoveries, LatestList};
use elzevir_app::server_test::ServerTester;
use elzevir_app::source_servers::SourceServers;

use crate::AppState;

/// The connections to the servers records are copied from.
#[derive(Clone, Default)]
pub(crate) struct CopyPorts {
    /// The list of the servers.
    pub servers: Option<Arc<dyn SourceServers>>,
    /// The test of one of them.
    pub tester: Option<Arc<dyn ServerTester>>,
    /// The discovery of others.
    pub discovery: Option<Arc<dyn Discoveries>>,
    /// The latest list of public servers.
    pub latest: Option<Arc<dyn LatestList>>,
}

impl AppState {
    /// Connects the list of servers records are copied from (items 6b to 6h). Without it,
    /// its pages answer 404.
    #[must_use]
    pub fn with_source_servers(mut self, servers: Arc<dyn SourceServers>) -> Self {
        self.copying.servers = Some(servers);
        self
    }

    /// Connects the test of a server (item 5). Without it, the pages of the servers offer no
    /// test.
    #[must_use]
    pub fn with_server_tester(mut self, tester: Arc<dyn ServerTester>) -> Self {
        self.copying.tester = Some(tester);
        self
    }

    /// Connects the discovery of other servers (items 41 to 41e). Without it, its page
    /// answers 404.
    #[must_use]
    pub fn with_server_discovery(mut self, discovery: Arc<dyn Discoveries>) -> Self {
        self.copying.discovery = Some(discovery);
        self
    }

    /// Connects the latest list of public servers (item 40f). Without it, only the list that
    /// comes with Elzevir is offered.
    #[must_use]
    pub fn with_latest_servers(mut self, latest: Arc<dyn LatestList>) -> Self {
        self.copying.latest = Some(latest);
        self
    }
}
