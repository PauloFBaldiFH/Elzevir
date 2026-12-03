// SPDX-License-Identifier: GPL-3.0-or-later
//! Notices before and on the due date: each patron's preferences and the notices a day's
//! loans give (docs/specs/circulation/due-notices.md).

use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasher;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::{BranchId, ItemId};
use crate::patron::PatronId;

/// Most days before the due date a notice may go out (Koha: `advance_notices.pl -m`, 30 by
/// default, and the 30 days its forms offer).
pub const MAX_DAYS_BEFORE: u8 = 30;

/// The notice before the due date a patron wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvanceNotice {
    /// Days before the due date, 1 to [`MAX_DAYS_BEFORE`].
    pub days: u8,
    /// One notice for all the loans due that day.
    pub digest: bool,
}

/// The notice on the due date a patron wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueNotice {
    /// One notice for all the loans due that day.
    pub digest: bool,
}

/// A patron's or a category's preferences; `None` is no notice.
///
/// Koha: `borrower_message_preferences` for `Advance_Notice`, `Item_Due` and
/// `Auto_Renewals`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueNotices {
    /// Before the due date.
    pub advance: Option<AdvanceNotice>,
    /// On the due date.
    pub due: Option<DueNotice>,
    /// The result of the automatic renewals (docs/specs/circulation/automatic-renewal.md,
    /// item 9).
    #[serde(default)]
    pub renewal: Option<DueNotice>,
}

/// Why preferences are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum DueNoticesError {
    /// Days before the due date outside 1 to [`MAX_DAYS_BEFORE`].
    #[error("the days before the due date are 1 to 30")]
    Days,
}

/// The preferences, if their days are allowed.
///
/// # Errors
///
/// [`DueNoticesError::Days`] for days outside 1 to [`MAX_DAYS_BEFORE`].
pub const fn checked(notices: DueNotices) -> Result<DueNotices, DueNoticesError> {
    match notices.advance {
        Some(AdvanceNotice { days, .. }) if days == 0 || days > MAX_DAYS_BEFORE => {
            Err(DueNoticesError::Days)
        }
        _ => Ok(notices),
    }
}

/// Which of the two notices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DueNoticeKind {
    /// Before the due date (Koha: `PREDUE`, `PREDUEDGST`).
    Advance,
    /// On the due date (Koha: `DUE`, `DUEDGST`).
    Due,
}

/// A loan out, as the run reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DueLoan {
    /// Whose loan.
    pub patron: PatronId,
    /// Where it was made.
    pub branch: BranchId,
    /// The Item lent.
    pub item: ItemId,
    /// The day it is due, in the library time zone.
    pub due: Date,
}

/// A patron the run may write to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuePatron {
    /// The patron's home branch, which a digest comes from.
    pub home: BranchId,
    /// What the patron wants.
    pub notices: DueNotices,
}

/// One notice the run queues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueNoticeOut {
    /// To whom.
    pub patron: PatronId,
    /// Before or on the due date.
    pub kind: DueNoticeKind,
    /// The branch it comes from.
    pub branch: BranchId,
    /// One notice for all the patron's loans due that day.
    pub digest: bool,
    /// The Items, with their due day, in the order of the loans.
    pub items: Vec<(ItemId, Date)>,
}

/// The notice a loan due in `days` asks for, with whether it is a digest.
fn wanted(notices: DueNotices, days: i32) -> Option<(DueNoticeKind, bool)> {
    if days == 0 {
        return notices.due.map(|due| (DueNoticeKind::Due, due.digest));
    }
    notices
        .advance
        .filter(|advance| i32::from(advance.days) == days)
        .map(|advance| (DueNoticeKind::Advance, advance.digest))
}

/// The notices the loans give `today`: a loan due today gives a due notice to a patron who
/// wants one, and a loan due in exactly the patron's days before gives an advance notice.
/// Without digest each loan has its own notice from its branch; with digest a patron gets
/// one notice of the kind from the home branch with every such loan.
///
/// Koha: `misc/cronjobs/advance_notices.pl -c` with `C4::Circulation::GetUpcomingDueIssues`
/// (`-m 30`, `--frombranch item-issuebranch`) and `send_digests`.
#[must_use]
pub fn due_notices<S: BuildHasher>(
    loans: &[DueLoan],
    patrons: &HashMap<PatronId, DuePatron, S>,
    today: Date,
) -> Vec<DueNoticeOut> {
    let mut single = Vec::new();
    let mut digests: BTreeMap<(PatronId, DueNoticeKind), DueNoticeOut> = BTreeMap::new();
    for loan in loans {
        let days = (loan.due - today).get_days();
        if !(0..=i32::from(MAX_DAYS_BEFORE)).contains(&days) {
            continue;
        }
        let Some(patron) = patrons.get(&loan.patron) else {
            continue;
        };
        let Some((kind, digest)) = wanted(patron.notices, days) else {
            continue;
        };
        if digest {
            digests
                .entry((loan.patron, kind))
                .or_insert_with(|| DueNoticeOut {
                    patron: loan.patron,
                    kind,
                    branch: patron.home,
                    digest: true,
                    items: Vec::new(),
                })
                .items
                .push((loan.item, loan.due));
        } else {
            single.push(DueNoticeOut {
                patron: loan.patron,
                kind,
                branch: loan.branch,
                digest: false,
                items: vec![(loan.item, loan.due)],
            });
        }
    }
    single.extend(digests.into_values());
    single
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    const TODAY: Date = date(2026, 12, 3);
    const ANA: PatronId = PatronId(1);
    const HOME: BranchId = BranchId(10);
    const EAST: BranchId = BranchId(20);

    fn loan(item: i64, branch: BranchId, days: i8) -> DueLoan {
        DueLoan {
            patron: ANA,
            branch,
            item: ItemId(item),
            due: TODAY.checked_add(jiff::Span::new().days(days)).unwrap(),
        }
    }

    fn ana(notices: DueNotices) -> HashMap<PatronId, DuePatron> {
        HashMap::from([(
            ANA,
            DuePatron {
                home: HOME,
                notices,
            },
        )])
    }

    fn before(days: u8, digest: bool) -> DueNotices {
        DueNotices {
            advance: Some(AdvanceNotice { days, digest }),
            due: None,
            renewal: None,
        }
    }

    fn items(notice: &DueNoticeOut) -> Vec<i64> {
        notice.items.iter().map(|(item, _)| item.0).collect()
    }

    #[test]
    fn only_the_exact_days_before_give_a_notice() {
        let loans = [loan(1, EAST, 2), loan(2, EAST, 3), loan(3, EAST, 4)];
        let out = due_notices(&loans, &ana(before(3, false)), TODAY);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, DueNoticeKind::Advance);
        assert_eq!(out[0].branch, EAST);
        assert_eq!(items(&out[0]), [2]);
    }

    #[test]
    fn the_due_day_needs_its_own_preference() {
        let loans = [loan(1, HOME, 0), loan(2, HOME, 1)];
        // "Before" at 1 day says nothing of the loan due today.
        let out = due_notices(&loans, &ana(before(1, false)), TODAY);
        assert_eq!(out.len(), 1);
        assert_eq!(
            (out[0].kind, items(&out[0])),
            (DueNoticeKind::Advance, vec![2])
        );
        let on_the_day = DueNotices {
            advance: None,
            due: Some(DueNotice { digest: false }),
            renewal: None,
        };
        let out = due_notices(&loans, &ana(on_the_day), TODAY);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, DueNoticeKind::Due);
        assert_eq!(items(&out[0]), [1]);
    }

    #[test]
    fn without_digest_each_loan_comes_from_its_branch() {
        let loans = [loan(1, HOME, 3), loan(2, EAST, 3)];
        let out = due_notices(&loans, &ana(before(3, false)), TODAY);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].branch, items(&out[0])), (HOME, vec![1]));
        assert_eq!((out[1].branch, items(&out[1])), (EAST, vec![2]));
    }

    #[test]
    fn a_digest_comes_from_home_with_the_loans_of_that_day_only() {
        let loans = [loan(1, EAST, 3), loan(2, EAST, 5), loan(3, BranchId(30), 3)];
        let out = due_notices(&loans, &ana(before(3, true)), TODAY);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].branch, HOME);
        assert_eq!(items(&out[0]), [1, 3]);
    }

    #[test]
    fn overdue_loans_and_unknown_patrons_give_nothing() {
        let both = DueNotices {
            advance: Some(AdvanceNotice {
                days: 1,
                digest: false,
            }),
            due: Some(DueNotice { digest: true }),
            renewal: None,
        };
        assert!(due_notices(&[loan(1, HOME, -1)], &ana(both), TODAY).is_empty());
        assert!(due_notices(&[loan(1, HOME, 1)], &HashMap::new(), TODAY).is_empty());
    }

    #[test]
    fn days_are_one_to_thirty() {
        assert_eq!(checked(before(0, false)), Err(DueNoticesError::Days));
        assert_eq!(checked(before(31, false)), Err(DueNoticesError::Days));
        assert_eq!(checked(before(30, true)), Ok(before(30, true)));
        assert_eq!(checked(DueNotices::default()), Ok(DueNotices::default()));
    }
}
