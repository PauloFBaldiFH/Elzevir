// SPDX-License-Identifier: GPL-3.0-or-later
//! How long the bin keeps what was deleted from the catalog before it is listed for review
//! (docs/specs/catalog/record-bin.md, items 47 and 48).

use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// The period the library chose: a number of days, or for ever.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum BinPeriod {
    /// Nothing is ever past its period. The default, as in a new Koha, which purges its
    /// deleted records only when a job is scheduled to.
    #[default]
    ForEver,
    /// So many days.
    Days(BinDays),
}

/// A number of days from 1 to [`BinDays::MOST`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BinDays(u16);

impl BinDays {
    /// A hundred years.
    pub const MOST: u16 = 36_500;

    /// How many.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl BinPeriod {
    /// The period of `days`, where 0 is for ever; `None` above [`BinDays::MOST`].
    #[must_use]
    pub fn from_days(days: u32) -> Option<Self> {
        match u16::try_from(days).ok()? {
            0 => Some(Self::ForEver),
            days if days <= BinDays::MOST => Some(Self::Days(BinDays(days))),
            _ => None,
        }
    }

    /// The number it is kept as: 0 for ever.
    #[must_use]
    pub const fn days(self) -> u16 {
        match self {
            Self::ForEver => 0,
            Self::Days(days) => days.0,
        }
    }

    /// The last day whose deletions are past the period on `today`: deleted before `today`
    /// less the days, so a period of 1 day ends when a whole day has gone by. `None` when
    /// nothing can be. Koha: `Koha::Objects::filter_by_last_update` with `days`.
    #[must_use]
    pub fn past_until(self, today: Date) -> Option<Date> {
        let Self::Days(days) = self else {
            return None;
        };
        today.checked_sub((i64::from(days.0) + 1).days()).ok()
    }
}

/// A number of days above [`BinDays::MOST`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0} days is more than a bin keeps")]
pub struct TooManyDays(pub u32);

impl TryFrom<u32> for BinPeriod {
    type Error = TooManyDays;

    fn try_from(days: u32) -> Result<Self, TooManyDays> {
        Self::from_days(days).ok_or(TooManyDays(days))
    }
}

impl From<BinPeriod> for u32 {
    fn from(period: BinPeriod) -> Self {
        Self::from(period.days())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn zero_is_for_ever_and_a_century_the_most() {
        assert_eq!(BinPeriod::from_days(0), Some(BinPeriod::ForEver));
        assert_eq!(BinPeriod::from_days(36_501), None);
        assert_eq!(BinPeriod::from_days(u32::MAX), None);
        for days in [0, 1, 90, 36_500] {
            let period = BinPeriod::from_days(days).unwrap();
            assert_eq!(u32::from(period.days()), days);
        }
        assert_eq!(BinPeriod::default(), BinPeriod::ForEver);
    }

    /// Koha compares with `<` against the day `days` ago.
    #[test]
    fn what_was_deleted_before_the_day_so_long_ago_is_past() {
        let today = date(2026, 12, 22);
        let until = |days| BinPeriod::from_days(days).unwrap().past_until(today);
        assert_eq!(until(0), None);
        assert_eq!(until(1), Some(date(2026, 12, 20)));
        assert_eq!(until(90), Some(date(2026, 9, 22)));
        assert_eq!(until(36_500), Some(date(1927, 1, 15)));
    }

    #[test]
    fn a_day_before_every_date_is_no_day() {
        let period = BinPeriod::from_days(1).unwrap();
        assert_eq!(period.past_until(Date::MIN), None);
    }
}
