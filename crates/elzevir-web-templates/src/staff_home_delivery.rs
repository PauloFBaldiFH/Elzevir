// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of the books taken to patrons at home (docs/specs/circulation/home-delivery.md).

use askama::Template;

use crate::{BarBranch, EdiChoice, I18n, Notice};

/// What the library keeps of a patron in the service, as its form shows it (item 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HomePlan {
    /// The days of the week: 0 is any.
    pub days: Vec<BarBranch>,
    /// Every so many weeks; 0 is only when the patron asks.
    pub weeks: String,
    /// The kinds of material they like.
    pub materials: String,
    /// The subjects they like.
    pub subjects: String,
    /// The authors they like.
    pub authors: String,
    /// A note for whoever goes there.
    pub note: String,
    /// What was typed comes back.
    pub warns: bool,
}

/// A visit, as its form shows it (item 9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HomeVisit {
    /// Its number; `None` for a new one.
    pub id: Option<i64>,
    /// Its version.
    pub row_version: i64,
    /// What it is, in words.
    pub name: String,
    /// Who chooses and who takes, in words.
    pub helped: String,
    /// The day.
    pub day: String,
    /// The parts of a day.
    pub parts: Vec<EdiChoice>,
    /// Who may choose the books.
    pub choosers: Vec<BarBranch>,
    /// Who may take them.
    pub deliverers: Vec<BarBranch>,
    /// What was typed comes back.
    pub warns: bool,
}

/// What a patron in the service has besides the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeService {
    /// Its version.
    pub row_version: i64,
    /// When they agreed and until when it is kept, or that they are still to be asked.
    pub agreement: String,
    /// They are still to be asked.
    pub to_ask: bool,
    /// The visits that are kept.
    pub visits: Vec<HomeVisit>,
    /// The form of a new one; `None` while they were not asked.
    pub new_visit: Option<HomeVisit>,
}

/// The books at home of one patron (items 3 to 12).
#[derive(Template)]
#[template(path = "staff_home_delivery_patron.html")]
pub struct HomeDeliveryPatronPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// Its address.
    pub action: String,
    /// The patron.
    pub name: String,
    /// The patron's own page, for who opens it.
    pub record: Option<String>,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// For how long what is written here is kept.
    pub kept_for: String,
    /// The plan.
    pub plan: HomePlan,
    /// What they have, when they are in the service.
    pub service: Option<HomeService>,
}

/// Somebody who helps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeHelperRow {
    /// The patron.
    pub id: i64,
    /// Their name.
    pub name: String,
    /// Their card.
    pub card: String,
    /// Whether they choose the books.
    pub chooses: bool,
    /// Whether they take them.
    pub delivers: bool,
    /// How many visits ahead count on them.
    pub visits: u64,
}

/// Who helps (item 8).
#[derive(Template)]
#[template(path = "staff_home_delivery_helpers.html")]
pub struct HomeDeliveryHelpersPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Form token.
    pub csrf: &'a str,
    /// What was done, or why it was not.
    pub notice: Option<Notice>,
    /// The card typed and refused.
    pub card: String,
    /// What was chosen with it: whether they choose the books.
    pub chooses: bool,
    /// And whether they take them.
    pub delivers: bool,
    /// What was typed comes back.
    pub warns: bool,
    /// How many help.
    pub total: String,
    /// Who they are.
    pub rows: Vec<HomeHelperRow>,
}

/// A visit on the list of everybody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeVisitRow {
    /// The patron's page in the service.
    pub href: String,
    /// The day and the part of it.
    pub when: String,
    /// The patron.
    pub name: String,
    /// Their address and telephones.
    pub reach: Vec<String>,
    /// The note for whoever goes there.
    pub note: String,
    /// Who chooses the books.
    pub chooser: String,
    /// Who takes them.
    pub deliverer: String,
}

/// A patron somebody has to think of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeWaitingRow {
    /// Their page in the service.
    pub href: String,
    /// The patron.
    pub name: String,
    /// What calls for attention.
    pub why: Vec<String>,
}

/// The visits of everybody (item 13).
#[derive(Template)]
#[template(path = "staff_home_delivery.html")]
pub struct HomeDeliveryPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Why the days asked for were not used.
    pub notice: Option<Notice>,
    /// The first day.
    pub from: String,
    /// The last one.
    pub to: String,
    /// Who helps, to see the visits of one.
    pub helpers: Vec<BarBranch>,
    /// How many visits.
    pub total: String,
    /// The visits.
    pub visits: Vec<HomeVisitRow>,
    /// Who somebody has to think of.
    pub waiting: Vec<HomeWaitingRow>,
}
