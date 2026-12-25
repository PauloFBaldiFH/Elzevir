// SPDX-License-Identifier: GPL-3.0-or-later
//! The most borrowed and the most held titles (docs/specs/opac/showcases-of-use.md): counted
//! over everyone, once a day, with a minimum of patrons so that a title never tells who took
//! it.

use std::sync::{Arc, Mutex, PoisonError};

use elzevir_domain::catalog::{BranchId, InstanceId};
use jiff::Span;
use jiff::civil::Date;

/// The fewest patrons a title needs to be counted (item 3).
pub const FEWEST_PATRONS: u32 = 3;

/// The most titles read, of which a showcase or the page shows the first ones the public
/// sees.
pub const MOST_TITLES: u32 = 300;

/// Most readings kept at once.
const KEPT: usize = 64;

/// What of the use of a title is counted (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Use {
    /// The loans made.
    Borrowed,
    /// The holds placed.
    Held,
}

impl Use {
    /// Every use, in the order they are offered.
    pub const ALL: [Self; 2] = [Self::Borrowed, Self::Held];

    /// Its name in an address and in a page's document.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Borrowed => "borrowed",
            Self::Held => "held",
        }
    }

    /// The use named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|each| each.as_str() == name)
    }
}

/// How far back the use is counted (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UsePeriod {
    /// One month.
    Month,
    /// Three months.
    Quarter,
    /// Six months.
    HalfYear,
    /// Twelve months.
    Year,
}

impl UsePeriod {
    /// Every period, the shortest first.
    pub const ALL: [Self; 4] = [Self::Month, Self::Quarter, Self::HalfYear, Self::Year];

    /// Its months.
    #[must_use]
    pub const fn months(self) -> u8 {
        match self {
            Self::Month => 1,
            Self::Quarter => 3,
            Self::HalfYear => 6,
            Self::Year => 12,
        }
    }

    /// The period of `months`.
    #[must_use]
    pub fn of_months(months: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|each| each.months() == months)
    }

    /// The first day counted when `today` is the day of the count.
    #[must_use]
    pub fn since(self, today: Date) -> Date {
        today.saturating_sub(Span::new().months(i64::from(self.months())))
    }
}

/// What is counted, for how long, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UseAsked {
    /// Loans or holds.
    pub what: Use,
    /// The period.
    pub period: UsePeriod,
    /// Loans made at this branch, or holds to be picked up there; every branch when `None`.
    pub branch: Option<BranchId>,
}

/// The use could not be counted.
#[derive(Debug, thiserror::Error)]
#[error("the use of the titles could not be counted")]
pub struct UseCountError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

/// Counts the use of the titles.
pub trait UseCounts: Send + Sync {
    /// The titles used since the day `since` by [`FEWEST_PATRONS`] patrons or more, the most
    /// used first, at most [`MOST_TITLES`].
    ///
    /// # Errors
    ///
    /// When the database cannot be read.
    fn most_used(&self, asked: UseAsked, since: Date) -> Result<Vec<InstanceId>, UseCountError>;
}

/// The counts of one day, each read when first asked for.
#[derive(Debug, Default)]
struct Kept {
    day: Option<Date>,
    counts: Vec<(UseAsked, Arc<[InstanceId]>)>,
}

/// Reads the most used titles and keeps them for the day (item 4): a busy home does not
/// count on each visit, and nobody sees the order move right after a loan.
pub struct PopularTitles {
    counts: Arc<dyn UseCounts>,
    kept: Mutex<Kept>,
}

impl std::fmt::Debug for PopularTitles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PopularTitles")
            .field("kept", &self.kept)
            .finish_non_exhaustive()
    }
}

impl PopularTitles {
    /// The titles counted by `counts`.
    #[must_use]
    pub fn new(counts: Arc<dyn UseCounts>) -> Self {
        Self {
            counts,
            kept: Mutex::default(),
        }
    }

    /// The most used titles of `asked`, as counted on the day `today`.
    ///
    /// # Errors
    ///
    /// When the database cannot be read; nothing is kept then.
    pub fn read(&self, asked: UseAsked, today: Date) -> Result<Arc<[InstanceId]>, UseCountError> {
        // A poisoned lock only means an earlier read panicked: what it kept is whole. The
        // lock is held while counting, so a burst of visits counts once.
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.day != Some(today) {
            *kept = Kept {
                day: Some(today),
                counts: Vec::new(),
            };
        }
        if let Some((_, titles)) = kept.counts.iter().find(|(at, _)| *at == asked) {
            return Ok(Arc::clone(titles));
        }
        let titles: Arc<[InstanceId]> = self
            .counts
            .most_used(asked, asked.period.since(today))?
            .into();
        if kept.counts.len() >= KEPT {
            kept.counts.clear();
        }
        kept.counts.push((asked, Arc::clone(&titles)));
        Ok(titles)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use jiff::civil::date;

    use super::*;

    /// Gives, as the only title, how many times it was asked.
    struct Asked(AtomicI64);

    impl UseCounts for Asked {
        fn most_used(&self, _: UseAsked, _: Date) -> Result<Vec<InstanceId>, UseCountError> {
            Ok(vec![InstanceId(self.0.fetch_add(1, Ordering::SeqCst) + 1)])
        }
    }

    const ASKED: UseAsked = UseAsked {
        what: Use::Borrowed,
        period: UsePeriod::Month,
        branch: None,
    };

    #[test]
    fn the_count_of_a_day_is_read_once() {
        let popular = PopularTitles::new(Arc::new(Asked(AtomicI64::new(0))));
        let read = |asked, day| popular.read(asked, day).unwrap()[0].0;
        let today = date(2026, 12, 24);
        assert_eq!((read(ASKED, today), read(ASKED, today)), (1, 1));
        let held = UseAsked {
            what: Use::Held,
            ..ASKED
        };
        assert_eq!((read(held, today), read(ASKED, today)), (2, 1));
        assert_eq!(read(ASKED, date(2026, 12, 25)), 3);
    }

    #[test]
    fn a_period_goes_back_by_whole_months() {
        let last = date(2026, 3, 31);
        assert_eq!(UsePeriod::Month.since(last), date(2026, 2, 28));
        assert_eq!(UsePeriod::Year.since(last), date(2025, 3, 31));
        for period in UsePeriod::ALL {
            assert_eq!(UsePeriod::of_months(period.months()), Some(period));
        }
        assert_eq!(UsePeriod::of_months(2), None);
        for each in Use::ALL {
            assert_eq!(Use::from_name(each.as_str()), Some(each));
        }
    }
}
