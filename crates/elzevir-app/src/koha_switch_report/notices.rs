// SPDX-License-Identifier: GPL-3.0-or-later
//! What the switch changes for patrons and Items that Koha did another way, each with how
//! many it touches (docs/specs/migration/koha-cutover.md, item 11c). The three lists speak
//! of settings; this speaks of people and books.

use jiff::civil::{Date, DateTime};
use jiff::{ToSpan, Zoned};
use serde::{Deserialize, Serialize};

use crate::koha_migration::KohaPlan;
use crate::koha_prefs::{ExpiredPatrons, TurnedOff};
use elzevir_domain::long_overdue::DEFAULT_MAX_DAYS;

/// One of those changes. It has counts, the names of settings and Koha's codes, and never
/// a patron's value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwitchNotice {
    /// Expired patrons are not anonymized until the library turns it on.
    AnonymizationOff {
        /// The days written for the library to turn on.
        days: u32,
        /// Whether Koha locked expired accounts, without which it anonymized none of them.
        locked_first: bool,
        /// The patrons it would reach on the first day.
        patrons: u64,
    },
    /// Items long overdue do not become lost until the library turns it on.
    LongOverdueOff {
        /// The days past due.
        days: u32,
        /// The loans it would reach on the first day.
        loans: u64,
    },
}

/// The changes the dump alone tells, in the order they are read.
#[must_use]
pub fn of_the_dump(plan: &KohaPlan, off: TurnedOff) -> Vec<SwitchNotice> {
    let mut notices = Vec::new();
    if let Some(expired) = off.anonymization {
        notices.push(anonymization(plan, expired));
    }
    if let Some(days) = off.long_overdue {
        notices.push(long_overdue(plan, days));
    }
    notices
}

fn count(items: usize) -> u64 {
    u64::try_from(items).unwrap_or(u64::MAX)
}

/// The day `days` before the dump was read.
fn before(plan: &KohaPlan, days: u32) -> Option<Date> {
    plan.read_on?.checked_sub(i64::from(days).days()).ok()
}

fn anonymization(plan: &KohaPlan, expired: ExpiredPatrons) -> SwitchNotice {
    let days = expired.days();
    let reached = before(plan, days).map_or(0, |limit| {
        plan.patrons
            .iter()
            .filter(|patron| patron.expires.is_some_and(|expires| expires <= limit))
            .count()
    });
    SwitchNotice::AnonymizationOff {
        days,
        locked_first: expired.locked_after.is_some(),
        patrons: count(reached),
    }
}

/// Koha: `misc/cronjobs/longoverdue.pl`, from midnight to midnight.
fn long_overdue(plan: &KohaPlan, days: u32) -> SwitchNotice {
    let (from, until) = (before(plan, DEFAULT_MAX_DAYS), before(plan, days));
    let reached = plan
        .loans
        .iter()
        .filter_map(|loan| due_day(&loan.due))
        .filter(|due| {
            from.is_some_and(|from| *due >= from) && until.is_some_and(|until| *due < until)
        })
        .count();
    SwitchNotice::LongOverdueOff {
        days,
        loans: count(reached),
    }
}

/// The day a loan is due, in the library's zone.
fn due_day(due: &str) -> Option<Date> {
    due.parse::<Zoned>()
        .map(|due| due.date())
        .or_else(|_| due.parse::<DateTime>().map(DateTime::date))
        .ok()
}
