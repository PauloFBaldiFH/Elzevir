// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription in the "Subscriptions" section of an OPAC record
//! (docs/specs/serials/history-and-alerts.md, item 10).

use crate::{AlertOffer, I18n, IssueRow, SubscriptionFact};

/// A subscription as the OPAC record shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacSubscriptionView {
    /// The branch its issues go to.
    pub library: String,
    /// Whether it is closed.
    pub closed: bool,
    /// Shelving place, call number, period and missing list, those it has.
    pub facts: Vec<SubscriptionFact>,
    /// Its public note and the history's public note, those written.
    pub notes: Vec<String>,
    /// "The 3 latest issues".
    pub latest_text: String,
    /// Its latest issues, newest first.
    pub latest: Vec<IssueRow>,
    /// The alert button, when it offers alerts (item 20).
    pub alert: Option<AlertOffer>,
}

/// `GET /record/{id}/issues`: a title's subscriptions in short, then every issue by year
/// (item 11).
#[derive(askama::Template)]
#[template(path = "opac_serial_issues.html")]
pub struct OpacSerialIssues<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The record's title.
    pub title: String,
    /// The record's page.
    pub record_url: String,
    /// Each subscription in short, oldest first.
    pub summaries: Vec<OpacIssueSummary>,
    /// The years of the issues, newest first.
    pub years: Vec<OpacIssueYear>,
    /// Whether the title has more than one subscription, so each row names its own.
    pub several: bool,
}

/// A subscription in short (Koha's simplified view).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacIssueSummary {
    /// "Subscription 3", named when the title has more than one.
    pub heading: String,
    /// The branch its issues go to.
    pub library: String,
    /// Shelving place, note, dates, lists and the issues summary, those it has.
    pub facts: Vec<SubscriptionFact>,
    /// The alert button, when it offers alerts (item 20).
    pub alert: Option<AlertOffer>,
}

/// One year of issues (Koha's full view).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacIssueYear {
    /// The year.
    pub year: i16,
    /// Its issues, newest first.
    pub rows: Vec<OpacIssueRow>,
}

/// An issue of the full view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacIssueRow {
    /// Its "published on" text, else its published date, else empty.
    pub date: String,
    /// The branch of its subscription.
    pub library: String,
    /// The shelving place of its subscription, empty for none.
    pub place: String,
    /// Its note, empty for none.
    pub note: String,
    /// Its planned date when it arrived (Koha's "Date received"), else empty.
    pub received: String,
    /// Its number.
    pub number: String,
    /// Its state, in words.
    pub state: String,
    /// The state's chip class.
    pub state_class: &'static str,
    /// Which subscription, when the title has more than one.
    pub subscription: String,
}
