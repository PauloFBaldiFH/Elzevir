// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial subscriptions for the switch: the `subscription` table read and turned
//! into what the writer adds (docs/specs/serials/subscriptions.md, items 25 to 27).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::serial::frequency::{Count, FrequencyRule};
use elzevir_domain::serial::history::MAX_ISSUE_COUNT;
use elzevir_domain::serial::subscription::{
    LengthUnit, MAX_CALL_NUMBER_CHARS, MAX_NOTE_CHARS, Terms, TermsForm, TermsRefusal,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::super::dump::{Row, Table};
use super::super::{KohaPlan, date, number, text};
use super::{cut, integer};
use crate::subscriptions::{HistorySettings, SubscriptionLanguage};

pub(in crate::koha_migration) mod alerts;
pub(in crate::koha_migration) mod routing;

pub use alerts::{KohaAlert, KohaAlertRow};
pub use routing::{KohaRouting, KohaRoutingPlace, KohaRoutingRow, routing_order};

/// The letter Koha's own alerts use; another code has a text the library copies by hand
/// (docs/specs/serials/history-and-alerts.md, item 30).
const SERIAL_ALERT: &str = "SERIAL_ALERT";

/// The columns of `subscription` whose values Elzevir does not keep, in the order the
/// report lists them (item 26); a value counts when it is not empty and not 0.
const LEFT_OUT: [&str; 6] = [
    "cost",
    "aqbudgetid",
    "distributedto",
    "published_on_template",
    "preselect_issues_in_collections_table",
    "mana_id",
];

/// A row of `subscription` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaSubscriptionRow {
    /// `subscriptionid`, Koha's key.
    pub id: u64,
    /// `biblionumber`.
    pub biblionumber: Option<u64>,
    /// `branchcode`.
    pub branch: Option<String>,
    /// `location`, a `LOC` code.
    pub location: Option<String>,
    /// `ccode`, a `CCODE` code.
    pub collection: Option<String>,
    /// `serialsadditems`.
    pub adds_items: bool,
    /// `itemtype`, the item type of new Items.
    pub item_type: Option<String>,
    /// `previousitemtype`, the item type of previous issues.
    pub previous_type: Option<String>,
    /// `callnumber`.
    pub call_number: Option<String>,
    /// `notes`, shown in the OPAC.
    pub notes: Option<String>,
    /// `internalnotes`.
    pub internal_notes: Option<String>,
    /// `periodicity`, a frequency's `id`.
    pub frequency: Option<u64>,
    /// `numberpattern`, a pattern's `id`.
    pub pattern: Option<u64>,
    /// `locale`.
    pub locale: Option<String>,
    /// `lastvalue1` to `lastvalue3`; NULL is none.
    pub values: [Option<i64>; 3],
    /// `innerloop1` to `innerloop3`.
    pub inner: [Option<i64>; 3],
    /// `countissuesperunit`.
    pub in_unit: i64,
    /// `firstacquidate`.
    pub first_issue: Option<Date>,
    /// `startdate`.
    pub start: Option<Date>,
    /// `numberlength`, `weeklength` and `monthlength`.
    pub lengths: [i64; 3],
    /// `enddate`.
    pub end: Option<Date>,
    /// `graceperiod`.
    pub grace_days: i64,
    /// `irregularity`, as written.
    pub irregularity: Option<String>,
    /// `skip_serialseq`.
    pub skip_numbers: bool,
    /// `closed`.
    pub closed: bool,
    /// `reneweddate`, the day of its last renewal.
    pub renewed_on: Option<Date>,
    /// `aqbooksellerid`, its vendor.
    pub vendor: Option<u64>,
    /// `letter`, the code of the notice its alerts send; none sends no alert.
    pub letter: Option<String>,
    /// How it keeps and shows its history.
    pub history: KohaHistoryCells,
    /// The columns of [`LEFT_OUT`] that hold a value.
    pub left_out: Vec<&'static str>,
}

/// How a Koha subscription keeps and shows its history, as the dump has it
/// (docs/specs/serials/history-and-alerts.md, item 14).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaHistoryCells {
    /// `manualhistory`.
    pub manual: bool,
    /// `staffdisplaycount`, as written.
    pub staff_count: Option<String>,
    /// `opacdisplaycount`, as written.
    pub opac_count: Option<String>,
}

/// A Koha subscription, ready for the writer (item 25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSubscription {
    /// Koha's `subscriptionid`, kept at the edge.
    pub koha_id: u64,
    /// The record whose Instance it receives.
    pub biblionumber: u64,
    /// Koha's branch code; the writer finds the switched branch.
    pub branch: Option<String>,
    /// Koha's shelving location code, found among the branch's places.
    pub location: Option<String>,
    /// Koha's collection code, found among the branch's collections.
    pub collection: Option<String>,
    /// Whether receiving adds Items.
    pub adds_items: bool,
    /// Koha's item type of new Items; the writer finds the switched circulation policy.
    pub item_type: Option<String>,
    /// Koha's item type of previous issues, found the same way.
    pub previous_type: Option<String>,
    /// Koha's frequency `id`, switched before.
    pub frequency: u64,
    /// Koha's pattern `id`, switched before.
    pub pattern: u64,
    /// The language of the names.
    pub language: Option<SubscriptionLanguage>,
    /// The terms; `values` and `inner` are where the counters stand now.
    pub terms: Terms,
    /// Which issue of its unit the next one is.
    pub in_unit: Count,
    /// Whether it is closed.
    pub closed: bool,
    /// The day of its last renewal (docs/specs/serials/renewal-and-expiry.md, item 20).
    #[serde(default)]
    pub renewed_on: Option<Date>,
    /// Koha's vendor `id`, switched before (docs/specs/acquisitions/vendors.md, item 13).
    #[serde(default)]
    pub vendor: Option<u64>,
    /// How it keeps and shows its history (docs/specs/serials/history-and-alerts.md,
    /// item 14).
    #[serde(default)]
    pub history: HistorySettings,
    /// Koha's requests for its new issues, in Koha's order
    /// (docs/specs/serials/history-and-alerts.md, item 30).
    #[serde(default)]
    pub alerts: Vec<KohaAlert>,
    /// Its routing list and note (docs/specs/serials/routing-lists.md, item 20).
    #[serde(default)]
    pub routing: KohaRouting,
}

/// Why a Koha subscription does not come (item 25.3).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SubscriptionLeftOut {
    /// No record.
    NoRecord,
    /// No frequency, or one the switch does not bring.
    NoFrequency,
    /// No pattern, or one the switch does not bring.
    NoPattern,
    /// A rule of item 3 is broken.
    Rules(Vec<TermsRefusal>),
    /// `countissuesperunit` is outside 1 to 99.
    BadIssueOfUnit(i64),
}

/// What reading the subscriptions found, for the report (items 25 to 27).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubscriptionsRead {
    /// Subscriptions that do not come, by Koha number.
    pub refused: Vec<(u64, SubscriptionLeftOut)>,
    /// Koha's values the subscription does not keep, by Koha number (item 26).
    pub left_out: Vec<(u64, Vec<&'static str>)>,
    /// Parts of `irregularity` that are not positions, dropped (item 27).
    pub odd_irregularity: Vec<(u64, Vec<String>)>,
    /// Locales that are not one of Elzevir's languages, which became the library's.
    pub other_locales: Vec<(u64, String)>,
    /// Subscriptions whose end date differs from the one their length gives, kept as
    /// typed (item 25.2).
    pub typed_ends: usize,
    /// Notes and call numbers cut to the length Elzevir keeps.
    pub shortened: usize,
    /// Subscriptions with a count of issues to show over 100, which became 100, or not a
    /// whole number, which became the library's setting
    /// (docs/specs/serials/history-and-alerts.md, item 14).
    pub changed_counts: usize,
    /// Letters other than `SERIAL_ALERT`, by Koha number, whose text the library copies
    /// by hand (docs/specs/serials/history-and-alerts.md, item 30).
    pub other_letters: Vec<(u64, String)>,
    /// Alert requests read for subscriptions that come.
    pub alerts: usize,
    /// `alertid`s of the requests that do not come: another type, no patron, or a
    /// subscription that does not come (item 30).
    pub alerts_left: Vec<u64>,
    /// Places on routing lists read for subscriptions that come
    /// (docs/specs/serials/routing-lists.md, item 20).
    pub routing_places: usize,
    /// `routingid`s of the places that do not come: no patron, a subscription that does
    /// not come, or past the most patrons a list holds.
    pub routing_left: Vec<u64>,
}

/// Whether a cell holds a value worth listing: not empty, not 0, not a NULL date.
fn is_set(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0" && !value.starts_with("0000-00-00"))
}

/// Reads `subscription` into the plan (item 25).
pub(in crate::koha_migration) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables
        .get(&Table::Subscriptions)
        .map_or(&[][..], Vec::as_slice)
    {
        let Some(id) = number(text(row, "subscriptionid").as_deref()) else {
            continue;
        };
        let flag = |column: &str| integer(row, column).is_some_and(|value| value != 0);
        let day = |column: &str| date(text(row, column).as_deref());
        let slot = |prefix: &str| [1, 2, 3].map(|n| integer(row, &format!("{prefix}{n}")));
        plan.subscriptions.push(KohaSubscriptionRow {
            id,
            biblionumber: number(text(row, "biblionumber").as_deref()),
            branch: text(row, "branchcode"),
            location: text(row, "location"),
            collection: text(row, "ccode"),
            adds_items: flag("serialsadditems"),
            item_type: text(row, "itemtype"),
            previous_type: text(row, "previousitemtype"),
            call_number: text(row, "callnumber"),
            notes: text(row, "notes"),
            internal_notes: text(row, "internalnotes"),
            frequency: number(text(row, "periodicity").as_deref()),
            pattern: number(text(row, "numberpattern").as_deref()),
            locale: text(row, "locale"),
            values: slot("lastvalue"),
            inner: slot("innerloop"),
            // Koha's column defaults to 1.
            in_unit: integer(row, "countissuesperunit").unwrap_or(1),
            first_issue: day("firstacquidate"),
            start: day("startdate"),
            lengths: ["numberlength", "weeklength", "monthlength"]
                .map(|column| integer(row, column).unwrap_or(0)),
            end: day("enddate"),
            grace_days: integer(row, "graceperiod").unwrap_or(0),
            irregularity: text(row, "irregularity"),
            skip_numbers: flag("skip_serialseq"),
            closed: flag("closed"),
            renewed_on: day("reneweddate"),
            vendor: number(text(row, "aqbooksellerid").as_deref()),
            letter: text(row, "letter"),
            history: KohaHistoryCells {
                manual: flag("manualhistory"),
                staff_count: text(row, "staffdisplaycount"),
                opac_count: text(row, "opacdisplaycount"),
            },
            left_out: LEFT_OUT
                .into_iter()
                .filter(|column| is_set(row, column))
                .collect(),
        });
    }
}

/// The length Koha's columns give: the first above 0 of issues, weeks and months, the
/// order Koha's `GetExpirationDate` reads them in.
fn length(lengths: [i64; 3]) -> Option<(LengthUnit, i64)> {
    [LengthUnit::Issues, LengthUnit::Weeks, LengthUnit::Months]
        .into_iter()
        .zip(lengths)
        .find(|(_, count)| *count > 0)
}

/// The positions of `irregularity`, and the parts that are not one (item 27).
fn irregular_positions(irregularity: Option<&str>) -> (BTreeSet<i64>, Vec<String>) {
    let mut positions = BTreeSet::new();
    let mut odd = Vec::new();
    for part in irregularity.unwrap_or_default().split(';') {
        let part = part.trim();
        match part.parse::<i64>() {
            Ok(position) if position > 0 => {
                positions.insert(position);
            }
            _ if part.is_empty() => {}
            _ => odd.push(part.to_owned()),
        }
    }
    (positions, odd)
}

/// The language of a Koha `locale`: `en` and its regional forms, and `pt-BR`
/// (item 27).
fn language(locale: &str) -> Option<SubscriptionLanguage> {
    let lower = locale.to_ascii_lowercase();
    if lower == "en" || lower.starts_with("en-") || lower.starts_with("en_") {
        Some(SubscriptionLanguage::English)
    } else if lower == "pt-br" || lower == "pt_br" {
        Some(SubscriptionLanguage::Portuguese)
    } else {
        None
    }
}

/// `value` cut to `most` characters; counts a cut in `shortened`.
fn kept(value: Option<&String>, most: usize, shortened: &mut bool) -> Option<String> {
    value.map(|value| {
        let (kept, was_cut) = cut(value, most);
        *shortened |= was_cut;
        kept
    })
}

/// A Koha count of issues to show: 0 or none uses the library's setting, as Koha treats a
/// false value; one over [`MAX_ISSUE_COUNT`] becomes it. A count that is not a whole
/// number from 0 up also uses the setting. Both changes are marked in `changed`
/// (docs/specs/serials/history-and-alerts.md, item 14).
fn issue_count(value: Option<&str>, changed: &mut bool) -> Option<u8> {
    let Ok(count) = value?.parse::<u64>() else {
        *changed = true;
        return None;
    };
    if count == 0 {
        return None;
    }
    let most = MAX_ISSUE_COUNT;
    match u8::try_from(count) {
        Ok(count) if count <= most => Some(count),
        _ => {
            *changed = true;
            Some(most)
        }
    }
}

impl KohaPlan {
    /// The rules of the frequencies the switch brings, by Koha `id`.
    fn frequency_rules(&self) -> BTreeMap<u64, FrequencyRule> {
        self.serial_frequencies
            .iter()
            .filter_map(|row| {
                FrequencyRule::from_koha(
                    row.unit.as_deref(),
                    row.issues_per_unit,
                    row.units_per_issue,
                )
                .ok()
                .map(|rule| (row.id, rule))
            })
            .collect()
    }

    /// The subscriptions that come, by Koha number, and what the report says about them
    /// (items 25 to 27).
    #[must_use]
    pub fn subscriptions_batch(&self) -> (Vec<KohaSubscription>, SubscriptionsRead) {
        let rules = self.frequency_rules();
        let patterns: BTreeSet<u64> = self.serial_patterns.iter().map(|row| row.id).collect();
        let mut read = SubscriptionsRead::default();
        let mut batch = Vec::new();
        let mut rows: Vec<_> = self.subscriptions.iter().collect();
        rows.sort_by_key(|row| row.id);
        for row in rows {
            if !row.left_out.is_empty() {
                read.left_out.push((row.id, row.left_out.clone()));
            }
            match subscription(row, &rules, &patterns, &mut read) {
                Ok(subscription) => batch.push(subscription),
                Err(why) => read.refused.push((row.id, why)),
            }
        }
        let coming = batch
            .iter()
            .map(|subscription| subscription.koha_id)
            .collect();
        let (mut alerts, left) = alerts::by_subscription(&self.serial_alerts, &coming);
        for subscription in &mut batch {
            subscription.alerts = alerts.remove(&subscription.koha_id).unwrap_or_default();
            read.alerts += subscription.alerts.len();
        }
        read.alerts_left = left;
        let mut routing = routing::by_subscription(&self.routing_lists, &self.serials, &coming);
        for subscription in &mut batch {
            subscription.routing = routing
                .lists
                .remove(&subscription.koha_id)
                .unwrap_or_default();
            read.routing_places += subscription.routing.places.len();
        }
        read.routing_left = routing.left;
        read.shortened += routing.shortened;
        (batch, read)
    }
}

/// What a Koha subscription becomes, or why it does not come (item 25).
fn subscription(
    row: &KohaSubscriptionRow,
    rules: &BTreeMap<u64, FrequencyRule>,
    patterns: &BTreeSet<u64>,
    read: &mut SubscriptionsRead,
) -> Result<KohaSubscription, SubscriptionLeftOut> {
    let biblionumber = row.biblionumber.ok_or(SubscriptionLeftOut::NoRecord)?;
    let (frequency, rule) = row
        .frequency
        .and_then(|id| rules.get(&id).map(|rule| (id, *rule)))
        .ok_or(SubscriptionLeftOut::NoFrequency)?;
    let pattern = row
        .pattern
        .filter(|id| patterns.contains(id))
        .ok_or(SubscriptionLeftOut::NoPattern)?;
    let in_unit =
        Count::new(row.in_unit).ok_or(SubscriptionLeftOut::BadIssueOfUnit(row.in_unit))?;
    let (irregular, odd) = irregular_positions(row.irregularity.as_deref());
    let mut shortened = false;
    let form = TermsForm {
        first_issue: row.first_issue,
        start: row.start,
        length: length(row.lengths),
        end: None,
        grace_days: row.grace_days,
        irregular,
        skip_numbers: row.skip_numbers,
        values: row.values.map(|value| value.unwrap_or(0)),
        inner: row.inner.map(|value| value.unwrap_or(0)),
        call_number: kept(
            row.call_number.as_ref(),
            MAX_CALL_NUMBER_CHARS,
            &mut shortened,
        ),
        note: kept(row.notes.as_ref(), MAX_NOTE_CHARS, &mut shortened),
        staff_note: kept(row.internal_notes.as_ref(), MAX_NOTE_CHARS, &mut shortened),
    };
    // Koha's end date stays as typed when the length does not give it (item 25.2).
    let mut terms = match form.clone().check(rule) {
        Ok(terms) => terms,
        Err(_) => TermsForm {
            end: row.end,
            ..form.clone()
        }
        .check(rule)
        .map_err(SubscriptionLeftOut::Rules)?,
    };
    if row.end.is_some() && terms.end_date(rule) != row.end {
        terms = TermsForm {
            end: row.end,
            ..form
        }
        .check(rule)
        .map_err(SubscriptionLeftOut::Rules)?;
        read.typed_ends += 1;
    }
    read.shortened += usize::from(shortened);
    if !odd.is_empty() {
        read.odd_irregularity.push((row.id, odd));
    }
    let mut changed = false;
    let history = HistorySettings {
        manual: row.history.manual,
        staff_count: issue_count(row.history.staff_count.as_deref(), &mut changed),
        opac_count: issue_count(row.history.opac_count.as_deref(), &mut changed),
        // Koha sends alerts when a letter is named (history-and-alerts.md, item 30).
        offers_alerts: row.letter.is_some(),
    };
    if let Some(letter) = row.letter.as_ref().filter(|code| *code != SERIAL_ALERT) {
        read.other_letters.push((row.id, letter.clone()));
    }
    read.changed_counts += usize::from(changed);
    let locale = row.locale.as_deref().unwrap_or_default();
    let language = language(locale);
    if language.is_none() && !locale.is_empty() {
        read.other_locales.push((row.id, locale.to_owned()));
    }
    Ok(KohaSubscription {
        koha_id: row.id,
        biblionumber,
        branch: row.branch.clone(),
        location: row.location.clone(),
        collection: row.collection.clone(),
        adds_items: row.adds_items,
        item_type: row.item_type.clone(),
        previous_type: row.previous_type.clone(),
        frequency,
        pattern,
        language,
        terms,
        in_unit,
        closed: row.closed,
        renewed_on: row.renewed_on,
        vendor: row.vendor,
        history,
        alerts: Vec::new(),
        routing: KohaRouting::default(),
    })
}

#[cfg(test)]
mod tests;
