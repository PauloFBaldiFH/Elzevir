// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alert requests, as a command and a read port
//! (docs/specs/serials/history-and-alerts.md, items 18 to 25). A patron asks to be told
//! of a subscription's new issues; the patron or staff stop it. Who asks and when are
//! personal data, kept out of the audit log but for the patron's number.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;
use crate::subscriptions::SubscriptionId;

/// The most requests one patron may have (item 25).
pub const MAX_REQUESTS: usize = 500;

/// `serial_alerts.change`: one change to a patron's requests, at `at` (item 23). The
/// patron's own runs with no staff member; staff stop requests with the patrons
/// permission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerialAlertCommand {
    /// Whose requests.
    pub patron: PatronId,
    /// What changes.
    pub change: SerialAlertChange,
    /// When, kept as the moment a request was made.
    pub at: Timestamp,
}

/// What a request command changes (item 23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialAlertChange {
    /// The patron asks to be told of the subscription's new issues; the patron's only.
    Ask(SubscriptionId),
    /// The request for the subscription goes.
    Stop(SubscriptionId),
    /// Every request of the patron goes.
    StopAll,
}

impl SerialAlertCommand {
    /// Short, stable name for the audit log (item 23).
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        "serial_alerts.change"
    }

    /// Whether staff may send it: every change but asking, which only the patron does.
    #[must_use]
    pub const fn staff_may_send(&self) -> bool {
        !matches!(self.change, SerialAlertChange::Ask(_))
    }
}

/// What a request command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SerialAlertOutput {
    /// The patron has the request; `again` when they had it already, which is no change.
    Asked {
        /// Whether the request was there before.
        again: bool,
    },
    /// This many requests went; 0 when there was none to stop.
    Stopped(usize),
}

/// Why a request command was refused (items 23 and 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SerialAlertRefusal {
    /// There is no such subscription.
    #[error("there is no subscription {}", .0.0)]
    UnknownSubscription(SubscriptionId),
    /// There is no such patron.
    #[error("there is no patron {}", .0.0)]
    UnknownPatron(PatronId),
    /// The subscription does not offer alerts (item 18).
    #[error("subscription {} does not offer alerts", .0.0)]
    NotOffered(SubscriptionId),
    /// The patron has [`MAX_REQUESTS`] requests already (item 25).
    #[error("a patron may have at most {MAX_REQUESTS} alert requests")]
    TooMany,
}

impl SerialAlertRefusal {
    /// The Fluent message that tells a person why.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownSubscription(_) => "serial-alert-error-unknown-subscription",
            Self::UnknownPatron(_) => "serial-alert-error-unknown-patron",
            Self::NotOffered(_) => "serial-alert-error-not-offered",
            Self::TooMany => "serial-alert-error-too-many",
        }
    }
}

/// Why reading or changing requests failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SerialAlertsError {
    /// The writer is busy; try again.
    #[error("the writer is busy")]
    Busy,
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] SerialAlertRefusal),
    /// Storage failed.
    #[error("alert requests are unavailable: {0}")]
    Unavailable(String),
}

/// One of a patron's requests, as their account lists it (item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertRequest {
    /// The subscription.
    pub subscription: SubscriptionId,
    /// The Instance it receives.
    pub instance: InstanceId,
    /// The Instance's title.
    pub title: String,
    /// The subscription's branch.
    pub branch: String,
    /// When the patron asked.
    pub asked_at: Timestamp,
}

/// A patron who asked for a subscription's alerts, as staff list them (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertPatron {
    /// The patron.
    pub patron: PatronId,
    /// Their name as staff read it: surname, then given names.
    pub name: String,
    /// Their card number.
    pub card: String,
    /// When they asked.
    pub asked_at: Timestamp,
}

/// Alert requests, read and changed.
pub trait SerialAlerts: Send + Sync {
    /// The requests of `patron`, newest first (items 21 and 22).
    ///
    /// # Errors
    /// [`SerialAlertsError::Unavailable`] when storage fails.
    fn patron_alerts(&self, patron: PatronId) -> Result<Vec<AlertRequest>, SerialAlertsError>;

    /// The patrons who asked for the alerts of `subscription`, by name (item 22).
    ///
    /// # Errors
    /// [`SerialAlertsError::Unavailable`] when storage fails.
    fn subscription_alerts(
        &self,
        subscription: SubscriptionId,
    ) -> Result<Vec<AlertPatron>, SerialAlertsError>;

    /// Sends `command`, as the patron when `staff` is none, else as that staff member
    /// (item 23).
    ///
    /// # Errors
    /// [`SerialAlertsError::Refused`] with the reason, [`SerialAlertsError::Busy`] or
    /// [`SerialAlertsError::Unavailable`].
    fn change_alerts(
        &self,
        command: SerialAlertCommand,
        staff: Option<StaffId>,
    ) -> Result<SerialAlertOutput, SerialAlertsError>;
}
