// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alerts on the OPAC: the button of a subscription, the confirmation page and
//! the account page (docs/specs/serials/history-and-alerts.md, items 20 and 21).

use askama::Template;

use crate::{I18n, Notice};

/// What a subscription that offers alerts shows the reader (item 20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertOffer {
    /// A visitor: "Sign in to be told of new issues", to the confirmation page, which asks
    /// to sign in first.
    SignIn {
        /// The confirmation page.
        url: String,
    },
    /// A signed-in patron without a request: "Tell me of new issues".
    Ask {
        /// The confirmation page.
        url: String,
    },
    /// A patron with a request: "You will be told of new issues" and "Stop telling me".
    Asked {
        /// The subscription, sent with the form.
        subscription: i64,
        /// Where the patron comes back to.
        back: String,
        /// The patron's form token.
        csrf: String,
    },
}

/// `GET /conta/avisos-de-fasciculos/pedir?assinatura=…`: asks the patron to confirm, or
/// says that they asked already (item 20). Koha: `opac-alert-subscribe.pl`.
#[derive(Template)]
#[template(path = "opac_serial_alert_ask.html")]
pub struct OpacSerialAlertAsk<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The patron's form token.
    pub csrf: &'a str,
    /// A refusal, when the request was refused.
    pub notice: Option<Notice>,
    /// The subscription.
    pub subscription: i64,
    /// The record's title.
    pub title: String,
    /// The branch its issues go to.
    pub library: String,
    /// The record's page.
    pub record_url: String,
    /// Where the patron goes back to.
    pub back: String,
    /// Whether the patron asked already.
    pub asked: bool,
    /// Whether the subscription offers alerts, so the page offers the button.
    pub offered: bool,
}

/// `GET /conta/avisos-de-fasciculos`: the patron's requests (item 21). Koha:
/// `opac-alert-subscriptions.pl`.
#[derive(Template)]
#[template(path = "opac_serial_alerts.html")]
pub struct OpacSerialAlerts<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The patron's form token.
    pub csrf: &'a str,
    /// What the last action did, or why it was refused.
    pub notice: Option<Notice>,
    /// The requests, newest first.
    pub rows: Vec<OpacSerialAlertRow>,
}

/// A request on the account page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacSerialAlertRow {
    /// The subscription, sent with "Stop".
    pub subscription: i64,
    /// The record's title.
    pub title: String,
    /// The record's page.
    pub record_url: String,
    /// The branch its issues go to.
    pub library: String,
    /// When the request was made, as the library writes dates.
    pub asked_on: String,
}
