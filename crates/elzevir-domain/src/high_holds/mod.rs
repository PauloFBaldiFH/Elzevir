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
    /// Every value, Koha's default first.
    pub const ALL: [Self; 2] = [Self::Static, Self::Dynamic];

    /// The value for Koha's text; Koha counts against no threshold for any value but these
    /// two. `const` so the registry's default resolves at compile time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"static" => Some(Self::Static),
            b"dynamic" => Some(Self::Dynamic),
            _ => None,
        }
    }

    /// Koha's name of the value, which the registry and the institution row use.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Dynamic => "dynamic",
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
    /// Every status, in the order Koha's preference lists them.
    pub const ALL: [Self; 4] = [Self::Damaged, Self::Lost, Self::Withdrawn, Self::NotForLoan];

    /// The status for Koha's name of the Item column; `const` so the registry's default
    /// resolves at compile time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"damaged" => Some(Self::Damaged),
            b"itemlost" => Some(Self::Lost),
            b"withdrawn" => Some(Self::Withdrawn),
            b"notforloan" => Some(Self::NotForLoan),
            _ => None,
        }
    }

    /// Koha's name of the Item column.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Damaged => "damaged",
            Self::Lost => "itemlost",
            Self::Withdrawn => "withdrawn",
            Self::NotForLoan => "notforloan",
        }
    }

    const fn bit(self) -> u8 {
        match self {
            Self::Damaged => 1,
            Self::Lost => 2,
            Self::Withdrawn => 4,
            Self::NotForLoan => 8,
        }
    }
}

/// The statuses that keep an Item out of the dynamic count: a set, so that the settings
/// stay `Copy` and a status is never listed twice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IgnoredStatuses(u8);

impl IgnoredStatuses {
    /// No status: Koha's default.
    pub const NONE: Self = Self(0);

    /// The set with `status` added.
    #[must_use]
    pub const fn with(self, status: IgnoredStatus) -> Self {
        Self(self.0 | status.bit())
    }

    /// Whether `status` is in the set.
    #[must_use]
    pub const fn contains(self, status: IgnoredStatus) -> bool {
        self.0 & status.bit() != 0
    }

    /// The statuses of the set, in Koha's order.
    pub fn iter(self) -> impl Iterator<Item = IgnoredStatus> {
        IgnoredStatus::ALL
            .into_iter()
            .filter(move |status| self.contains(*status))
    }

    /// The set of Koha's `names`, one each; a name Koha does not know is left out.
    #[must_use]
    pub const fn from_names(names: &[&str]) -> Self {
        let mut set = Self::NONE;
        let mut rest = names;
        while let [name, others @ ..] = rest {
            if let Some(status) = IgnoredStatus::from_koha(name) {
                set = set.with(status);
            }
            rest = others;
        }
        set
    }

    /// The set for Koha's text, names joined by commas; a name Koha does not know is left
    /// out.
    #[must_use]
    pub fn from_koha(value: &str) -> Self {
        value
            .split(',')
            .filter_map(IgnoredStatus::from_koha)
            .fold(Self::NONE, Self::with)
    }
}

impl FromIterator<IgnoredStatus> for IgnoredStatuses {
    fn from_iter<I: IntoIterator<Item = IgnoredStatus>>(statuses: I) -> Self {
        statuses.into_iter().fold(Self::NONE, Self::with)
    }
}

/// The library's choices about shorter loans, already resolved; operations take theirs
/// from [`crate::policy::CirculationPolicy::high_holds`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
    pub ignored: IgnoredStatuses,
}

/// Koha's defaults, for unit tests: off, "static", and empty values read as 0.
#[cfg(test)]
impl Default for HighHoldsSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            control: Some(HighHoldsControl::Static),
            threshold: 0,
            duration: 0,
            ignored: IgnoredStatuses::NONE,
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
    fn has_any(&self, ignored: IgnoredStatuses) -> bool {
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
            .filter(|item| !item.has_any(settings.ignored) && item.holdable)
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
