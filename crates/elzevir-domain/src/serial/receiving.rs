// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving a subscription's issues: their states, the received and missing lists, and
//! the next expected issue (docs/specs/serials/receiving.md, items 1 to 21).

use std::collections::BTreeMap;

use jiff::civil::Date;

use super::frequency::Count;
use super::numbering::NumberingPattern;
use super::prediction::{IssueDate, Schedule};
use super::subscription::MAX_NOTE_CHARS;

/// Most characters of an issue's number (item 5.1; Koha: `serialseq`).
pub const MAX_NUMBER_CHARS: usize = 255;
/// Most characters of a "published on" text (items 5.2 and 18).
pub const MAX_PUBLISHED_ON_CHARS: usize = 255;
/// Most issues a change may skip, and most issues "generate next" may receive at once
/// (items 10 and 15).
pub const MAX_SKIPPED: u8 = 99;
/// Most copies an arrived issue adds (item 22).
pub const MAX_COPIES: u16 = 1_000;

/// An issue's state (item 2), with Koha's code kept at the edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum IssueState {
    /// The one issue the subscription waits for.
    Expected,
    /// Received.
    Arrived,
    /// Lent out.
    Circulating,
    /// Sent to the bindery.
    OutForBinding,
    /// Bound.
    Bound,
    /// Past its date plus the grace period.
    Late,
    /// Missing, for a reason of [`Missing`].
    Missing(Missing),
    /// Never published.
    NotIssued,
    /// Claimed from the vendor (task 10.4).
    Claimed,
    /// Stopped (task 10.6).
    Stopped,
}

/// Why an issue is missing (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Missing {
    /// No reason given.
    Plain,
    /// Never received.
    NeverReceived,
    /// Sold out.
    SoldOut,
    /// Damaged.
    Damaged,
    /// Lost.
    Lost,
}

impl IssueState {
    /// Every state, in the order Koha's form lists them.
    pub const ALL: [Self; 14] = [
        Self::Expected,
        Self::Arrived,
        Self::Circulating,
        Self::OutForBinding,
        Self::Bound,
        Self::Late,
        Self::Missing(Missing::Plain),
        Self::Missing(Missing::NeverReceived),
        Self::Missing(Missing::SoldOut),
        Self::Missing(Missing::Damaged),
        Self::Missing(Missing::Lost),
        Self::Claimed,
        Self::NotIssued,
        Self::Stopped,
    ];

    /// The number a report has for it.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Expected => 1,
            Self::Arrived => 2,
            Self::Circulating => 3,
            Self::OutForBinding => 4,
            Self::Bound => 5,
            Self::Late => 6,
            Self::Missing(Missing::Plain) => 7,
            Self::Missing(Missing::NeverReceived) => 8,
            Self::Missing(Missing::SoldOut) => 9,
            Self::Missing(Missing::Damaged) => 10,
            Self::Missing(Missing::Lost) => 11,
            Self::Claimed => 12,
            Self::NotIssued => 13,
            Self::Stopped => 14,
        }
    }

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::OutForBinding => "out-for-binding",
            Self::Missing(Missing::NeverReceived) => "missing-never-received",
            Self::Missing(Missing::SoldOut) => "missing-sold-out",
            Self::Missing(Missing::Damaged) => "missing-damaged",
            Self::Missing(Missing::Lost) => "missing-lost",
            Self::NotIssued => "not-issued",
            state => state.as_str(),
        }
    }

    /// The state as stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Expected => "expected",
            Self::Arrived => "arrived",
            Self::Circulating => "circulating",
            Self::OutForBinding => "out_for_binding",
            Self::Bound => "bound",
            Self::Late => "late",
            Self::Missing(Missing::Plain) => "missing",
            Self::Missing(Missing::NeverReceived) => "missing_never_received",
            Self::Missing(Missing::SoldOut) => "missing_sold_out",
            Self::Missing(Missing::Damaged) => "missing_damaged",
            Self::Missing(Missing::Lost) => "missing_lost",
            Self::NotIssued => "not_issued",
            Self::Claimed => "claimed",
            Self::Stopped => "stopped",
        }
    }

    /// The state stored as `text`.
    #[must_use]
    pub fn from_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }

    /// Koha's code for the state (Koha: `serial.status`).
    #[must_use]
    pub const fn koha_code(self) -> u8 {
        match self {
            Self::Expected => 1,
            Self::Arrived => 2,
            Self::Circulating => 21,
            Self::OutForBinding => 22,
            Self::Bound => 23,
            Self::Late => 3,
            Self::Missing(Missing::Plain) => 4,
            Self::Missing(Missing::NeverReceived) => 41,
            Self::Missing(Missing::SoldOut) => 42,
            Self::Missing(Missing::Damaged) => 43,
            Self::Missing(Missing::Lost) => 44,
            Self::NotIssued => 5,
            Self::Claimed => 7,
            Self::Stopped => 8,
        }
    }

    /// The state of Koha's code, if it is one; 6 ("delete") is not a state.
    #[must_use]
    pub fn from_koha_code(code: i64) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|state| i64::from(state.koha_code()) == code)
    }

    /// Whether staff may choose the state for an issue now in `current` (item 3): the
    /// shelf states only for an issue that is not the expected one.
    #[must_use]
    pub const fn offered_from(self, current: Self) -> bool {
        !matches!(
            (self, current),
            (
                Self::Circulating | Self::OutForBinding | Self::Bound,
                Self::Expected
            )
        )
    }

    /// Whether the library has an issue in the state, at hand, on loan or with the binder.
    #[must_use]
    pub const fn is_held(self) -> bool {
        matches!(
            self,
            Self::Arrived | Self::Circulating | Self::OutForBinding | Self::Bound
        )
    }

    /// Whether the state takes an issue off the missing list (item 9.2).
    const fn clears_missing(self) -> bool {
        matches!(
            self,
            Self::Expected | Self::Arrived | Self::Late | Self::Claimed
        )
    }
}

/// The received and missing lists of a subscription (item 9; Koha:
/// `subscriptionhistory.recievedlist` and `missinglist`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryLists {
    /// The numbers received, separated by `; `.
    pub received: String,
    /// The numbers missing or not issued, separated by `; `.
    pub missing: String,
}

impl HistoryLists {
    /// The lists after an issue numbered `number` changes from `old` to `new` (items 9
    /// and 11).
    ///
    /// Koha: `C4::Serials::ModSerialStatus` (the history part)
    #[must_use]
    pub fn after_change(mut self, number: &str, old: IssueState, new: IssueState) -> Self {
        let arrived = IssueState::Arrived;
        if new == arrived || (old == arrived && new != arrived) {
            self.received = add_entry(self.received, number);
        }
        if new.clears_missing() {
            self.missing = remove_entries(&self.missing, number);
        }
        if matches!(new, IssueState::Missing(_)) {
            self.missing = add_entry(self.missing, number);
        }
        if new == IssueState::NotIssued && !has_entry(&self.missing, number) {
            self.missing.push_str("; not issued ");
            self.missing.push_str(number);
        }
        self.strip_leading()
    }

    /// The lists after staff correct the number of an issue the library has, from `old` to `new`
    /// (item 9.7): the received list says the new number where it said the old one.
    #[must_use]
    pub fn renumbered(mut self, old: &str, new: &str) -> Self {
        if !has_entry(&self.received, new) {
            let entries: Vec<&str> = self
                .received
                .split(';')
                .map(|entry| {
                    if entry.trim() == old {
                        new
                    } else {
                        entry.trim()
                    }
                })
                .collect();
            self.received = entries.join("; ");
        }
        self
    }

    /// The lists after an unexpected issue numbered `number` is added in `state` (item
    /// 12).
    ///
    /// Koha: `C4::Serials::NewIssue`
    #[must_use]
    pub fn after_new_issue(mut self, number: &str, state: IssueState) -> Self {
        // Koha tests `index($list, $number) > 0`: a number found only at the very start
        // of the list counts as absent.
        let found_after_start = |list: &str| list.find(number).is_some_and(|at| at > 0);
        if state == IssueState::Arrived && !found_after_start(&self.received) {
            self.received.push_str("; ");
            self.received.push_str(number);
        }
        if matches!(state, IssueState::Missing(_)) && !found_after_start(&self.missing) {
            self.missing.push_str("; ");
            self.missing.push_str(number);
        }
        self.strip_leading()
    }

    /// The lists after the issue numbered `number` is deleted (item 13): the first
    /// occurrence of the number as a whole word goes from each list, the separators
    /// stay.
    ///
    /// Koha: `C4::Serials::DelIssue`
    #[must_use]
    pub fn after_delete(self, number: &str) -> Self {
        Self {
            received: remove_word(&self.received, number),
            missing: remove_word(&self.missing, number),
        }
    }

    fn strip_leading(mut self) -> Self {
        for list in [&mut self.received, &mut self.missing] {
            if let Some(rest) = list.strip_prefix("; ") {
                *list = rest.to_owned();
            }
        }
        self
    }
}

/// The numbers of the received list the library still has (item 9.6): an entry leaves when the
/// subscription has an issue of that number and none of them is here. The entries no issue
/// answers for, from before the system or typed by staff, stay as written.
#[must_use]
pub fn still_held<'a, I>(received: &str, issues: I) -> String
where
    I: IntoIterator<Item = (&'a str, IssueState)>,
{
    let mut here: BTreeMap<&str, bool> = BTreeMap::new();
    for (number, state) in issues {
        let held = here.entry(number).or_default();
        *held = *held || state.is_held();
    }
    received
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && here.get(entry).copied() != Some(false))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Whether `list` has an entry equal to `number`, spaces at its start ignored (item 11).
///
/// Koha: `C4::Serials::_handle_seqno` (`CHECK`)
#[must_use]
pub fn has_entry(list: &str, number: &str) -> bool {
    list.split(';').any(|entry| entry.trim_start() == number)
}

/// `list` with `; number` added unless it has the entry already.
///
/// Koha: `C4::Serials::_handle_seqno` (`ADD`)
fn add_entry(mut list: String, number: &str) -> String {
    if !has_entry(&list, number) {
        list.push_str("; ");
        list.push_str(number);
    }
    list
}

/// `list` without its entries equal to `number`, with or without `not issued ` before
/// it, each with the separator before it; the first entry leaves its separator after it,
/// as Koha's substitution does.
///
/// Koha: `C4::Serials::_handle_seqno` (`REMOVE`)
fn remove_entries(list: &str, number: &str) -> String {
    let matches = |entry: &str| {
        let entry = entry.trim_start();
        entry == number || entry.strip_prefix("not issued ") == Some(number)
    };
    let mut kept = String::with_capacity(list.len());
    for (index, entry) in list.split(';').enumerate() {
        let removed = matches(entry);
        if index > 0 && !removed {
            kept.push(';');
        }
        if !removed {
            kept.push_str(entry);
        }
    }
    kept
}

/// `list` without the first occurrence of `number` that starts and ends at a word
/// boundary, as Perl's `\b` sees one (item 13).
fn remove_word(list: &str, number: &str) -> String {
    if number.is_empty() {
        return list.to_owned();
    }
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let boundary = |before: Option<char>, after: Option<char>| word(before) != word(after);
    let found = list.match_indices(number).find(|(at, _)| {
        let before = list.get(..*at).and_then(|head| head.chars().next_back());
        let end = at + number.len();
        let after = list.get(end..).and_then(|tail| tail.chars().next());
        boundary(before, number.chars().next()) && boundary(number.chars().next_back(), after)
    });
    match found {
        Some((at, _)) => {
            let mut kept = list.to_owned();
            kept.replace_range(at..at + number.len(), "");
            kept
        }
        None => list.to_owned(),
    }
}

/// Why a change to an issue is refused (item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChangeRefusal {
    /// The number is empty or too long.
    #[error("an issue's number needs 1 to {MAX_NUMBER_CHARS} characters")]
    BadNumber,
    /// The "published on" text is too long.
    #[error("the \"published on\" text has at most {MAX_PUBLISHED_ON_CHARS} characters")]
    PublishedOnTooLong,
    /// The note is too long.
    #[error("the note has at most {MAX_NOTE_CHARS} characters")]
    NoteTooLong,
    /// The expected issue leaves that state without a published date, which the next
    /// date is counted from.
    #[error("the expected issue needs its published date")]
    NoPublishedDate,
    /// The state is not offered for the issue (item 3).
    #[error("this state is not offered for the expected issue")]
    StateNotOffered,
}

impl ChangeRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadNumber => "issue-bad-number",
            Self::PublishedOnTooLong => "issue-published-on-too-long",
            Self::NoteTooLong => "issue-note-too-long",
            Self::NoPublishedDate => "issue-no-published-date",
            Self::StateNotOffered => "issue-state-not-offered",
        }
    }
}

/// What staff send for one issue (item 4).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IssueEdit {
    /// The number, as typed.
    pub number: String,
    /// The planned date.
    pub planned: Option<Date>,
    /// The published date.
    pub published: Option<Date>,
    /// The "published on" text.
    pub published_on: Option<String>,
    /// The note.
    pub note: Option<String>,
    /// The new state.
    pub state: IssueState,
}

impl IssueEdit {
    /// Every reason to refuse the edit of an issue now in `current` (item 5), when the
    /// frequency predicts dates (`dated`).
    #[must_use]
    pub fn refusals(&self, current: IssueState, dated: bool) -> Vec<ChangeRefusal> {
        let chars = |text: &Option<String>| text.as_deref().map_or(0, |text| text.chars().count());
        let mut refusals = Vec::new();
        let number = self.number.chars().count();
        if self.number.trim().is_empty() || number > MAX_NUMBER_CHARS {
            refusals.push(ChangeRefusal::BadNumber);
        }
        if chars(&self.published_on) > MAX_PUBLISHED_ON_CHARS {
            refusals.push(ChangeRefusal::PublishedOnTooLong);
        }
        if chars(&self.note) > MAX_NOTE_CHARS {
            refusals.push(ChangeRefusal::NoteTooLong);
        }
        if !self.state.offered_from(current) {
            refusals.push(ChangeRefusal::StateNotOffered);
        }
        if dated
            && current == IssueState::Expected
            && self.state != IssueState::Expected
            && self.published.is_none()
        {
            refusals.push(ChangeRefusal::NoPublishedDate);
        }
        refusals
    }
}

/// Whether a change makes the next expected issue (item 8): the issue was the expected
/// one, leaves that state, and no other issue is expected.
#[must_use]
pub fn makes_next(old: IssueState, new: IssueState, other_expected: bool) -> bool {
    old == IssueState::Expected && new != IssueState::Expected && !other_expected
}

/// Where a subscription stands when its expected issue leaves that state: the issue's
/// new published date and which issue of its unit it is, and the subscription's
/// counters (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// The issue's published date, as changed.
    pub published: Option<Date>,
    /// Which issue of its unit it is (Koha: `countissuesperunit`).
    pub in_unit: Count,
    /// The counters' values (Koha: `lastvalue1` to `3`).
    pub values: [i64; 3],
    /// The issues counted since each counter last moved (Koha: `innerloop1` to `3`).
    pub inner: [i64; 3],
}

/// The next expected issue after `standing`, the counters moved `skipped` more steps
/// (items 8 and 10): no date for an irregular frequency or an issue without one, and
/// then its numbers move one step.
///
/// Koha: `C4::Serials::ModSerialStatus` (the next expected issue), `GetNextDate`,
/// `GetNextSeq` (`$count_forward`)
#[must_use]
pub fn next_expected(
    schedule: &Schedule,
    pattern: &NumberingPattern,
    standing: Standing,
    skipped: u8,
) -> Standing {
    let date = standing.published.and_then(|published| {
        schedule.next_date(IssueDate {
            published,
            in_unit: standing.in_unit,
        })
    });
    let in_unit = date.map_or(standing.in_unit, |date| date.in_unit);
    let steps = standing
        .published
        .map_or(1, |published| schedule.number_steps(published, in_unit))
        .saturating_add(u32::from(skipped.min(MAX_SKIPPED)));
    let (mut values, mut inner) = (standing.values, standing.inner);
    for _ in 0..steps {
        (values, inner) = pattern.next(values, inner);
    }
    Standing {
        published: date.map(|date| date.published),
        in_unit,
        values,
        inner,
    }
}

/// Whether an expected issue planned on `planned` is late `today`, `grace_days` after its
/// date: the last day of grace counts, as Koha compares that day's midnight with the time
/// of its run (docs/specs/serials/late-issues.md, item 1.4). A date past the calendar's end
/// is never late.
///
/// Koha: `misc/cronjobs/serialsUpdate.pl` (`DATE_ADD(planneddate, INTERVAL graceperiod
/// DAY) < NOW()`)
#[must_use]
pub fn is_late(planned: Date, grace_days: u16, today: Date) -> bool {
    planned
        .checked_add(jiff::Span::new().days(i64::from(grace_days)))
        .is_ok_and(|due| due <= today)
}

/// Whether staff may claim an issue in `state`, planned on `planned`, from the vendor
/// `today`: late, claimed or missing in any kind, or expected with a planned date of today
/// or earlier (docs/specs/serials/late-issues.md, item 10).
///
/// Koha: `C4::Serials::GetLateOrMissingIssues` (statuses 3, 7, 4 and 41 to 44, or 1 with
/// `planneddate < now()`)
#[must_use]
pub fn is_claimable(state: IssueState, planned: Option<Date>, today: Date) -> bool {
    match state {
        IssueState::Late | IssueState::Claimed | IssueState::Missing(_) => true,
        IssueState::Expected => planned.is_some_and(|planned| planned <= today),
        IssueState::Arrived
        | IssueState::Circulating
        | IssueState::OutForBinding
        | IssueState::Bound
        | IssueState::NotIssued
        | IssueState::Stopped => false,
    }
}

#[cfg(test)]
#[path = "receiving_tests.rs"]
mod tests;
