// SPDX-License-Identifier: GPL-3.0-or-later
//! What the running server tells of itself to the staff pages: its tasks
//! (docs/specs/operations/tasks.md), its health (docs/specs/operations/system-health.md),
//! its versions (docs/specs/operations/what-changed.md), and the mail server of its reports.

use std::sync::Arc;

use elzevir_app::clock_hold::ClockWatch;
use elzevir_app::failures::FailureWatch;
use elzevir_app::reports::delivery::ReportMail;
use elzevir_app::system_health::HealthReader;
use elzevir_app::tasks::{TaskHistory, TaskRunner};
use elzevir_app::unread_loans::UnreadLoanDesk;
use elzevir_app::what_changed::ReleaseHistory;

use crate::{AppState, tasks};

/// The connections to the running server; the pages of the first two answer 404
/// without their own.
#[derive(Clone, Default)]
pub(crate) struct ServerPorts {
    /// What the server does by itself.
    pub tasks: Option<tasks::Ports>,
    /// How the server is.
    pub health: Option<Arc<dyn HealthReader>>,
    /// The date of the computer, and whether it is in doubt.
    pub clock: Option<Arc<dyn ClockWatch>>,
    /// The mail server of the results of reports.
    pub report_mail: Option<Arc<dyn ReportMail>>,
    /// What each version of this installation had.
    pub versions: Option<Arc<dyn ReleaseHistory>>,
    /// What failed inside the system, and who writes it down.
    pub failures: Arc<FailureWatch>,
}

impl AppState {
    /// Connects what the server does by itself. Without it its pages answer 404.
    #[must_use]
    pub fn with_tasks(
        mut self,
        history: Arc<dyn TaskHistory>,
        runner: Arc<dyn TaskRunner>,
        loans: Arc<dyn UnreadLoanDesk>,
    ) -> Self {
        self.server.tasks = Some(tasks::Ports {
            history,
            runner,
            loans,
        });
        self
    }

    /// Connects how the server is. Without it its page answers 404.
    #[must_use]
    pub fn with_health(mut self, health: Arc<dyn HealthReader>) -> Self {
        self.server.health = Some(health);
        self
    }

    /// Connects the date of the computer (docs/specs/operations/clock.md). Without it no page
    /// warns of a date in doubt.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn ClockWatch>) -> Self {
        self.server.clock = Some(clock);
        self
    }

    /// Connects the mail server of the results of reports (docs/specs/operations/reports.md,
    /// "Delivery of a report"). Without it they go to no destination, and an account finds
    /// them only on its page.
    #[must_use]
    pub fn with_report_mail(mut self, mail: Arc<dyn ReportMail>) -> Self {
        self.server.report_mail = Some(mail);
        self
    }

    /// Connects what failed inside the system, so a page can tell the cause and its failure
    /// goes to the log (docs/specs/operations/operational-logs.md, items 7 to 10).
    #[must_use]
    pub fn with_failures(mut self, failures: Arc<FailureWatch>) -> Self {
        self.server.failures = failures;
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
