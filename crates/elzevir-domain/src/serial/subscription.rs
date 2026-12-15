// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's own rules: what it holds, its end date, its preview and its first
//! expected issue (docs/specs/serials/subscriptions.md, items 1 to 14).

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use jiff::ToSpan;
use jiff::civil::Date;

use super::frequency::{Count, FrequencyRule, TimeUnit};
use super::numbering::{NUMBER_LIMIT, NumberingPattern, Slot};
use super::prediction::{ExpectedIssue, IssueDate, Length, Schedule, add_years_months};

/// Longest length, in issues, weeks or months (item 3.3).
pub const MAX_LENGTH: u16 = 9_999;
/// Longest grace period, in days (item 3.5).
pub const MAX_GRACE_DAYS: i64 = 365;
/// Most irregular positions (item 3.6).
pub const MAX_IRREGULAR: usize = 1_000;
/// Most characters of a call number (item 1.2).
pub const MAX_CALL_NUMBER_CHARS: usize = 255;
/// Most characters of a note or a staff note (item 1.9).
pub const MAX_NOTE_CHARS: usize = 2_000;
/// Most issues a preview shows (item 10; Koha's loop in `showpredictionpattern.pl`).
pub const MAX_PREVIEW: usize = 1_000;
/// Issues a preview shows without a length or an end date (item 10).
pub const DEFAULT_PREVIEW: usize = 24;

/// What a length counts, as the form offers it (Koha: `subtype`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LengthUnit {
    /// Issues.
    Issues,
    /// Weeks.
    Weeks,
    /// Months.
    Months,
}

/// A subscription's prediction part and notes as typed, before the rules of item 3.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermsForm {
    /// The first issue's date.
    pub first_issue: Option<Date>,
    /// The start date.
    pub start: Option<Date>,
    /// The length: what it counts and how many.
    pub length: Option<(LengthUnit, i64)>,
    /// The end date the library typed.
    pub end: Option<Date>,
    /// The grace period in days.
    pub grace_days: i64,
    /// The irregular positions.
    pub irregular: BTreeSet<i64>,
    /// Whether irregular positions skip their numbers too.
    pub skip_numbers: bool,
    /// The counters' starting values.
    pub values: [i64; 3],
    /// The issues already counted toward each counter's next step.
    pub inner: [i64; 3],
    /// The call number of new Items.
    pub call_number: Option<String>,
    /// The note shown in the OPAC.
    pub note: Option<String>,
    /// The staff note.
    pub staff_note: Option<String>,
}

/// Why a subscription was refused (item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, thiserror::Error)]
pub enum TermsRefusal {
    /// The first issue's date is missing.
    #[error("the first issue's date is required")]
    NoFirstIssue,
    /// The start date is missing.
    #[error("the start date is required")]
    NoStart,
    /// Neither a length nor an end date.
    #[error("a length or an end date is required")]
    NoLengthOrEnd,
    /// The length is below 1 or above [`MAX_LENGTH`].
    #[error("the length must be 1 to {MAX_LENGTH}")]
    BadLength,
    /// The end date is before the start date.
    #[error("the end date is before the start date")]
    EndBeforeStart,
    /// The grace period is outside 0 to [`MAX_GRACE_DAYS`].
    #[error("the grace period must be 0 to {MAX_GRACE_DAYS} days")]
    BadGracePeriod,
    /// An irregular position is below 1, or there are too many.
    #[error("irregular issues must be positions from 1, at most {MAX_IRREGULAR}")]
    BadIrregular,
    /// A counter's starting value or counted issues are out of range.
    #[error("counter {0:?} is out of range")]
    BadCounter(Slot),
    /// The call number is too long.
    #[error("the call number is too long")]
    CallNumberTooLong,
    /// The OPAC note is too long.
    #[error("the note is too long")]
    NoteTooLong,
    /// The staff note is too long.
    #[error("the staff note is too long")]
    StaffNoteTooLong,
    /// An irregular frequency with a length in weeks or months.
    #[error("an irregular frequency is counted in issues")]
    IrregularNeedsIssues,
}

impl TermsRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NoFirstIssue => "subscription-no-first-issue",
            Self::NoStart => "subscription-no-start",
            Self::NoLengthOrEnd => "subscription-no-length-or-end",
            Self::BadLength => "subscription-bad-length",
            Self::EndBeforeStart => "subscription-end-before-start",
            Self::BadGracePeriod => "subscription-bad-grace-period",
            Self::BadIrregular => "subscription-bad-irregular",
            Self::BadCounter(_) => "subscription-bad-counter",
            Self::CallNumberTooLong => "subscription-call-number-too-long",
            Self::NoteTooLong => "subscription-note-too-long",
            Self::StaffNoteTooLong => "subscription-staff-note-too-long",
            Self::IrregularNeedsIssues => "subscription-irregular-needs-issues",
        }
    }
}

/// A subscription's prediction part and notes that keep the rules of item 3.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Terms {
    /// The first issue's date.
    pub first_issue: Date,
    /// The start date.
    pub start: Date,
    /// The length, if any.
    pub length: Option<Length>,
    /// The end date the library typed, if any.
    pub typed_end: Option<Date>,
    /// The grace period in days, 0 to [`MAX_GRACE_DAYS`].
    pub grace_days: u16,
    /// The irregular positions, each 1 or more.
    pub irregular: BTreeSet<i64>,
    /// Whether irregular positions skip their numbers too.
    pub skip_numbers: bool,
    /// The counters' starting values.
    pub values: [i64; 3],
    /// The issues already counted toward each counter's next step.
    pub inner: [i64; 3],
    /// The call number of new Items, trimmed, never empty.
    pub call_number: Option<String>,
    /// The note shown in the OPAC, trimmed, never empty.
    pub note: Option<String>,
    /// The staff note, trimmed, never empty.
    pub staff_note: Option<String>,
}

/// Where a preview starts: the position of its first issue, and whether that issue is
/// dated (an irregular frequency's later issues are not).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewStart {
    /// A dated issue at this position, 1 for the first.
    Dated(i64),
    /// An undated issue at this position.
    Undated(i64),
}

/// One issue of a preview (item 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewIssue {
    /// Its position, 1 for the first issue.
    pub position: i64,
    /// Its date; none for an irregular frequency (item 11).
    pub published: Option<Date>,
    /// The counters' values that number it.
    pub values: [i64; 3],
    /// Whether the position is irregular: it keeps its date and number but will not come
    /// out (item 9).
    pub irregular: bool,
}

impl TermsForm {
    /// The terms, when they keep the rules of item 3 for a subscription with `rule`.
    ///
    /// # Errors
    ///
    /// Every [`TermsRefusal`] that applies, in the order of item 3.
    pub fn check(self, rule: FrequencyRule) -> Result<Terms, Vec<TermsRefusal>> {
        let mut refusals = Vec::new();
        if self.first_issue.is_none() {
            refusals.push(TermsRefusal::NoFirstIssue);
        }
        if self.start.is_none() {
            refusals.push(TermsRefusal::NoStart);
        }
        if self.length.is_none() && self.end.is_none() {
            refusals.push(TermsRefusal::NoLengthOrEnd);
        }
        let length = self.length.and_then(|(unit, count)| {
            let checked = u16::try_from(count)
                .ok()
                .filter(|count| *count <= MAX_LENGTH)
                .and_then(NonZeroU16::new)
                .map(|count| match unit {
                    LengthUnit::Issues => Length::Issues(count),
                    LengthUnit::Weeks => Length::Weeks(count),
                    LengthUnit::Months => Length::Months(count),
                });
            if checked.is_none() {
                refusals.push(TermsRefusal::BadLength);
            }
            checked
        });
        if let (Some(start), Some(end)) = (self.start, self.end)
            && end < start
        {
            refusals.push(TermsRefusal::EndBeforeStart);
        }
        let grace_days = u16::try_from(self.grace_days)
            .ok()
            .filter(|days| i64::from(*days) <= MAX_GRACE_DAYS);
        if grace_days.is_none() {
            refusals.push(TermsRefusal::BadGracePeriod);
        }
        if self.irregular.len() > MAX_IRREGULAR
            || self.irregular.first().is_some_and(|position| *position < 1)
        {
            refusals.push(TermsRefusal::BadIrregular);
        }
        for ((slot, value), counted) in Slot::ALL.into_iter().zip(self.values).zip(self.inner) {
            if value.abs() > NUMBER_LIMIT || !(0..=NUMBER_LIMIT).contains(&counted) {
                refusals.push(TermsRefusal::BadCounter(slot));
            }
        }
        let call_number = text(self.call_number, MAX_CALL_NUMBER_CHARS);
        let note = text(self.note, MAX_NOTE_CHARS);
        let staff_note = text(self.staff_note, MAX_NOTE_CHARS);
        for (checked, refusal) in [
            (&call_number, TermsRefusal::CallNumberTooLong),
            (&note, TermsRefusal::NoteTooLong),
            (&staff_note, TermsRefusal::StaffNoteTooLong),
        ] {
            if checked.is_err() {
                refusals.push(refusal);
            }
        }
        if rule == FrequencyRule::Irregular
            && matches!(length, Some(Length::Weeks(_) | Length::Months(_)))
        {
            refusals.push(TermsRefusal::IrregularNeedsIssues);
        }
        match (
            self.first_issue,
            self.start,
            grace_days,
            call_number,
            note,
            staff_note,
        ) {
            (
                Some(first_issue),
                Some(start),
                Some(grace_days),
                Ok(call_number),
                Ok(note),
                Ok(staff_note),
            ) if refusals.is_empty() => Ok(Terms {
                first_issue,
                start,
                length,
                typed_end: self.end,
                grace_days,
                irregular: self.irregular,
                skip_numbers: self.skip_numbers,
                values: self.values,
                inner: self.inner,
                call_number,
                note,
                staff_note,
            }),
            _ => Err(refusals),
        }
    }
}

/// `value` trimmed, empty as none, refused when longer than `limit` characters.
fn text(value: Option<String>, limit: usize) -> Result<Option<String>, ()> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.chars().count() > limit {
        Err(())
    } else if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_owned()))
    }
}

/// The counters' starting values of a new subscription: each counter's reset value, 0
/// for a counter the pattern lacks (item 5).
#[must_use]
pub fn starting_values(pattern: &NumberingPattern) -> [i64; 3] {
    Slot::ALL.map(|slot| pattern.counter(slot).map_or(0, |counter| counter.reset_to))
}

impl Terms {
    /// The subscription's prediction (docs/specs/serials/prediction.md, items 1 to 3).
    #[must_use]
    pub fn schedule(&self, rule: FrequencyRule) -> Schedule {
        Schedule {
            rule,
            first_issue: self.first_issue,
            irregular: self.irregular.clone(),
            skip_numbers: self.skip_numbers,
        }
    }

    /// The end date (item 6): the typed one, or the one the length gives.
    #[must_use]
    pub fn end_date(&self, rule: FrequencyRule) -> Option<Date> {
        self.typed_end.or_else(|| {
            self.length
                .and_then(|length| guessed_end_date(rule, self.start, self.first_issue, length))
        })
    }

    /// The first expected issue (item 13): the first issue's date, the first of its unit,
    /// numbered from the starting values.
    ///
    /// Koha: `C4::Serials::NewSubscription` (the first `serial` row, numbered by `GetSeq`)
    #[must_use]
    pub const fn first_expected(&self) -> ExpectedIssue {
        ExpectedIssue {
            date: IssueDate {
                published: self.first_issue,
                in_unit: Count::ONE,
            },
            values: self.values,
            inner: self.inner,
        }
    }

    /// The issues the subscription will receive, as the form previews them (items 8 to
    /// 11): every position, irregular ones marked, until the length or the typed end date.
    ///
    /// Koha: `serials/showpredictionpattern.pl`
    #[must_use]
    pub fn preview(&self, rule: FrequencyRule, pattern: &NumberingPattern) -> Vec<PreviewIssue> {
        self.preview_from(rule, pattern, self.first_expected(), PreviewStart::Dated(1))
    }

    /// The issues still to come from `from`, the expected issue, on (item 24.3 of the
    /// subscriptions spec): the preview of [`Terms::preview`] continued from where the
    /// counters stand, with the same marks and ends. A length in issues counts the issues
    /// already passed.
    #[must_use]
    pub fn preview_from(
        &self,
        rule: FrequencyRule,
        pattern: &NumberingPattern,
        from: ExpectedIssue,
        start: PreviewStart,
    ) -> Vec<PreviewIssue> {
        // Koha's preview predicts as if no position were irregular, and marks them.
        let plain = Schedule {
            irregular: BTreeSet::new(),
            skip_numbers: false,
            ..self.schedule(rule)
        };
        let (first, dated) = match start {
            PreviewStart::Dated(position) => (position, true),
            PreviewStart::Undated(position) => (position, false),
        };
        let limit = self.preview_limit(first);
        let mut issue = from;
        let mut published = dated.then_some(issue.date.published);
        if limit == 0 || (first > 1 && published.is_some_and(|date| self.preview_ends(date))) {
            return Vec::new();
        }
        let mut previews = vec![self.preview_issue(first, published, issue.values)];
        for position in first.saturating_add(1).. {
            if previews.len() >= limit {
                break;
            }
            if published.is_some() {
                match plain.next_issue(pattern, issue) {
                    Some(next) => issue = next,
                    None => published = None,
                }
            }
            if published.is_none() {
                // An irregular frequency: no date, numbers in turn (item 11).
                (issue.values, issue.inner) = pattern.next(issue.values, issue.inner);
            } else {
                published = Some(issue.date.published);
            }
            if published.is_some_and(|date| self.preview_ends(date)) {
                break;
            }
            previews.push(self.preview_issue(position, published, issue.values));
        }
        previews
    }

    /// How many issues a preview starting at position `first` shows at most (item 10).
    fn preview_limit(&self, first: i64) -> usize {
        match (self.length, self.typed_end) {
            (Some(Length::Issues(issues)), _) => {
                let left = i64::from(issues.get()).saturating_sub(first.saturating_sub(1));
                usize::try_from(left).unwrap_or(0).min(MAX_PREVIEW)
            }
            (None, None) => DEFAULT_PREVIEW,
            _ => MAX_PREVIEW,
        }
    }

    /// Whether the preview stops before an issue dated `date` (item 10).
    fn preview_ends(&self, date: Date) -> bool {
        let past_length = match self.length {
            Some(Length::Weeks(weeks)) => self
                .first_issue
                .checked_add((i64::from(weeks.get()) * 7).days())
                .is_ok_and(|limit| date >= limit),
            Some(Length::Months(months)) => {
                add_years_months(self.first_issue, 0, i64::from(months.get()))
                    .is_some_and(|limit| date >= limit)
            }
            Some(Length::Issues(_)) | None => false,
        };
        past_length || self.typed_end.is_some_and(|end| date >= end)
    }

    fn preview_issue(
        &self,
        position: i64,
        published: Option<Date>,
        values: [i64; 3],
    ) -> PreviewIssue {
        PreviewIssue {
            position,
            published,
            values,
            irregular: self.irregular.contains(&position),
        }
    }
}

/// The end date the subscription form computes from a length (item 6): a length in issues
/// counts the frequency's units from the first issue, the fraction dropped; weeks and
/// months count from the start. `None` for an irregular frequency counted in issues, or a
/// date out of range.
///
/// Koha: `serials/subscription-add.pl` (`_guess_enddate`)
#[must_use]
pub fn guessed_end_date(
    rule: FrequencyRule,
    start: Date,
    first_issue: Date,
    length: Length,
) -> Option<Date> {
    match length {
        Length::Issues(issues) => {
            let (unit, issues_per_unit, units_per_issue) = match rule {
                FrequencyRule::Irregular => return None,
                FrequencyRule::IssuesPerUnit { unit, issues } => (unit, issues.get(), 1),
                FrequencyRule::OneEvery { unit, units } => (unit, 1, units.get()),
            };
            let issues = i64::from(issues.get());
            let (per_unit, per_issue) = (i64::from(issues_per_unit), i64::from(units_per_issue));
            // Perl divides in floating point and `Date::Calc` drops the fraction; for
            // these positive numbers integer division gives the same whole units.
            match unit {
                TimeUnit::Day => first_issue
                    .checked_add((issues * per_issue / per_unit).days())
                    .ok(),
                TimeUnit::Week => first_issue
                    .checked_add((issues * 7 * per_issue / per_unit).days())
                    .ok(),
                TimeUnit::Month => add_years_months(first_issue, 0, issues * per_issue / per_unit),
                TimeUnit::Year => add_years_months(first_issue, issues * per_issue / per_unit, 0),
            }
        }
        Length::Weeks(weeks) => start.checked_add((i64::from(weeks.get()) * 7).days()).ok(),
        Length::Months(months) => add_years_months(start, 0, i64::from(months.get())),
    }
}

#[cfg(test)]
#[path = "subscription_tests.rs"]
mod tests;
