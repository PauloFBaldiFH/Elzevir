// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial issues for the switch: `serial`, `serialitems` and the received and
//! missing lists of `subscriptionhistory`, read and grouped by subscription
//! (docs/specs/serials/receiving.md, item 24).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::serial::receiving::{IssueState, MAX_NUMBER_CHARS, MAX_PUBLISHED_ON_CHARS};
use elzevir_domain::serial::subscription::MAX_NOTE_CHARS;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::super::dump::{Row, Table};
use super::super::{KohaPlan, date, number, text};
use super::{cut, integer};

/// Koha's state 6, which deletes the issue rather than naming a state.
const DELETED: i64 = 6;

/// A row of `serial` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaSerialRow {
    /// `serialid`, Koha's key.
    pub id: u64,
    /// `subscriptionid`.
    pub subscription: Option<u64>,
    /// `serialseq`, the number as Koha shows it.
    pub number: Option<String>,
    /// `serialseq_x` to `serialseq_z`, as written.
    pub counters: [Option<String>; 3],
    /// `status`.
    pub status: Option<i64>,
    /// `planneddate`.
    pub planned: Option<Date>,
    /// `publisheddate`.
    pub published: Option<Date>,
    /// `publisheddatetext`.
    pub published_on: Option<String>,
    /// `notes`.
    pub note: Option<String>,
    /// `claimdate`.
    pub claimed_on: Option<Date>,
    /// `claims_count`.
    pub claims: i64,
    /// Whether `routingnotes` holds a value (task 10.7).
    pub routing_note: bool,
}

/// A row of `subscriptionhistory` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaHistoryRow {
    /// `subscriptionid`.
    pub subscription: u64,
    /// `recievedlist`, trimmed.
    pub received: String,
    /// `missinglist`, trimmed.
    pub missing: String,
    /// `histstartdate`.
    pub start: Option<Date>,
    /// `histenddate`.
    pub end: Option<Date>,
    /// `opacnote`, trimmed.
    pub public_note: Option<String>,
    /// `librariannote`, trimmed.
    pub staff_note: Option<String>,
}

/// A row of `serialitems`: an Item of an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KohaSerialItemRow {
    /// `itemnumber`.
    pub item: u64,
    /// `serialid`.
    pub serial: u64,
}

/// A Koha issue, ready for the writer (item 24.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaIssue {
    /// Koha's `serialid`, kept at the edge.
    pub koha_id: u64,
    /// Its state.
    pub state: IssueState,
    /// Its number as Koha showed it, stored as typed; none leaves it to the pattern.
    pub number: Option<String>,
    /// Its counters' values.
    pub values: [i64; 3],
    /// Its planned date.
    pub planned: Option<Date>,
    /// Its published date.
    pub published: Option<Date>,
    /// Its "published on" text.
    pub published_on: Option<String>,
    /// Its note.
    pub note: Option<String>,
    /// How many times it was claimed.
    pub claims: u32,
    /// The day of its last claim.
    pub claimed_on: Option<Date>,
    /// The `itemnumber`s of its Items (item 24.3).
    pub items: Vec<u64>,
}

/// The issues of one Koha subscription and its lists, ready for the writer (item 24).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaIssues {
    /// Koha's `subscriptionid`, switched before.
    pub subscription: u64,
    /// Its issues, in the order Koha made them.
    pub issues: Vec<KohaIssue>,
    /// The received list, as Koha wrote it.
    pub received: String,
    /// The missing list, as Koha wrote it.
    pub missing: String,
    /// The history's dates and notes (docs/specs/serials/history-and-alerts.md, item 14).
    #[serde(default)]
    pub history: KohaHistoryExtras,
}

/// The dates and notes of a Koha subscription's history, the notes cut to the length
/// Elzevir keeps (docs/specs/serials/history-and-alerts.md, item 14).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHistoryExtras {
    /// `histstartdate`.
    pub start: Option<Date>,
    /// `histenddate`.
    pub end: Option<Date>,
    /// `opacnote`.
    pub public_note: Option<String>,
    /// `librariannote`.
    pub staff_note: Option<String>,
}

impl KohaHistoryExtras {
    /// Whether it holds anything to write.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// Why a Koha issue does not come (item 24.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IssueLeftOut {
    /// Its subscription is not in the dump.
    NoSubscription,
    /// Koha's state 6, deleted.
    Deleted,
    /// A state Koha does not have.
    UnknownState(i64),
    /// An expected issue other than the one Koha made last.
    ExtraExpected,
}

/// What reading the issues found, for the report (item 24.6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssuesRead {
    /// Issues that do not come, by `serialid`.
    pub left_out: Vec<(u64, IssueLeftOut)>,
    /// Issues with a counter that is not a whole number, read as 0.
    pub odd_counters: usize,
    /// Issues with a number, text or note cut to the length Elzevir keeps.
    pub shortened: usize,
    /// Issues with an empty `serialseq`, numbered by the pattern.
    pub unnumbered: usize,
    /// Issues with routing notes, which come with task 10.7, by `serialid`.
    pub routing_notes: Vec<u64>,
    /// Histories with a note cut to the length Elzevir keeps
    /// (docs/specs/serials/history-and-alerts.md, item 14).
    pub shortened_notes: usize,
    /// Items linked to an issue that does not come, by `itemnumber`.
    pub unlinked_items: Vec<u64>,
}

/// Reads `serial`, `serialitems` and `subscriptionhistory` into the plan (item 24).
pub(in crate::koha_migration) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    for row in rows(Table::Serials) {
        let Some(id) = number(text(row, "serialid").as_deref()) else {
            continue;
        };
        let day = |column: &str| date(text(row, column).as_deref());
        plan.serials.push(KohaSerialRow {
            id,
            subscription: number(text(row, "subscriptionid").as_deref()),
            number: text(row, "serialseq"),
            counters: ["serialseq_x", "serialseq_y", "serialseq_z"].map(|column| text(row, column)),
            status: integer(row, "status"),
            planned: day("planneddate"),
            published: day("publisheddate"),
            published_on: text(row, "publisheddatetext"),
            note: text(row, "notes"),
            claimed_on: day("claimdate"),
            claims: integer(row, "claims_count").unwrap_or(0),
            routing_note: text(row, "routingnotes").is_some(),
        });
    }
    for row in rows(Table::SerialItems) {
        let item = number(text(row, "itemnumber").as_deref());
        let serial = number(text(row, "serialid").as_deref());
        if let (Some(item), Some(serial)) = (item, serial) {
            plan.serial_items.push(KohaSerialItemRow { item, serial });
        }
    }
    for row in rows(Table::SubscriptionHistories) {
        let Some(subscription) = number(text(row, "subscriptionid").as_deref()) else {
            continue;
        };
        plan.subscription_histories.push(KohaHistoryRow {
            subscription,
            received: text(row, "recievedlist").unwrap_or_default(),
            missing: text(row, "missinglist").unwrap_or_default(),
            start: date(text(row, "histstartdate").as_deref()),
            end: date(text(row, "histenddate").as_deref()),
            public_note: text(row, "opacnote"),
            staff_note: text(row, "librariannote"),
        });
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

/// A counter's value: 0 when empty, as Koha leaves the counters a pattern does not use,
/// else a whole number, or 0 with `odd` set.
fn counter(value: Option<&String>, odd: &mut bool) -> i64 {
    let Some(value) = value else { return 0 };
    value.parse().unwrap_or_else(|_| {
        *odd = true;
        0
    })
}

impl KohaPlan {
    /// The issues that come, grouped by Koha subscription with its lists, and what the
    /// report says about them (item 24).
    #[must_use]
    pub fn issues_batch(&self) -> (Vec<KohaIssues>, IssuesRead) {
        let mut read = IssuesRead::default();
        let subscriptions: BTreeSet<u64> = self.subscriptions.iter().map(|row| row.id).collect();
        let mut rows: Vec<&KohaSerialRow> = self.serials.iter().collect();
        rows.sort_by_key(|row| row.id);
        let last_expected = last_expected(&rows);
        let mut items: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for link in &self.serial_items {
            items.entry(link.serial).or_default().push(link.item);
        }
        let mut groups: BTreeMap<u64, KohaIssues> = BTreeMap::new();
        for row in rows {
            let Some(subscription) = row.subscription.filter(|id| subscriptions.contains(id))
            else {
                read.left_out.push((row.id, IssueLeftOut::NoSubscription));
                continue;
            };
            let last = last_expected.get(&subscription) == Some(&row.id);
            match state_of(row, last) {
                Ok(state) => {
                    let linked = items.remove(&row.id).unwrap_or_default();
                    let issue = issue(row, state, linked, &mut read);
                    group(&mut groups, subscription).issues.push(issue);
                }
                Err(why) => read.left_out.push((row.id, why)),
            }
        }
        read.unlinked_items = items.into_values().flatten().collect();
        read.unlinked_items.sort_unstable();
        for history in &self.subscription_histories {
            if !subscriptions.contains(&history.subscription) {
                continue;
            }
            // A subscription with a history but no issue still brings its lists.
            let group = group(&mut groups, history.subscription);
            group.received.clone_from(&history.received);
            group.missing.clone_from(&history.missing);
            let mut shortened = false;
            group.history = KohaHistoryExtras {
                start: history.start,
                end: history.end,
                public_note: kept(history.public_note.as_ref(), MAX_NOTE_CHARS, &mut shortened),
                staff_note: kept(history.staff_note.as_ref(), MAX_NOTE_CHARS, &mut shortened),
            };
            read.shortened_notes += usize::from(shortened);
        }
        (groups.into_values().collect(), read)
    }
}

/// The group of `subscription`, made empty when it is new.
fn group(groups: &mut BTreeMap<u64, KohaIssues>, subscription: u64) -> &mut KohaIssues {
    groups.entry(subscription).or_insert_with(|| KohaIssues {
        subscription,
        issues: Vec::new(),
        received: String::new(),
        missing: String::new(),
        history: KohaHistoryExtras::default(),
    })
}

/// The state a Koha issue comes in, or why it does not come (item 24.2); `last` says
/// whether it is the expected issue Koha made last for its subscription.
fn state_of(row: &KohaSerialRow, last: bool) -> Result<IssueState, IssueLeftOut> {
    let status = row.status.unwrap_or(0);
    if status == DELETED {
        return Err(IssueLeftOut::Deleted);
    }
    match IssueState::from_koha_code(status) {
        None => Err(IssueLeftOut::UnknownState(status)),
        Some(IssueState::Expected) if !last => Err(IssueLeftOut::ExtraExpected),
        Some(state) => Ok(state),
    }
}

/// The expected issue Koha made last for each subscription (item 24.2).
fn last_expected(rows: &[&KohaSerialRow]) -> BTreeMap<u64, u64> {
    rows.iter()
        .filter(|row| row.status == Some(i64::from(IssueState::Expected.koha_code())))
        .filter_map(|row| row.subscription.map(|subscription| (subscription, row.id)))
        .collect()
}

/// What a Koha issue becomes (item 24.1).
fn issue(
    row: &KohaSerialRow,
    state: IssueState,
    items: Vec<u64>,
    read: &mut IssuesRead,
) -> KohaIssue {
    let mut odd = false;
    let values =
        [0, 1, 2].map(|slot| counter(row.counters.get(slot).and_then(Option::as_ref), &mut odd));
    read.odd_counters += usize::from(odd);
    read.unnumbered += usize::from(row.number.is_none());
    if row.routing_note {
        read.routing_notes.push(row.id);
    }
    let mut shortened = false;
    let issue = KohaIssue {
        koha_id: row.id,
        state,
        number: kept(row.number.as_ref(), MAX_NUMBER_CHARS, &mut shortened),
        values,
        planned: row.planned,
        published: row.published,
        published_on: kept(
            row.published_on.as_ref(),
            MAX_PUBLISHED_ON_CHARS,
            &mut shortened,
        ),
        note: kept(row.note.as_ref(), MAX_NOTE_CHARS, &mut shortened),
        claims: u32::try_from(row.claims).unwrap_or(0),
        claimed_on: row.claimed_on,
        items,
    };
    read.shortened += usize::from(shortened);
    issue
}

#[cfg(test)]
mod tests;
