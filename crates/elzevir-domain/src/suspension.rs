// SPDX-License-Identifier: GPL-3.0-or-later
//! How long a late return suspends the patron (docs/specs/circulation/suspension.md).

use elzevir_data::RuleKind;
use jiff::Zoned;
use jiff::civil::Date;

use crate::calendar::{Calendar, NoOpenDay};
use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule, everywhere};
use crate::due_date::{DaysMode, DueDateError, LengthUnit, due_day};
use crate::fine::{FinesCalendar, overdue_units};
use crate::notice::NoticeLevel;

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

/// Why a rule restricted a patron, with the values it had then
/// (docs/specs/circulation/suspension.md, items 25 and 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestrictionOrigin {
    /// A late check-in.
    LateReturn(LateSuspension),
    /// An overdue notice whose level restricts.
    OverdueNotice(RestrictingNotice),
    /// A notice that failed because of the patron's own address, by the library's choice.
    FailedNotice,
    /// Brought from Koha, which keeps no more than the type.
    Koha,
    /// Read from a patron spreadsheet.
    Spreadsheet,
}

/// The overdue notice that restricted a patron.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RestrictingNotice {
    /// Its level.
    pub level: NoticeLevel,
    /// Where the overdue rule was set: a branch or any, and a category.
    pub rule: RuleScopeKey,
}

/// How a late check-in came to the end of its suspension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LateSuspension {
    /// The day the patron may borrow again.
    pub until: Date,
    /// The day the loan was due.
    pub due: Date,
    /// The day it came back.
    pub returned: Date,
    /// The day the patron claimed they had already returned it, when the days late stop
    /// there (DEV-0025).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claimed: Option<Date>,
    /// The days late, as fines count them.
    pub days_late: i64,
    /// The days late that suspend nothing (`firstremind`).
    pub grace: i64,
    /// Days of suspension (`finedays`) for each `period` late.
    pub days: i64,
    /// How many days late `days` stands for (`suspension_chargeperiod`), at least 1.
    pub period: i64,
    /// The longest suspension (`maxsuspensiondays`), when it cut this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_to: Option<i64>,
    /// The end of the suspension this one was added to (`CumulativeRestrictionPeriods`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_to: Option<Date>,
    /// Whether the closed days were left out of the suspension (`SuspensionsCalendar`).
    pub open_days_only: bool,
    /// Where the `finedays` rule was set.
    pub rule: RuleScopeKey,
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
    /// had already returned the Item (DEV-0025).
    pub late_until: &'a Zoned,
    /// The calendar of the control branch.
    pub calendar: &'a Calendar,
    /// The end of the patron's current suspension, while it lasts.
    pub suspended_until: Option<Date>,
}

/// Whether the rules lend by the hour at `at`, where a late return never suspends, whatever
/// `finedays` says (docs/specs/circulation/suspension.md, item 2a; DEV-0058).
#[must_use]
pub fn lends_by_the_hour(rules: &[CirculationRule], at: &RuleScopeKey) -> bool {
    effective_rule(rules, RuleKind::Lengthunit, at).is_some_and(|unit| unit.value == "hours")
}

/// Whether some loan that `at` covers is by the hour
/// (docs/specs/circulation/bookings.md, item 30).
#[must_use]
pub fn may_lend_by_the_hour(rules: &[CirculationRule], at: &RuleScopeKey) -> bool {
    !everywhere(rules, RuleKind::Lengthunit, at, |unit| {
        unit != Some("hours")
    })
}

/// Whether the `finedays` that applies at `at` suspends nobody because the longest suspension
/// (`maxsuspensiondays`) is zero days for every loan there
/// (docs/specs/circulation/rules.md, item 16a). An empty value is no limit.
#[must_use]
pub fn longest_is_zero(rules: &[CirculationRule], at: &RuleScopeKey) -> bool {
    effective_rule(rules, RuleKind::Finedays, at).is_some_and(|rule| perl_whole(&rule.value) > 0)
        && everywhere(rules, RuleKind::Maxsuspensiondays, at, |longest| {
            longest.is_some_and(|days| !days.is_empty() && perl_whole(days) == 0)
        })
}

/// Which loans a `finedays` rule suspends for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuspensionReach {
    /// Every late loan it decides, or none because it holds no days.
    AsWritten,
    /// Only those by the day: it also decides loans by the hour, which never suspend.
    NotByTheHour,
    /// None: every loan it decides is by the hour.
    NoLoan,
}

/// Which loans `days`, a `finedays` rule among `rules`, suspends for.
///
/// The unit of the loans it decides changes only where a rule of the unit begins to count, so
/// it is read at the scope of `days` and where that scope meets the one of each such rule.
#[must_use]
pub fn suspension_reach(rules: &[CirculationRule], days: &CirculationRule) -> SuspensionReach {
    if perl_whole(&days.value) == 0 {
        return SuspensionReach::AsWritten;
    }
    let units = rules
        .iter()
        .filter(|rule| rule.kind == RuleKind::Lengthunit);
    let (mut by_the_day, mut by_the_hour) = (false, false);
    for at in units
        .filter_map(|unit| days.scope.meet(&unit.scope))
        .chain([days.scope])
    {
        let decides = effective_rule(rules, RuleKind::Finedays, &at)
            .is_some_and(|rule| rule.scope == days.scope);
        if decides && lends_by_the_hour(rules, &at) {
            by_the_hour = true;
        } else if decides {
            by_the_day = true;
        }
    }
    match (by_the_hour, by_the_day) {
        (false, _) => SuspensionReach::AsWritten,
        (true, true) => SuspensionReach::NotByTheHour,
        (true, false) => SuspensionReach::NoLoan,
    }
}

/// The suspension `late` brings, with what it was calculated from, if the rules suspend at
/// all.
///
/// The suspension is `finedays` for each day late past the grace (`firstremind`), the
/// grace days themselves not counted, divided by `suspension_chargeperiod` when it is
/// over 1 and capped by `maxsuspensiondays`;
/// counted from the return, or from the end of the current suspension with
/// `CumulativeRestrictionPeriods`, over open days with `noSuspensionsWhenClosed`.
///
/// A loan by the hour never suspends ([`lends_by_the_hour`]).
///
/// Koha: `C4::Circulation::_calculate_new_debar_dt`.
///
/// # Errors
///
/// [`NoOpenDay`] when a suspension is due but the calendar runs out of open days.
pub fn late_suspension(
    late: &LateReturn<'_>,
    settings: &SuspensionSettings,
) -> Result<Option<LateSuspension>, NoOpenDay> {
    let value = |kind| effective_rule(late.rules, kind, &late.at).map(|rule| rule.value.as_str());
    if lends_by_the_hour(late.rules, &late.at) {
        return Ok(None);
    }
    let Some(rule) = effective_rule(late.rules, RuleKind::Finedays, &late.at) else {
        return Ok(None);
    };
    let fine_days = i64::from(perl_whole(&rule.value));
    if fine_days == 0 {
        return Ok(None);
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
        return Ok(None);
    }
    // Koha subtracts the grace from its `DateTime::Duration` of days late in place while
    // testing it, so the days past the grace are what it multiplies; its own test expects
    // `(5 - 1) * 2` (t/db_dependent/Circulation.t, "Suspesion expiration set").
    let mut days = (units - grace).saturating_mul(fine_days);
    let period = value(RuleKind::SuspensionChargeperiod)
        .map_or(1, |period| i64::from(perl_whole(period)))
        .max(1);
    days /= period;
    let limited_to = value(RuleKind::Maxsuspensiondays)
        .filter(|max| !max.is_empty())
        .map(|max| i64::from(perl_whole(max)))
        .filter(|max| *max < days);
    days = limited_to.unwrap_or(days);
    let added_to = late.suspended_until.filter(|_| settings.cumulative);
    let start = added_to.unwrap_or_else(|| late.returned.date());
    let Ok(days) = u32::try_from(days) else {
        return Ok(None);
    };
    let mode = match settings.calendar {
        SuspensionsCalendar::NoSuspensionsWhenClosed => DaysMode::Calendar,
        SuspensionsCalendar::Ignore => DaysMode::Days,
    };
    let until = match due_day(start, days, mode, late.calendar) {
        Ok(until) => until,
        Err(DueDateError::NoOpenDay(why)) => return Err(why),
        // Preserve the treatment of dates outside the supported range.
        Err(DueDateError::OutOfRange) => return Ok(None),
    };
    Ok(Some(LateSuspension {
        until,
        due: late.due.date(),
        returned: late.returned.date(),
        claimed: Some(late.late_until.date()).filter(|claimed| *claimed < late.returned.date()),
        days_late: units,
        grace,
        days: fine_days,
        period,
        limited_to,
        added_to,
        open_days_only: settings.calendar == SuspensionsCalendar::NoSuspensionsWhenClosed,
        rule: rule.scope,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::PolicyId;
    use crate::patron::PatronCategoryId;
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

    /// Item 2a and DEV-0058: a rule of suspension says where it does nothing.
    #[test]
    fn a_suspension_rule_reaches_no_loan_by_the_hour() {
        let at = |category: Option<i64>, policy: Option<i64>| RuleScopeKey {
            branch: None,
            category: category.map(PatronCategoryId),
            policy: policy.map(PolicyId),
        };
        let set = |kind, value: &str, scope| CirculationRule {
            kind,
            scope,
            value: value.to_owned(),
        };
        let days = |value, scope| set(RuleKind::Finedays, value, scope);
        let unit = |value, scope| set(RuleKind::Lengthunit, value, scope);
        let any = at(None, None);
        let laptops = at(None, Some(1));
        let reach = |others: &[CirculationRule], rule: &CirculationRule| {
            suspension_reach(&[others, std::slice::from_ref(rule)].concat(), rule)
        };

        let everywhere = days("1", any);
        assert_eq!(reach(&[], &everywhere), SuspensionReach::AsWritten);
        let hourly_laptops = [unit("days", any), unit("hours", laptops)];
        assert_eq!(
            reach(&hourly_laptops, &everywhere),
            SuspensionReach::NotByTheHour
        );
        assert_eq!(
            reach(&hourly_laptops, &days("7", laptops)),
            SuspensionReach::NoLoan
        );
        // Of a category, whose laptops are by the hour too.
        assert_eq!(
            reach(&hourly_laptops, &days("7", at(Some(3), None))),
            SuspensionReach::NotByTheHour
        );
        // The laptops have a suspension of their own, so the general one never decides theirs.
        let own = [hourly_laptops.to_vec(), vec![days("0", laptops)]].concat();
        assert_eq!(reach(&own, &everywhere), SuspensionReach::AsWritten);
        // Everything is by the hour, but for what one category borrows.
        let by_the_hour = [unit("hours", any), unit("days", at(Some(3), None))];
        assert_eq!(
            reach(&by_the_hour, &everywhere),
            SuspensionReach::NotByTheHour
        );
        assert_eq!(
            reach(&[unit("hours", any)], &everywhere),
            SuspensionReach::NoLoan
        );
        // No days to suspend for: nothing is lost.
        for none in ["0", ""] {
            assert_eq!(
                reach(&[unit("hours", any)], &days(none, any)),
                SuspensionReach::AsWritten
            );
        }
        assert!(lends_by_the_hour(&hourly_laptops, &laptops));
        assert!(!lends_by_the_hour(&hourly_laptops, &any));
        assert!(!lends_by_the_hour(&[], &any));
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
        late_suspension(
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
        .unwrap()
        .map(|made| made.until)
    }

    #[test]
    fn the_suspension_says_what_it_was_calculated_from() {
        let (due, returned) = (on(11, 2), on(11, 6));
        let open = Calendar::always_open();
        let made = |rules: &[CirculationRule], cumulative| {
            late_suspension(
                &LateReturn {
                    rules,
                    at: RuleScopeKey::default(),
                    due: &due,
                    returned: &returned,
                    late_until: &returned,
                    calendar: &open,
                    suspended_until: Some(date(2026, 11, 30)),
                },
                &SuspensionSettings {
                    cumulative,
                    ..SuspensionSettings::default()
                },
            )
            .unwrap()
            .unwrap()
        };
        let mut rules = vec![
            rule(RuleKind::Finedays, "2"),
            rule(RuleKind::Firstremind, "1"),
            rule(RuleKind::Maxsuspensiondays, "6"),
        ];
        let plain = LateSuspension {
            until: date(2026, 11, 12),
            due: date(2026, 11, 2),
            returned: date(2026, 11, 6),
            claimed: None,
            days_late: 4,
            grace: 1,
            days: 2,
            period: 1,
            limited_to: None,
            added_to: None,
            open_days_only: true,
            rule: RuleScopeKey::default(),
        };
        // Three days past the grace, two each: six days, which the maximum of six does not cut.
        assert_eq!(made(&rules, false), plain);
        rules.pop();
        rules.push(rule(RuleKind::Maxsuspensiondays, "5"));
        assert_eq!(
            made(&rules, true),
            LateSuspension {
                until: date(2026, 12, 5),
                limited_to: Some(5),
                added_to: Some(date(2026, 11, 30)),
                ..plain
            }
        );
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
    fn a_missing_open_day_matters_only_when_suspension_days_are_due() {
        use crate::calendar::DatedEntry;

        let closed = (1..=7)
            .map(|day| date(2026, 11, day).weekday())
            .fold(Calendar::always_open(), Calendar::closed_every);
        let rules = [rule(RuleKind::Finedays, "1")];
        let settings = SuspensionSettings::default();
        // No chargeable days even though the loan is overdue.
        assert_eq!(until(&rules, &closed, settings), None);
        let due = on(11, 2);
        let returned = on(11, 6);
        let calendar = closed
            .on(due.date(), DatedEntry::Open)
            .on(returned.date(), DatedEntry::Open);
        let late = LateReturn {
            rules: &rules,
            at: RuleScopeKey::default(),
            due: &due,
            returned: &returned,
            late_until: &returned,
            calendar: &calendar,
            suspended_until: None,
        };
        assert_eq!(
            late_suspension(&late, &settings),
            Err(NoOpenDay {
                from: returned.date()
            })
        );
        let tomorrow = date(2026, 11, 7);
        let ignore = SuspensionSettings {
            calendar: SuspensionsCalendar::Ignore,
            ..settings
        };
        assert_eq!(until(&rules, &calendar, ignore), Some(tomorrow));
        let reopened = calendar.on(tomorrow, DatedEntry::Open);
        assert_eq!(until(&rules, &reopened, settings), Some(tomorrow));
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
    #[test]
    fn a_longest_suspension_of_zero_days_suspends_nobody() {
        let at = RuleScopeKey::default();
        let days = rule(RuleKind::Finedays, "2");
        let told = |rules: &[CirculationRule]| longest_is_zero(rules, &at);
        assert!(!told(&[]) && !told(std::slice::from_ref(&days)));
        assert!(!told(&[rule(RuleKind::Maxsuspensiondays, "0")]), "no days");
        for (longest, zero) in [("0", true), ("", false), ("5", false)] {
            let rules = [days.clone(), rule(RuleKind::Maxsuspensiondays, longest)];
            assert_eq!(told(&rules), zero, "{longest:?}");
        }
    }
}
