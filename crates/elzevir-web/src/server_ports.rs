// SPDX-License-Identifier: GPL-3.0-or-later
//! What the running server tells of itself to the staff pages: its tasks
//! (docs/specs/operations/tasks.md), its health (docs/specs/operations/system-health.md) and
//! its versions (docs/specs/operations/what-changed.md).

use std::sync::Arc;

use elzevir_app::system_health::HealthReader;
use elzevir_app::tasks::{TaskHistory, TaskRunner};
use elzevir_app::what_changed::ReleaseHistory;

use crate::{AppState, tasks};

/// The connections to the running server; each page answers 404 without its own.
#[derive(Clone, Default)]
pub(crate) struct ServerPorts {
    /// What the server does by itself.
    pub tasks: Option<tasks::Ports>,
    /// How the server is.
    pub health: Option<Arc<dyn HealthReader>>,
    /// What each version of this installation had.
    pub versions: Option<Arc<dyn ReleaseHistory>>,
}

impl AppState {
    /// Connects what the server does by itself. Without it its pages answer 404.
    #[must_use]
    pub fn with_tasks(
        mut self,
        history: Arc<dyn TaskHistory>,
        runner: Arc<dyn TaskRunner>,
    ) -> Self {
        self.server.tasks = Some(tasks::Ports { history, runner });
        self
    }

    /// Connects how the server is. Without it its page answers 404.
    #[must_use]
    pub fn with_health(mut self, health: Arc<dyn HealthReader>) -> Self {
        self.server.health = Some(health);
        self
    }

    /// Connects what each version had. Without it the page of what changed answers 404 and
    /// the staff home has no notice.
    #[must_use]
    pub fn with_versions(mut self, versions: Arc<dyn ReleaseHistory>) -> Self {
        self.server.versions = Some(versions);
        self
    }
}
