// SPDX-License-Identifier: GPL-3.0-or-later
//! For how long the result of a report is kept (docs/specs/operations/reports.md, "Kept
//! results", item 5).

use jiff::ToSpan;
use jiff::civil::Date;

/// The times the library chooses from. Those offered for a result with something personal of a
/// patron never are without limit, which the choice registry decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptFor {
    /// One week.
    Days7,
    /// Fifteen days.
    Days15,
    /// Thirty days, what a result with a patron starts with.
    Days30,
    /// Sixty days.
    Days60,
    /// Ninety days.
    Days90,
    /// Half a year.
    Days180,
    /// One year.
    Days365,
    /// Two years.
    Years2,
    /// Five years.
    Years5,
    /// Until somebody deletes it, what a result without patrons starts with.
    NoLimit,
}

impl KeptFor {
    /// The name the choice is stored under and the registry declares.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Days7 => "days_7",
            Self::Days15 => "days_15",
            Self::Days30 => "days_30",
            Self::Days60 => "days_60",
            Self::Days90 => "days_90",
            Self::Days180 => "days_180",
            Self::Days365 => "days_365",
            Self::Years2 => "years_2",
            Self::Years5 => "years_5",
            Self::NoLimit => "no_limit",
        }
    }

    /// The time named `name`, if any.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"days_7" => Some(Self::Days7),
            b"days_15" => Some(Self::Days15),
            b"days_30" => Some(Self::Days30),
            b"days_60" => Some(Self::Days60),
            b"days_90" => Some(Self::Days90),
            b"days_180" => Some(Self::Days180),
            b"days_365" => Some(Self::Days365),
            b"years_2" => Some(Self::Years2),
            b"years_5" => Some(Self::Years5),
            b"no_limit" => Some(Self::NoLimit),
            _ => None,
        }
    }

    const fn days(self) -> Option<i32> {
        match self {
            Self::Days7 => Some(7),
            Self::Days15 => Some(15),
            Self::Days30 => Some(30),
            Self::Days60 => Some(60),
            Self::Days90 => Some(90),
            Self::Days180 => Some(180),
            Self::Days365 => Some(365),
            Self::Years2 => Some(730),
            Self::Years5 => Some(1826),
            Self::NoLimit => None,
        }
    }

    /// The first day a result of `ran_on` is no longer kept, when there is one.
    #[must_use]
    pub fn until(self, ran_on: Date) -> Option<Date> {
        self.days().map(|days| ran_on.saturating_add(days.days()))
    }

    /// The last day whose results are no longer kept `today`, when there is one.
    #[must_use]
    pub fn over(self, today: Date) -> Option<Date> {
        self.days().map(|days| today.saturating_sub(days.days()))
    }
}

#[cfg(test)]
mod tests {
    use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
    use jiff::civil::date;

    use super::KeptFor;

    #[test]
    fn a_result_with_a_patron_always_ends() {
        for (choice, ends) in [
            (ChoiceKey::KeptPatronReports, true),
            (ChoiceKey::KeptReports, false),
        ] {
            let ChoiceType::Options { values, .. } = choice.info().value else {
                panic!("the choice is a list");
            };
            let times: Vec<_> = (values.iter())
                .map(|name| KeptFor::from_name(name).unwrap())
                .collect();
            for (time, name) in times.iter().zip(values) {
                assert_eq!(time.name(), *name);
            }
            assert_eq!(times.iter().all(|time| time.days().is_some()), ends);
        }
        assert_eq!(KeptFor::from_name("days_0"), None);
    }

    #[test]
    fn it_ends_on_the_day_it_says() {
        let ran_on = date(2026, 1, 31);
        assert_eq!(KeptFor::Days30.until(ran_on), Some(date(2026, 3, 2)));
        assert_eq!(
            KeptFor::Days30.over(date(2026, 3, 1)),
            Some(date(2026, 1, 30))
        );
        assert_eq!(KeptFor::Days30.over(date(2026, 3, 2)), Some(ran_on));
        assert_eq!(KeptFor::NoLimit.until(ran_on), None);
        assert_eq!(
            KeptFor::Years5.until(date(9999, 12, 1)),
            Some(jiff::civil::Date::MAX)
        );
    }
}
