// SPDX-License-Identifier: GPL-3.0-or-later
//! When a serial's issues come out (docs/specs/serials/frequencies-and-patterns.md,
//! items 1 to 5).

use std::num::NonZeroU8;

/// Most issues in a unit, and most units between two issues (item 1).
pub const MAX_COUNT: u8 = 99;

/// The span a frequency counts in (Koha: `subscription_frequencies.unit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum TimeUnit {
    /// A day.
    Day,
    /// A week of 7 days.
    Week,
    /// A calendar month.
    Month,
    /// A calendar year.
    Year,
}

impl TimeUnit {
    /// Every unit, shortest first.
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Year];

    /// The unit as stored, Koha's name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    /// The unit stored as `text`, ignoring case as Koha does (`lc $frequency->{unit}`).
    #[must_use]
    pub fn from_name(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
            _ => None,
        }
    }
}

/// A count of 1 to [`MAX_COUNT`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Count(NonZeroU8);

impl Count {
    /// One.
    pub const ONE: Self = Self(NonZeroU8::MIN);

    /// `value`, when it is 1 to [`MAX_COUNT`].
    #[must_use]
    pub fn new(value: i64) -> Option<Self> {
        u8::try_from(value)
            .ok()
            .filter(|count| *count <= MAX_COUNT)
            .and_then(NonZeroU8::new)
            .map(Self)
    }

    /// The count.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0.get()
    }
}

/// A count of 2 to [`MAX_COUNT`]: the issues of a unit that has several.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Several(Count);

impl Several {
    /// `count`, when it is 2 or more.
    #[must_use]
    pub const fn new(count: Count) -> Option<Self> {
        if count.get() > 1 {
            Some(Self(count))
        } else {
            None
        }
    }

    /// The count.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0.get()
    }
}

/// A frequency's rule (item 1). More than one issue per unit together with more than one
/// unit per issue has no value here (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FrequencyRule {
    /// No date can be predicted.
    Irregular,
    /// Several issues in each unit; `issues` is at least 2.
    IssuesPerUnit {
        /// The unit.
        unit: TimeUnit,
        /// Issues in each unit, 2 or more.
        issues: Several,
    },
    /// One issue every `units` units.
    OneEvery {
        /// The unit.
        unit: TimeUnit,
        /// Units between two issues, 1 or more.
        units: Count,
    },
}

/// Why a frequency's rule was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, thiserror::Error)]
pub enum RuleRefusal {
    /// A count is below 1 or above [`MAX_COUNT`].
    #[error("a count must be 1 to {MAX_COUNT}")]
    BadCount,
    /// Both counts are above 1 (item 2).
    #[error("one of issues per unit and units per issue must be 1")]
    BothAboveOne,
    /// The unit is none of day, week, month or year.
    #[error("unknown unit")]
    UnknownUnit,
}

impl RuleRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadCount => "serial-frequency-bad-count",
            Self::BothAboveOne => "serial-frequency-both-above-one",
            Self::UnknownUnit => "serial-frequency-unknown-unit",
        }
    }
}

impl FrequencyRule {
    /// The rule Koha stores as `unit`, `issuesperunit` and `unitsperissue`. An empty unit
    /// is irregular, whatever the counts (Koha tests only `unit`).
    ///
    /// # Errors
    ///
    /// [`RuleRefusal`] for an unknown unit, a count out of range, or both counts above 1.
    pub fn from_koha(
        unit: Option<&str>,
        issues_per_unit: i64,
        units_per_issue: i64,
    ) -> Result<Self, RuleRefusal> {
        let Some(unit) = unit.map(str::trim).filter(|unit| !unit.is_empty()) else {
            return Ok(Self::Irregular);
        };
        let unit = TimeUnit::from_name(unit).ok_or(RuleRefusal::UnknownUnit)?;
        let issues = Count::new(issues_per_unit).ok_or(RuleRefusal::BadCount)?;
        let units = Count::new(units_per_issue).ok_or(RuleRefusal::BadCount)?;
        match (Several::new(issues), units.get() > 1) {
            (Some(_), true) => Err(RuleRefusal::BothAboveOne),
            (Some(issues), false) => Ok(Self::IssuesPerUnit { unit, issues }),
            (None, _) => Ok(Self::OneEvery { unit, units }),
        }
    }

    /// The rule as Koha stores it: unit, issues per unit and units per issue.
    #[must_use]
    pub const fn to_koha(self) -> (Option<TimeUnit>, u8, u8) {
        match self {
            Self::Irregular => (None, 1, 1),
            Self::IssuesPerUnit { unit, issues } => (Some(unit), issues.get(), 1),
            Self::OneEvery { unit, units } => (Some(unit), 1, units.get()),
        }
    }
}

/// Koha's 13 factory frequencies, in Koha's order (item 4,
/// `installer/data/mysql/en/mandatory/sample_frequencies.yml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FactoryFrequency {
    /// 2 per day.
    TwicePerDay,
    /// 1 per day.
    Daily,
    /// 3 per week.
    ThricePerWeek,
    /// 1 per week.
    Weekly,
    /// 1 every 2 weeks.
    EveryTwoWeeks,
    /// 1 every 3 weeks.
    EveryThreeWeeks,
    /// 1 per month.
    Monthly,
    /// 1 every 2 months.
    EveryTwoMonths,
    /// 1 every 3 months.
    EveryThreeMonths,
    /// 2 per year, stored as one every 6 months.
    TwicePerYear,
    /// 1 per year.
    Yearly,
    /// 1 every 2 years.
    EveryTwoYears,
    /// Irregular.
    Irregular,
}

impl FactoryFrequency {
    /// Every factory frequency, in Koha's order.
    pub const ALL: [Self; 13] = [
        Self::TwicePerDay,
        Self::Daily,
        Self::ThricePerWeek,
        Self::Weekly,
        Self::EveryTwoWeeks,
        Self::EveryThreeWeeks,
        Self::Monthly,
        Self::EveryTwoMonths,
        Self::EveryThreeMonths,
        Self::TwicePerYear,
        Self::Yearly,
        Self::EveryTwoYears,
        Self::Irregular,
    ];

    /// The key stored for the row and the end of its Fluent key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::TwicePerDay => "twice-per-day",
            Self::Daily => "daily",
            Self::ThricePerWeek => "thrice-per-week",
            Self::Weekly => "weekly",
            Self::EveryTwoWeeks => "every-two-weeks",
            Self::EveryThreeWeeks => "every-three-weeks",
            Self::Monthly => "monthly",
            Self::EveryTwoMonths => "every-two-months",
            Self::EveryThreeMonths => "every-three-months",
            Self::TwicePerYear => "twice-per-year",
            Self::Yearly => "yearly",
            Self::EveryTwoYears => "every-two-years",
            Self::Irregular => "irregular",
        }
    }

    /// The factory frequency stored as `key`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|factory| factory.key() == key)
    }

    /// The factory rule, Koha's numbers.
    #[must_use]
    pub const fn rule(self) -> FrequencyRule {
        let (unit, issues, units) = match self {
            Self::TwicePerDay => (TimeUnit::Day, 2, 1),
            Self::Daily => (TimeUnit::Day, 1, 1),
            Self::ThricePerWeek => (TimeUnit::Week, 3, 1),
            Self::Weekly => (TimeUnit::Week, 1, 1),
            Self::EveryTwoWeeks => (TimeUnit::Week, 1, 2),
            Self::EveryThreeWeeks => (TimeUnit::Week, 1, 3),
            Self::Monthly => (TimeUnit::Month, 1, 1),
            Self::EveryTwoMonths => (TimeUnit::Month, 1, 2),
            Self::EveryThreeMonths => (TimeUnit::Month, 1, 3),
            Self::TwicePerYear => (TimeUnit::Month, 1, 6),
            Self::Yearly => (TimeUnit::Year, 1, 1),
            Self::EveryTwoYears => (TimeUnit::Year, 1, 2),
            Self::Irregular => return FrequencyRule::Irregular,
        };
        match (NonZeroU8::new(issues), NonZeroU8::new(units)) {
            (Some(issues), _) if issues.get() > 1 => FrequencyRule::IssuesPerUnit {
                unit,
                issues: Several(Count(issues)),
            },
            (_, Some(units)) => FrequencyRule::OneEvery {
                unit,
                units: Count(units),
            },
            // Every count above is a non-zero literal, so this arm is never taken.
            _ => FrequencyRule::Irregular,
        }
    }

    /// The first factory frequency with `rule`, if any (item 22). "2 per year" and
    /// "1 every 6 months" share a rule, and only the first exists among the factory rows.
    #[must_use]
    pub fn with_rule(rule: FrequencyRule) -> Option<Self> {
        Self::ALL.into_iter().find(|factory| factory.rule() == rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(value: i64) -> Count {
        Count::new(value).unwrap()
    }

    #[test]
    fn koha_triples_read_as_one_rule() {
        assert_eq!(
            FrequencyRule::from_koha(None, 1, 1),
            Ok(FrequencyRule::Irregular)
        );
        assert_eq!(
            FrequencyRule::from_koha(Some(" "), 5, 7),
            Ok(FrequencyRule::Irregular)
        );
        assert_eq!(
            FrequencyRule::from_koha(Some("Week"), 3, 1),
            Ok(FrequencyRule::IssuesPerUnit {
                unit: TimeUnit::Week,
                issues: Several::new(count(3)).unwrap()
            })
        );
        assert_eq!(
            FrequencyRule::from_koha(Some("month"), 1, 6),
            Ok(FrequencyRule::OneEvery {
                unit: TimeUnit::Month,
                units: count(6)
            })
        );
        assert_eq!(
            FrequencyRule::from_koha(Some("year"), 1, 1),
            Ok(FrequencyRule::OneEvery {
                unit: TimeUnit::Year,
                units: Count::ONE
            })
        );
    }

    #[test]
    fn koha_triples_that_no_rule_holds_are_refused() {
        assert_eq!(
            FrequencyRule::from_koha(Some("week"), 2, 2),
            Err(RuleRefusal::BothAboveOne)
        );
        assert_eq!(
            FrequencyRule::from_koha(Some("week"), 0, 1),
            Err(RuleRefusal::BadCount)
        );
        assert_eq!(
            FrequencyRule::from_koha(Some("week"), 1, 100),
            Err(RuleRefusal::BadCount)
        );
        assert_eq!(
            FrequencyRule::from_koha(Some("fortnight"), 1, 1),
            Err(RuleRefusal::UnknownUnit)
        );
    }

    #[test]
    fn the_factory_rows_are_kohas() {
        let koha = [
            (Some(TimeUnit::Day), 2, 1),
            (Some(TimeUnit::Day), 1, 1),
            (Some(TimeUnit::Week), 3, 1),
            (Some(TimeUnit::Week), 1, 1),
            (Some(TimeUnit::Week), 1, 2),
            (Some(TimeUnit::Week), 1, 3),
            (Some(TimeUnit::Month), 1, 1),
            (Some(TimeUnit::Month), 1, 2),
            (Some(TimeUnit::Month), 1, 3),
            (Some(TimeUnit::Month), 1, 6),
            (Some(TimeUnit::Year), 1, 1),
            (Some(TimeUnit::Year), 1, 2),
            (None, 1, 1),
        ];
        let factory: Vec<_> = FactoryFrequency::ALL
            .iter()
            .map(|row| row.rule().to_koha())
            .collect();
        assert_eq!(factory, koha);
        for row in FactoryFrequency::ALL {
            assert_eq!(FactoryFrequency::from_key(row.key()), Some(row));
            assert_eq!(FactoryFrequency::with_rule(row.rule()), Some(row));
        }
    }

    proptest::proptest! {
        #[test]
        fn every_rule_survives_the_koha_columns(unit in 0_u8..5, issues in 1_i64..=99, units in 1_i64..=99) {
            let name = [None, Some("day"), Some("week"), Some("month"), Some("year")][usize::from(unit)];
            if let Ok(rule) = FrequencyRule::from_koha(name, issues, units) {
                let (unit, issues, units) = rule.to_koha();
                let back = FrequencyRule::from_koha(unit.map(TimeUnit::as_str), issues.into(), units.into());
                proptest::prop_assert_eq!(back, Ok(rule));
            }
        }
    }
}
