// SPDX-License-Identifier: GPL-3.0-or-later
//! What the running server tells of itself to the staff pages: its tasks
//! (docs/specs/operations/tasks.md).

use std::sync::Arc;

use elzevir_app::tasks::{TaskHistory, TaskRunner};

use crate::{AppState, tasks};

/// The connections to the running server; each page answers 404 without its own.
#[derive(Clone, Default)]
pub(crate) struct ServerPorts {
    /// What the server does by itself.
    pub tasks: Option<tasks::Ports>,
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
}
