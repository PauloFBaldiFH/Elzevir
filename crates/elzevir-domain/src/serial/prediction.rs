// SPDX-License-Identifier: GPL-3.0-or-later
//! When a subscription's next issue comes out and what number it carries
//! (docs/specs/serials/prediction.md).

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use jiff::ToSpan;
use jiff::civil::Date;

use super::frequency::{Count, FrequencyRule, TimeUnit};
use super::numbering::NumberingPattern;

/// One issue's place in the prediction: its date and, for a rule of several issues per
/// unit, which issue of its unit it is (Koha: `countissuesperunit`, item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IssueDate {
    /// The issue's publication date.
    pub published: Date,
    /// Which issue of its unit it is, 1 for the first.
    pub in_unit: Count,
}

/// An expected issue: its date and where the pattern's counters stand for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpectedIssue {
    /// The issue's date.
    pub date: IssueDate,
    /// The counters' values (Koha: `lastvalue1` to `lastvalue3`).
    pub values: [i64; 3],
    /// The issues counted since each counter last moved (Koha: `innerloop1` to `3`).
    pub inner: [i64; 3],
}

/// A subscription's length (item 13; Koha: `numberlength`, `weeklength`, `monthlength`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Length {
    /// A number of issues.
    Issues(NonZeroU16),
    /// A number of weeks.
    Weeks(NonZeroU16),
    /// A number of months.
    Months(NonZeroU16),
}

/// What prediction reads from a subscription (items 1 to 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// The frequency's rule.
    pub rule: FrequencyRule,
    /// The first issue's date (Koha: `firstacquidate`).
    pub first_issue: Date,
    /// Positions at which no issue comes out (Koha: `irregularity`).
    pub irregular: BTreeSet<i64>,
    /// Whether irregular positions skip their numbers too (Koha: `skip_serialseq`).
    pub skip_numbers: bool,
}

/// The most steps counted from the first issue, a hundred years of a daily: a date further on
/// takes the position counted from the dates.
const MAX_STEPS: i64 = 36_525;

impl Schedule {
    /// The position of the issue dated `published` (items 5 to 7), or `None` for an
    /// irregular frequency or a date out of range: the one the preview gives that date, or, for
    /// a date the library changed, the one Koha counts from it.
    #[must_use]
    pub fn position(&self, published: Date, in_unit: Count) -> Option<i64> {
        self.stepped_position(IssueDate { published, in_unit })
            .or_else(|| self.counted_position(published, in_unit))
    }

    /// The position of `issue` counted step by step from the first issue (item 7.1), or `None`
    /// when no step lands on it. Counting from the dates instead loses an issue after a month
    /// step fell on a shorter month: from January 31 the issues come out on the 28th, and May 28
    /// is not yet four months after January 31.
    fn stepped_position(&self, issue: IssueDate) -> Option<i64> {
        let mut at = IssueDate {
            published: self.first_issue,
            in_unit: Count::ONE,
        };
        for position in 1..=MAX_STEPS {
            if at == issue {
                return Some(position);
            }
            if at.published > issue.published {
                return None;
            }
            at = step(self.rule, at)?;
        }
        None
    }

    /// The position counted from the dates (items 6 and 7).
    ///
    /// Koha: `C4::Serials::GetFictiveIssueNumber`
    fn counted_position(&self, published: Date, in_unit: Count) -> Option<i64> {
        let (unit, issues, units) = match self.rule {
            FrequencyRule::Irregular => return None,
            FrequencyRule::IssuesPerUnit { unit, issues } => (unit, issues.get(), 1),
            FrequencyRule::OneEvery { unit, units } => (unit, 1, units.get()),
        };
        let between = units_between(self.first_issue, published, unit)?;
        Some(if units == 1 {
            between * i64::from(issues) + i64::from(in_unit.get())
        } else {
            1 + between / i64::from(units)
        })
    }

    /// The date of the issue after `issue`, skipping irregular issues (items 8 to 10), or
    /// `None` for an irregular frequency or a date out of range.
    ///
    /// Koha: `C4::Serials::GetNextDate`
    #[must_use]
    pub fn next_date(&self, issue: IssueDate) -> Option<IssueDate> {
        if self.irregular.is_empty() {
            return step(self.rule, issue);
        }
        let position = self.position(issue.published, issue.in_unit)?;
        self.next_from(issue, position).map(|(next, _)| next)
    }

    /// The date of the issue after `issue`, which is at `position`, and its position.
    fn next_from(&self, issue: IssueDate, position: i64) -> Option<(IssueDate, i64)> {
        let mut position = position + 1;
        let mut next = issue;
        // Bounded: each pass consumes one irregular position.
        while self.irregular.contains(&position) {
            next = step(self.rule, next)?;
            position += 1;
        }
        Some((step(self.rule, next)?, position))
    }

    /// How many steps the counters move for the issue after one dated `published`, which
    /// is `in_unit` of its unit (item 11): 1, plus 1 for each irregular position that
    /// follows when the subscription skips their numbers.
    ///
    /// Koha: `C4::Serials::GetNextSeq` (the `skip_serialseq` part)
    #[must_use]
    pub fn number_steps(&self, published: Date, in_unit: Count) -> u32 {
        let start = self
            .position(published, in_unit)
            .filter(|_| self.skip_numbers && !self.irregular.is_empty());
        let Some(start) = start else {
            return 1;
        };
        // Bounded by the irregular positions: the count stops at the first one missing.
        let skipped = self
            .irregular
            .range(start + 1..)
            .zip(start + 1..)
            .take_while(|(irregular, position)| *irregular == position)
            .count();
        u32::try_from(skipped).map_or(u32::MAX, |skipped| skipped.saturating_add(1))
    }

    /// The issue Koha expects after `arrived` (item 12): the next date, then the next
    /// number, whose skipped positions start from the arrived issue's date and the issue
    /// of its unit after the date step. `None` for an irregular frequency or a date out of
    /// range.
    ///
    /// Koha: `C4::Serials::ModSerialStatus` (the next expected issue)
    #[must_use]
    pub fn next_issue(
        &self,
        pattern: &NumberingPattern,
        arrived: ExpectedIssue,
    ) -> Option<ExpectedIssue> {
        let date = self.next_date(arrived.date)?;
        let steps = self.number_steps(arrived.date.published, date.in_unit);
        let (mut values, mut inner) = (arrived.values, arrived.inner);
        for _ in 0..steps {
            (values, inner) = pattern.next(values, inner);
        }
        Some(ExpectedIssue {
            date,
            values,
            inner,
        })
    }

    /// The end date of a subscription of `length` that starts at `start` (item 13), or
    /// `None` for an irregular frequency, whose end the library types.
    ///
    /// Koha: `C4::Serials::GetExpirationDate`
    #[must_use]
    pub fn end_date(&self, start: IssueDate, length: Length) -> Option<Date> {
        if self.rule == FrequencyRule::Irregular {
            return None;
        }
        match length {
            Length::Issues(issues) => {
                let mut issue = start;
                let mut position = self.position(start.published, start.in_unit)?;
                for _ in 0..issues.get() {
                    (issue, position) = self.next_from(issue, position)?;
                }
                Some(issue.published)
            }
            Length::Weeks(weeks) => start
                .published
                .checked_add((i64::from(weeks.get()) * 7).days())
                .ok(),
            Length::Months(months) => add_months(start.published, i64::from(months.get())),
        }
    }

    /// Whether the next date after the latest expected issue is on or after `end`
    /// (item 14).
    ///
    /// Koha: `C4::Serials::abouttoexpire`
    #[must_use]
    pub fn about_to_expire(&self, latest: IssueDate, end: Date) -> bool {
        self.next_date(latest)
            .is_some_and(|next| next.published >= end)
    }
}

/// Whether a subscription whose latest expected issue is dated `latest` has expired by
/// its end date (item 14); one with no issue has not.
///
/// Koha: `C4::Serials::HasSubscriptionExpired`
#[must_use]
pub fn has_expired(latest: Option<Date>, end: Date) -> bool {
    latest.is_some_and(|latest| latest >= end)
}

/// Whether `today` is after the end date (item 14).
///
/// Koha: `C4::Serials::HasSubscriptionStrictlyExpired`
#[must_use]
pub fn has_strictly_expired(today: Date, end: Date) -> bool {
    today > end
}

/// The units between two dates (item 6): days, whole weeks, or whole months and years
/// with the correction of item 6.3. `None` when a date is out of range.
///
/// Koha: `C4::Serials::_delta_units`
#[must_use]
pub fn units_between(from: Date, to: Date, unit: TimeUnit) -> Option<i64> {
    match unit {
        TimeUnit::Day => Some(days_between(from, to)),
        // Rust's division drops the remainder toward zero, as Perl's `int` does.
        TimeUnit::Week => Some(days_between(from, to) / 7),
        TimeUnit::Month | TimeUnit::Year => {
            let (mut years, mut months, days) = delta_ymd(from, to)?;
            if days > 27 && add_years_months(from, years, months + 1)? <= to {
                months += 1;
            }
            if months >= 12 {
                years += 1;
                months -= 12;
            }
            Some(if unit == TimeUnit::Month {
                years * 12 + months
            } else {
                years
            })
        }
    }
}

/// The issue after `issue` by the rule's unit alone (item 8).
///
/// Koha: `C4::Serials::_get_next_date_day`, `_get_next_date_week`, `_get_next_date_month`
/// and `_get_next_date_year`
fn step(rule: FrequencyRule, issue: IssueDate) -> Option<IssueDate> {
    let IssueDate { published, in_unit } = issue;
    match rule {
        FrequencyRule::Irregular => None,
        FrequencyRule::OneEvery { unit, units } => Some(IssueDate {
            published: add_units(published, unit, i64::from(units.get()))?,
            in_unit,
        }),
        FrequencyRule::IssuesPerUnit { unit, issues } => {
            let length = match unit {
                TimeUnit::Day => 1,
                TimeUnit::Week => 7,
                TimeUnit::Month => 30,
                TimeUnit::Year => 365,
            };
            let apart = length / i64::from(issues.get());
            if in_unit.get() < issues.get() {
                Some(IssueDate {
                    published: published.checked_add(apart.days()).ok()?,
                    in_unit: Count::new(i64::from(in_unit.get()) + 1)?,
                })
            } else {
                let back = apart * (i64::from(issues.get()) - 1);
                let unit_start = published.checked_sub(back.days()).ok()?;
                Some(IssueDate {
                    published: add_units(unit_start, unit, 1)?,
                    in_unit: Count::ONE,
                })
            }
        }
    }
}

/// `date` plus `count` units, a month or year step landing on a shorter month's last day.
fn add_units(date: Date, unit: TimeUnit, count: i64) -> Option<Date> {
    match unit {
        TimeUnit::Day => date.checked_add(count.days()).ok(),
        TimeUnit::Week => date.checked_add((count * 7).days()).ok(),
        TimeUnit::Month => add_months(date, count),
        TimeUnit::Year => add_years_months(date, count, 0),
    }
}

/// `date` plus `months`, on the month's last day when shorter.
fn add_months(date: Date, months: i64) -> Option<Date> {
    add_years_months(date, 0, months)
}

/// `date` plus `years` and `months`, keeping the day or, when the month is shorter, its
/// last day.
///
/// Koha: `Date::Calc::Add_Delta_YM`
pub(super) fn add_years_months(date: Date, years: i64, months: i64) -> Option<Date> {
    let index = i64::from(date.year()) * 12 + i64::from(date.month()) - 1 + years * 12 + months;
    let year = i16::try_from(index.div_euclid(12)).ok()?;
    let month = i8::try_from(index.rem_euclid(12) + 1).ok()?;
    let first = Date::new(year, month, 1).ok()?;
    let day = date.day().min(first.days_in_month());
    Date::new(year, month, day).ok()
}

/// The days from `from` to `to`, negative when `to` is earlier.
fn days_between(from: Date, to: Date) -> i64 {
    i64::from((to - from).get_days())
}

/// The years, months and days from `from` to `to`, all of one sign: within 30 days, the
/// days alone; otherwise the calendar's years and months, with the days left, carried so
/// that no two have opposite signs.
///
/// Koha: `Date::Calc::N_Delta_YMD`
fn delta_ymd(from: Date, to: Date) -> Option<(i64, i64, i64)> {
    let days = days_between(from, to);
    if (-30..=30).contains(&days) {
        return Some((0, 0, days));
    }
    let mut years = i64::from(to.year()) - i64::from(from.year());
    let mut months = i64::from(to.month()) - i64::from(from.month());
    let left = |years, months| Some(days_between(add_years_months(from, years, months)?, to));
    let mut days = left(years, months)?;
    let same_sign =
        (years >= 0 && months >= 0 && days >= 0) || (years <= 0 && months <= 0 && days <= 0);
    if same_sign {
        return Some((years, months, days));
    }
    if years < 0 && months > 0 {
        years += 1;
        months -= 12;
    } else if years > 0 && months < 0 {
        years -= 1;
        months += 12;
    }
    (months, days) = carry_month(months, days, |months| left(years, months))?;
    if years < 0 && days > 0 {
        years += 1;
        months -= 12;
    } else if years > 0 && days < 0 {
        years -= 1;
        months += 12;
    }
    (months, days) = carry_month(months, days, |months| left(years, months))?;
    Some((years, months, days))
}

/// One month moved toward the days' sign when months and days have opposite signs, with
/// the days counted again by `left`.
fn carry_month(months: i64, days: i64, left: impl Fn(i64) -> Option<i64>) -> Option<(i64, i64)> {
    let months = if months < 0 && days > 0 {
        months + 1
    } else if months > 0 && days < 0 {
        months - 1
    } else {
        return Some((months, days));
    };
    Some((months, left(months)?))
}

#[cfg(test)]
#[path = "prediction_tests.rs"]
mod tests;
