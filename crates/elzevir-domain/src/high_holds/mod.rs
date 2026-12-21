// SPDX-License-Identifier: GPL-3.0-or-later
//! The shorter loan of an Item many patrons wait for: `decreaseLoanHighHolds` and the
//! circulation rule `decreaseloanholds` (docs/specs/circulation/high-holds.md; evolution
//! item W2-20).

use jiff::Zoned;

use crate::calendar::Calendar;
use crate::checkout::perl_whole;
use crate::due_date::{DaysMode, DueDateError, due_day};

/// How the holds that shorten a loan are counted (`decreaseLoanHighHoldsControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighHoldsControl {
    /// "static": more holds on the record than the threshold.
    Static,
    /// "dynamic": more holds than the record's holdable Items plus the threshold.
    Dynamic,
}

impl HighHoldsControl {
    /// The value for Koha's text; Koha shortens nothing for any value but these two.
    #[must_use]
    pub fn from_koha(value: &str) -> Option<Self> {
        match value {
            "static" => Some(Self::Static),
            "dynamic" => Some(Self::Dynamic),
            _ => None,
        }
    }
}

/// An Item status that keeps an Item out of the dynamic count
/// (`decreaseLoanHighHoldsIgnoreStatuses`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoredStatus {
    /// `damaged`.
    Damaged,
    /// `itemlost`.
    Lost,
    /// `withdrawn`.
    Withdrawn,
    /// `notforloan`.
    NotForLoan,
}

impl IgnoredStatus {
    /// The status for Koha's name of the Item column.
    #[must_use]
    pub fn from_koha(value: &str) -> Option<Self> {
        match value {
            "damaged" => Some(Self::Damaged),
            "itemlost" => Some(Self::Lost),
            "withdrawn" => Some(Self::Withdrawn),
            "notforloan" => Some(Self::NotForLoan),
            _ => None,
        }
    }
}

/// The library's choices about shorter loans, already resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighHoldsSettings {
    /// `decreaseLoanHighHolds`: whether loans are shortened at all.
    pub enabled: bool,
    /// `decreaseLoanHighHoldsControl`; `None` for a value Koha does not read.
    pub control: Option<HighHoldsControl>,
    /// `decreaseLoanHighHoldsValue`: the holds allowed before the loan is shortened.
    pub threshold: u32,
    /// `decreaseLoanHighHoldsDuration`: the shorter loan, in days, when no
    /// `decreaseloanholds` rule applies.
    pub duration: u32,
    /// `decreaseLoanHighHoldsIgnoreStatuses`.
    pub ignored: Vec<IgnoredStatus>,
}

impl Default for HighHoldsSettings {
    /// Koha's defaults: off, "static", and empty values read as 0.
    fn default() -> Self {
        Self {
            enabled: false,
            control: Some(HighHoldsControl::Static),
            threshold: 0,
            duration: 0,
            ignored: Vec::new(),
        }
    }
}

/// An Item of the record, as the dynamic count sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordItem {
    /// `damaged`.
    pub damaged: i64,
    /// `itemlost`.
    pub lost: i64,
    /// `withdrawn`.
    pub withdrawn: i64,
    /// `notforloan`.
    pub not_for_loan: i64,
    /// Whether the patron could hold it, hold counts aside (Koha: `CanItemBeReserved` with
    /// `ignore_hold_counts`).
    pub holdable: bool,
}

impl RecordItem {
    /// Whether one of `ignored` is set on the Item: Perl's truth, so a negative "not for
    /// loan" counts as set.
    fn has_any(&self, ignored: &[IgnoredStatus]) -> bool {
        ignored.iter().any(|status| {
            let value = match status {
                IgnoredStatus::Damaged => self.damaged,
                IgnoredStatus::Lost => self.lost,
                IgnoredStatus::Withdrawn => self.withdrawn,
                IgnoredStatus::NotForLoan => self.not_for_loan,
            };
            value != 0
        })
    }
}

/// What the check reads about the checkout.
#[derive(Debug, Clone, Copy)]
pub struct HighHoldsFacts<'a> {
    /// The holds on the record of patrons other than the borrower, set aside or not.
    pub other_holds: usize,
    /// The record's Items.
    pub items: &'a [RecordItem],
    /// The value of `decreaseloanholds` at the loan's scope, if a rule applies.
    pub rule: Option<&'a str>,
    /// When the checkout happens.
    pub issued_at: &'a Zoned,
    /// The due date the loan would have.
    pub due: &'a Zoned,
    /// The `daysmode` that applies.
    pub days_mode: DaysMode,
    /// The calendar of the branch whose rules apply.
    pub calendar: &'a Calendar,
}

/// A loan shortened because many patrons wait (Koha: `HIGHHOLDS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighHolds {
    /// The holds that wait (Koha: `num_holds`).
    pub holds: usize,
    /// The shorter loan, in days.
    pub duration: u32,
    /// The shorter due date (Koha: `returndate`).
    pub due: Zoned,
}

/// Whether the loan is shortened, and to when: more holds than the threshold, counted as
/// the control says, and a shorter loan that ends before `facts.due`.
///
/// # Errors
///
/// When the calendar has no open day to land on, or the date leaves the supported range.
///
/// Koha: `C4::Circulation::checkHighHolds`.
pub fn high_holds(
    facts: &HighHoldsFacts<'_>,
    settings: &HighHoldsSettings,
) -> Result<Option<HighHolds>, DueDateError> {
    if !settings.enabled || facts.other_holds == 0 {
        return Ok(None);
    }
    let threshold = usize::try_from(settings.threshold).unwrap_or(usize::MAX);
    let limit = match settings.control {
        Some(HighHoldsControl::Static) => threshold,
        Some(HighHoldsControl::Dynamic) => facts
            .items
            .iter()
            .filter(|item| !item.has_any(&settings.ignored) && item.holdable)
            .count()
            .saturating_add(threshold),
        // Koha goes on with no threshold when the control is neither value.
        None => 0,
    };
    if facts.other_holds <= limit {
        return Ok(None);
    }
    // A rule, even 0, wins over the preference; an empty one does not.
    let duration = match facts.rule {
        Some(value) if !value.is_empty() => perl_whole(value),
        _ => settings.duration,
    };
    // Koha: `Koha::Calendar::addDuration` in days, which is `addDays`.
    let day = due_day(
        facts.issued_at.date(),
        duration,
        facts.days_mode,
        facts.calendar,
    )?;
    let shorter = day
        .to_datetime(facts.issued_at.time())
        .to_zoned(facts.issued_at.time_zone().clone())
        .and_then(|zoned| {
            zoned
                .with()
                .hour(facts.due.hour())
                .minute(facts.due.minute())
                .second(0)
                .subsec_nanosecond(0)
                .build()
        })
        .map_err(|_| DueDateError::OutOfRange)?;
    Ok((shorter < *facts.due).then_some(HighHolds {
        holds: facts.other_holds,
        duration,
        due: shorter,
    }))
}

#[cfg(test)]
mod tests;
