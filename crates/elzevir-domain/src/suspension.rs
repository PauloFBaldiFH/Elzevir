// SPDX-License-Identifier: GPL-3.0-or-later
//! How long a late return suspends the patron (docs/specs/circulation/suspension.md).

use elzevir_data::RuleKind;
use jiff::Zoned;
use jiff::civil::Date;

use crate::calendar::Calendar;
use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::due_date::{DaysMode, LengthUnit, due_day};
use crate::fine::{FinesCalendar, overdue_units};

/// When a patron's suspension ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SuspensionEnd {
    /// The patron may borrow again on this day.
    Day(Date),
    /// Only when the staff lift it (Koha: `9999-12-31`).
    WhenLifted,
}

/// Why a patron is restricted (Koha: `borrower_debarments.type`). A patron has at most one
/// restriction of each kind.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum RestrictionKind {
    /// A late return (`SUSPENSION`).
    Suspension,
    /// An overdue notice whose level restricts (`OVERDUES`).
    Overdues,
    /// A notice that failed because of the patron's own address
    /// (`NOTICE_FAILURE_SUSPENSION`).
    FailedNotice,
}

impl RestrictionKind {
    /// The kind as stored, Koha's name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Suspension => "SUSPENSION",
            Self::Overdues => "OVERDUES",
            Self::FailedNotice => "NOTICE_FAILURE_SUSPENSION",
        }
    }

    /// The kind stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "SUSPENSION" => Some(Self::Suspension),
            "OVERDUES" => Some(Self::Overdues),
            "NOTICE_FAILURE_SUSPENSION" => Some(Self::FailedNotice),
            _ => None,
        }
    }
}

/// Until when a patron with these restrictions, all still holding, may not borrow: until
/// lifted when one has no end, otherwise until the latest end.
///
/// Koha: `Koha::Patron::Debarments::UpdateBorrowerDebarmentFlags` (`9999-12-31` for a
/// restriction without end, else the greatest expiration).
#[must_use]
pub fn restricted_until(ends: impl IntoIterator<Item = SuspensionEnd>) -> Option<SuspensionEnd> {
    // `WhenLifted` sorts after every day.
    ends.into_iter().max()
}

/// Whether closed days count in a suspension (`SuspensionsCalendar`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuspensionsCalendar {
    /// Only open days count (Koha's default, `noSuspensionsWhenClosed`).
    NoSuspensionsWhenClosed,
    /// Every day counts (`ignoreCalendar`).
    Ignore,
}

impl SuspensionsCalendar {
    /// Both values, in the order the screen offers them.
    pub const ALL: [Self; 2] = [Self::NoSuspensionsWhenClosed, Self::Ignore];

    /// Koha's name of the value, which the registry and the institution row use.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Ignore => "ignoreCalendar",
            Self::NoSuspensionsWhenClosed => "noSuspensionsWhenClosed",
        }
    }

    /// The value Koha names `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"ignoreCalendar" => Some(Self::Ignore),
            b"noSuspensionsWhenClosed" => Some(Self::NoSuspensionsWhenClosed),
            _ => None,
        }
    }
}

/// The library's settings for suspensions, with Koha's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct SuspensionSettings {
    /// `SuspensionsCalendar`.
    pub calendar: SuspensionsCalendar,
    /// `finesCalendar`, which counts the days late.
    pub fines_calendar: FinesCalendar,
    /// `CumulativeRestrictionPeriods` (Koha: off): a new suspension starts when the
    /// current one ends instead of at the return.
    pub cumulative: bool,
}

/// The Koha defaults, for unit tests; operations take theirs from
/// [`crate::policy::CirculationPolicy`].
#[cfg(test)]
impl Default for SuspensionSettings {
    fn default() -> Self {
        crate::policy::CirculationPolicy::koha_defaults().suspension()
    }
}

/// A late return, as the suspension reads it.
#[derive(Debug, Clone, Copy)]
pub struct LateReturn<'a> {
    /// The circulation rules.
    pub rules: &'a [CirculationRule],
    /// The control branch, the patron's category and the Item's policy.
    pub at: RuleScopeKey,
    /// When the loan was due.
    pub due: &'a Zoned,
    /// When it was returned, from which the suspension runs.
    pub returned: &'a Zoned,
    /// When it stopped being late: the return, or before it the day the patron claimed they
    /// had already returned the Item (DEV-0023).
    pub late_until: &'a Zoned,
    /// The calendar of the control branch.
    pub calendar: &'a Calendar,
    /// The end of the patron's current suspension, while it lasts.
    pub suspended_until: Option<Date>,
}

/// The day a suspension for `late` ends, if the rules suspend at all.
///
/// The suspension is `finedays` for each day late past the grace (`firstremind`), the
/// grace days themselves not counted, divided by `suspension_chargeperiod` when it is
/// over 1 and capped by `maxsuspensiondays`;
/// counted from the return, or from the end of the current suspension with
/// `CumulativeRestrictionPeriods`, over open days with `noSuspensionsWhenClosed`.
///
/// Loans in hours do not suspend yet: Koha mixes hours and days there, and that has not
/// been checked against the oracle (spec, "Fora desta parte").
///
/// Koha: `C4::Circulation::_calculate_new_debar_dt`.
#[must_use]
pub fn suspension_until(late: &LateReturn<'_>, settings: &SuspensionSettings) -> Option<Date> {
    let value = |kind| effective_rule(late.rules, kind, &late.at).map(|rule| rule.value.as_str());
    if value(RuleKind::Lengthunit) == Some("hours") {
        return None;
    }
    let fine_days = i64::from(perl_whole(value(RuleKind::Finedays)?));
    if fine_days == 0 {
        return None;
    }
    let units = overdue_units(
        LengthUnit::Days,
        late.due,
        late.late_until,
        late.calendar,
        settings.fines_calendar,
    );
    let grace = value(RuleKind::Firstremind).map_or(0, |grace| i64::from(perl_whole(grace)));
    if units - grace <= 0 {
        return None;
    }
    // Koha subtracts the grace from its `DateTime::Duration` of days late in place while
    // testing it, so the days past the grace are what it multiplies; its own test expects
    // `(5 - 1) * 2` (t/db_dependent/Circulation.t, "Suspesion expiration set").
    let mut days = (units - grace).saturating_mul(fine_days);
    if let Some(period) = value(RuleKind::SuspensionChargeperiod).map(perl_whole)
        && period > 1
    {
        days /= i64::from(period);
    }
    if let Some(max) = value(RuleKind::Maxsuspensiondays).filter(|max| !max.is_empty()) {
        days = days.min(i64::from(perl_whole(max)));
    }
    let start = match late.suspended_until {
        Some(until) if settings.cumulative => until,
        _ => late.returned.date(),
    };
    let days = u32::try_from(days).ok()?;
    match settings.calendar {
        SuspensionsCalendar::NoSuspensionsWhenClosed => {
            due_day(start, days, DaysMode::Calendar, late.calendar).ok()
        }
        SuspensionsCalendar::Ignore => start
            .checked_add(jiff::Span::new().try_days(i64::from(days)).ok()?)
            .ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{Weekday, date};

    #[test]
    fn a_restriction_without_end_outlasts_every_day() {
        let day = SuspensionEnd::Day(date(2026, 12, 1));
        let later = SuspensionEnd::Day(date(2027, 1, 5));
        assert_eq!(restricted_until([day, later]), Some(later));
        assert_eq!(
            restricted_until([later, SuspensionEnd::WhenLifted, day]),
            Some(SuspensionEnd::WhenLifted)
        );
        assert_eq!(restricted_until([]), None);
    }

    fn rule(kind: RuleKind, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey::default(),
            value: value.to_owned(),
        }
    }

    fn on(month: i8, day: i8) -> Zoned {
        date(2026, month, day)
            .at(10, 0, 0, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap()
    }

    fn until(
        rules: &[CirculationRule],
        calendar: &Calendar,
        settings: SuspensionSettings,
    ) -> Option<Date> {
        let (due, returned) = (on(11, 2), on(11, 6));
        suspension_until(
            &LateReturn {
                rules,
                at: RuleScopeKey::default(),
                due: &due,
                returned: &returned,
                late_until: &returned,
                calendar,
                suspended_until: Some(date(2026, 11, 30)),
            },
            &settings,
        )
    }

    #[test]
    fn days_late_times_finedays_counted_from_the_return() {
        let open = Calendar::always_open();
        let defaults = SuspensionSettings::default();
        assert_eq!(until(&[], &open, defaults), None);
        let rules = [rule(RuleKind::Finedays, "2")];
        // Four days late, two days each: eight days from the 6th.
        assert_eq!(until(&rules, &open, defaults), Some(date(2026, 11, 14)));
        let graced = [
            rule(RuleKind::Finedays, "2"),
            rule(RuleKind::Firstremind, "4"),
        ];
        assert_eq!(until(&graced, &open, defaults), None);
        let shaped = [
            rule(RuleKind::Finedays, "2"),
            rule(RuleKind::SuspensionChargeperiod, "3"),
            rule(RuleKind::Maxsuspensiondays, "1"),
        ];
        assert_eq!(until(&shaped, &open, defaults), Some(date(2026, 11, 7)));
        let cumulative = SuspensionSettings {
            cumulative: true,
            ..defaults
        };
        assert_eq!(until(&rules, &open, cumulative), Some(date(2026, 12, 8)));
        let hourly = [
            rule(RuleKind::Finedays, "2"),
            rule(RuleKind::Lengthunit, "hours"),
        ];
        assert_eq!(until(&hourly, &open, defaults), None);
    }

    #[test]
    fn closed_days_neither_count_as_late_nor_as_suspended() {
        let sundays = Calendar::always_open().closed_every(Weekday::Sunday);
        let rules = [rule(RuleKind::Finedays, "1")];
        let defaults = SuspensionSettings::default();
        // From Monday the 2nd to Friday the 6th: four days late, no Sunday between; four
        // open days from Friday skip Sunday the 8th.
        assert_eq!(until(&rules, &sundays, defaults), Some(date(2026, 11, 11)));
        let ignore = SuspensionSettings {
            calendar: SuspensionsCalendar::Ignore,
            ..defaults
        };
        assert_eq!(until(&rules, &sundays, ignore), Some(date(2026, 11, 10)));
    }
}
