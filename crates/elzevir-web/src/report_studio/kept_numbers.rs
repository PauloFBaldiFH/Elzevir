// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbers of the manager's page that took long to count, kept for some minutes
//! (docs/specs/operations/reports.md, "Manager's page", item 8).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::reports::run::ReportPage;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use jiff::civil::{Date, Time};

/// For how long a number is shown again without being counted.
const KEPT: Duration = Duration::from_mins(5);

/// What takes less than this is counted every time.
const LONG: Duration = Duration::from_millis(250);

/// How many are kept: the numbers of the page for some dozen accounts.
const MOST: usize = 256;

/// Whose number it is and of what. Another account, or the same with other permissions or
/// report branches, has a number of its own, and the next day has another.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Whose {
    pub(super) operator: StaffId,
    pub(super) permissions: BTreeSet<Permission>,
    pub(super) branches: Vec<BranchId>,
    pub(super) day: Date,
    pub(super) definition: String,
}

struct Kept {
    since: Instant,
    at: Time,
    page: ReportPage,
}

/// The numbers kept, in memory only.
#[derive(Default)]
pub(crate) struct KeptNumbers(Mutex<HashMap<Whose, Kept>>);

impl KeptNumbers {
    /// The number counted a few minutes ago, with the time it was counted.
    pub(super) fn of(&self, whose: &Whose, now: Instant) -> Option<(ReportPage, Time)> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let found = kept.get(whose)?;
        (now.saturating_duration_since(found.since) < KEPT).then(|| (found.page.clone(), found.at))
    }

    /// Keeps a number that took `took` to count, when that was long.
    pub(super) fn keep(
        &self,
        whose: Whose,
        page: &ReportPage,
        took: Duration,
        (now, at): (Instant, Time),
    ) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if took < LONG {
            kept.remove(&whose);
            return;
        }
        kept.retain(|_, one| now.saturating_duration_since(one.since) < KEPT);
        if kept.len() < MOST || kept.contains_key(&whose) {
            let page = page.clone();
            kept.insert(
                whose,
                Kept {
                    since: now,
                    at,
                    page,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(total: u64) -> ReportPage {
        ReportPage {
            heads: Vec::new(),
            lines: Vec::new(),
            total,
            totals: None,
            drawn: Vec::new(),
            keys: elzevir_app::reports::run::Keys::default(),
            branches: None,
            personal: Vec::new(),
        }
    }

    fn whose(operator: i64, branches: &[i64]) -> Whose {
        Whose {
            operator: StaffId(operator),
            permissions: [Permission::ReportStudio].into(),
            branches: branches.iter().copied().map(BranchId).collect(),
            day: jiff::civil::date(2027, 1, 4),
            definition: "{}".to_owned(),
        }
    }

    #[test]
    fn a_number_that_took_long_is_shown_again_for_five_minutes() {
        let (kept, start) = (KeptNumbers::default(), Instant::now());
        let at = jiff::civil::time(14, 32, 0, 0);
        kept.keep(whose(1, &[7]), &page(9), LONG, (start, at));
        let again = |after| kept.of(&whose(1, &[7]), start + after);
        assert_eq!(again(Duration::from_secs(299)), Some((page(9), at)));
        assert_eq!(again(KEPT), None);
    }

    #[test]
    fn it_is_only_for_the_account_with_the_same_permissions_and_branches_and_day() {
        let (kept, start) = (KeptNumbers::default(), Instant::now());
        kept.keep(whose(1, &[7]), &page(9), LONG, (start, Time::midnight()));
        let mut fewer = whose(1, &[7]);
        fewer.permissions.clear();
        let mut tomorrow = whose(1, &[7]);
        tomorrow.day = jiff::civil::date(2027, 1, 5);
        for other in [whose(2, &[7]), whose(1, &[]), fewer, tomorrow] {
            assert_eq!(kept.of(&other, start), None);
        }
    }

    #[test]
    fn a_number_that_is_quick_to_count_is_never_kept() {
        let (kept, start) = (KeptNumbers::default(), Instant::now());
        let moment = (start, Time::midnight());
        kept.keep(whose(1, &[]), &page(9), LONG, moment);
        kept.keep(whose(1, &[]), &page(8), Duration::from_millis(3), moment);
        assert_eq!(kept.of(&whose(1, &[]), start), None);
    }
}
