// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alert requests on the staff side: the subscription page's block and the
//! patron page's list (docs/specs/serials/history-and-alerts.md, item 22).

/// The alerts block of a subscription page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionAlerts {
    /// "3 patrons asked to be told of new issues."
    pub count: String,
    /// Whether the subscription offers alerts now; its requests stay while it does not.
    pub offered: bool,
    /// The patrons who asked, by name, for staff with the patrons permission.
    pub patrons: Option<Vec<AlertPatronRow>>,
}

/// A patron who asked for a subscription's alerts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertPatronRow {
    /// "Surname, First name".
    pub name: String,
    /// The card number.
    pub card: String,
    /// The patron's page, for staff who may open it.
    pub href: Option<String>,
    /// When they asked, as the library writes dates.
    pub asked_on: String,
}

/// A request on the patron page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronAlertRow {
    /// The subscription, sent with "Remove".
    pub subscription: i64,
    /// The subscription's title.
    pub title: String,
    /// The subscription's page, for staff who see subscriptions.
    pub href: Option<String>,
    /// The branch its issues go to.
    pub library: String,
    /// When the patron asked, as the library writes dates.
    pub asked_on: String,
}
