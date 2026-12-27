// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff form of a serial subscription and the choice of its Instance
//! (docs/specs/serials/subscriptions.md, item 23).

use std::collections::BTreeMap;

use askama::Template;

use crate::{ContentChoice, I18n};

/// Choices under one heading of a list, such as the shelving locations of one branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceGroup {
    /// The heading.
    pub label: String,
    /// The choices.
    pub choices: Vec<ContentChoice>,
}

/// A counter's fields under its name (item 23.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionCounter {
    /// `x`, `y` or `z`.
    pub slot: &'static str,
    /// The counter's name.
    pub label: String,
    /// The starting value, as typed.
    pub value: String,
    /// The issues already counted, as typed, with the field's label, when the counter
    /// moves every few issues.
    pub inner: Option<(String, String)>,
}

/// An issue of the form's preview (items 8 to 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    /// Its position, 1 for the first issue.
    pub position: i64,
    /// Its date, or the words for none.
    pub date: String,
    /// Its weekday's name, empty without a date.
    pub weekday: String,
    /// Its weekday, 0 for Sunday, for the weekday boxes; none without a date.
    pub weekday_index: Option<u8>,
    /// Its number.
    pub number: String,
    /// Whether it will not come out.
    pub irregular: bool,
    /// Whether it has a tick box: not the first issue, and not an irregular frequency
    /// (item 9).
    pub tickable: bool,
}

/// A weekday box of a daily serial's preview (item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekdayBox {
    /// 0 for Sunday.
    pub index: u8,
    /// The weekday's name.
    pub label: String,
    /// Whether every issue on that weekday will not come out.
    pub checked: bool,
}

/// The form's preview (items 8 to 12 and 23.9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubscriptionPreview {
    /// The issues, or none when the fields cannot predict yet.
    pub rows: Vec<PreviewRow>,
    /// What is missing before a preview, when the fields cannot predict yet.
    pub incomplete: Option<String>,
    /// The weekday boxes, for one issue a day.
    pub weekdays: Vec<WeekdayBox>,
    /// The irregular positions the preview has no box for, kept as they are.
    pub kept: Vec<String>,
    /// Whether irregular positions skip their numbers.
    pub skip_numbers: bool,
}

/// The Instance a subscription receives, as the form shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionInstance {
    /// Which Instance.
    pub id: i64,
    /// Its title.
    pub title: String,
    /// Its ISSNs, joined.
    pub issn: String,
}

/// The subscription form (item 23).
#[derive(Template)]
#[template(path = "staff_subscription_form.html")]
pub struct StaffSubscriptionForm<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// Fluent key of the heading.
    pub heading_key: &'static str,
    /// Where the form posts.
    pub action: String,
    /// Where "Cancel" goes.
    pub cancel: String,
    /// The address that chooses another Instance; none when editing.
    pub change_instance: Option<String>,
    /// The subscription a new one copies.
    pub copied_from: Option<i64>,
    /// The Instance.
    pub instance: SubscriptionInstance,
    /// The version read; 0 when new.
    pub row_version: i64,
    /// Refusals that belong to no field.
    pub refused: Vec<String>,
    /// Refusals by field name.
    pub errors: BTreeMap<&'static str, String>,
    /// The branches.
    pub branches: Vec<ContentChoice>,
    /// The shelving locations, by branch.
    pub sublocations: Vec<ChoiceGroup>,
    /// The collections, by branch.
    pub collections: Vec<ChoiceGroup>,
    /// Whether receiving adds Items.
    pub adds_items: bool,
    /// The circulation policies offered for new Items.
    pub item_policies: Vec<ContentChoice>,
    /// The circulation policies offered for previous issues.
    pub previous_policies: Vec<ContentChoice>,
    /// The vendors offered: the active ones, and the one chosen even when inactive
    /// (docs/specs/acquisitions/vendors.md, item 11).
    pub vendors: Vec<ContentChoice>,
    /// The call number, as typed.
    pub call_number: String,
    /// The OPAC note, as typed.
    pub note: String,
    /// The staff note, as typed.
    pub staff_note: String,
    /// Whether the history is kept by hand (history-and-alerts.md, item 2).
    pub manual_history: bool,
    /// Whether patrons may ask for new-issue alerts (history-and-alerts.md, item 18).
    pub offers_alerts: bool,
    /// The staff count of latest issues, as typed (history-and-alerts.md, item 5).
    pub staff_count: String,
    /// The OPAC count of latest issues, as typed.
    pub opac_count: String,
    /// The frequencies offered.
    pub frequencies: Vec<ContentChoice>,
    /// The patterns offered.
    pub patterns: Vec<ContentChoice>,
    /// The pattern the counters below belong to.
    pub counters_for: String,
    /// The counters of that pattern.
    pub counters: Vec<SubscriptionCounter>,
    /// The languages of the names.
    pub languages: Vec<ContentChoice>,
    /// The first issue's date, `yyyy-mm-dd`.
    pub first_issue: String,
    /// The start date.
    pub start: String,
    /// The length, as typed.
    pub length: String,
    /// What the length counts.
    pub length_units: Vec<ContentChoice>,
    /// The end date typed.
    pub end: String,
    /// The grace period in days, as typed.
    pub grace_days: String,
    /// The expected issue's date, when editing one that has it.
    pub expected_on: Option<String>,
    /// The preview and its tick boxes.
    pub preview: SubscriptionPreview,
}

/// An Instance the search found (item 23.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionChoice {
    /// The form for it.
    pub url: String,
    /// Its title.
    pub title: String,
    /// Its first contributor and date, joined.
    pub detail: String,
}

/// The choice of the Instance of a new subscription (item 23.2).
#[derive(Template)]
#[template(path = "staff_subscription_pick.html")]
pub struct StaffSubscriptionPick<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// What was typed.
    pub search: String,
    /// The subscription a new one copies.
    pub copied_from: Option<i64>,
    /// What it found.
    pub choices: Vec<SubscriptionChoice>,
}

impl StaffSubscriptionPick<'_> {
    /// Fluent key of the heading.
    const fn heading_key(&self) -> &'static str {
        if self.copied_from.is_some() {
            "subscription-copy"
        } else {
            "subscription-new"
        }
    }
}
