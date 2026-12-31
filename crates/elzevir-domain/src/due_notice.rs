// SPDX-License-Identifier: GPL-3.0-or-later
//! Notices before and on the due date: each patron's preferences and the notices a day's
//! loans give (docs/specs/circulation/due-notices.md), and the preferences of the other
//! messages (docs/specs/circulation/message-preferences.md).

use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasher;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::catalog::{BranchId, ItemId};
use crate::patron::PatronId;

/// Most days before the due date a notice may go out (Koha: `advance_notices.pl -m`, 30 by
/// default, and the 30 days its forms offer).
pub const MAX_DAYS_BEFORE: u8 = 30;

/// How a message goes; neither is no message (message-preferences.md, item 2).
///
/// Koha: `borrower_message_transport_preferences`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transports {
    /// By e-mail.
    pub email: bool,
    /// By SMS.
    pub sms: bool,
}

impl Transports {
    /// By e-mail only, the only transport before message preferences.
    pub const EMAIL: Self = Self {
        email: true,
        sms: false,
    };

    /// Whether the message goes at all.
    #[must_use]
    pub const fn any(self) -> bool {
        self.email || self.sms
    }
}

impl Default for Transports {
    fn default() -> Self {
        Self::EMAIL
    }
}

/// The notice before the due date a patron wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvanceNotice {
    /// Days before the due date, 1 to [`MAX_DAYS_BEFORE`].
    pub days: u8,
    /// One notice for all the loans due that day.
    pub digest: bool,
    /// How it goes.
    #[serde(default)]
    pub by: Transports,
}

impl AdvanceNotice {
    /// By e-mail, `days` before the due date.
    #[must_use]
    pub const fn email(days: u8, digest: bool) -> Self {
        Self {
            days,
            digest,
            by: Transports::EMAIL,
        }
    }
}

/// A message a patron wants, other than the notice before the due date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueNotice {
    /// One message for all the loans of the day.
    pub digest: bool,
    /// How it goes.
    #[serde(default)]
    pub by: Transports,
}

impl DueNotice {
    /// By e-mail.
    #[must_use]
    pub const fn email(digest: bool) -> Self {
        Self {
            digest,
            by: Transports::EMAIL,
        }
    }
}

/// A patron's or a category's message preferences; `None` is no message.
///
/// Koha: `borrower_message_preferences` for `Advance_Notice`, `Item_Due`, `Auto_Renewals`,
/// `Hold_Filled`, `Hold_Reminder`, `Item_Checkout`, `Item_Check_in`, `Patron_Expiry` and
/// `Recall_Requested`; Koha
/// has no preference for the suggestion letters, which it sends by e-mail to every reader (`ModSuggestion`), nor for
/// the new-issue alert, which it sends by e-mail to every requester (`SendAlerts`).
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
    /// A hold waiting for pickup (message-preferences.md, item 7).
    #[serde(default)]
    pub hold: Option<DueNotice>,
    /// A checkout or renewal at the desk; never a digest.
    #[serde(default)]
    pub checkout: Option<DueNotice>,
    /// A check-in; never a digest.
    #[serde(default)]
    pub checkin: Option<DueNotice>,
    /// The library's answer to a purchase suggestion: accepted, declined, ordered or
    /// available (docs/specs/acquisitions/suggestions.md, item 24); never a digest.
    #[serde(default)]
    pub suggestion: Option<DueNotice>,
    /// The alert of a new serial issue the patron asked for
    /// (docs/specs/serials/history-and-alerts.md, item 28); never a digest.
    #[serde(default)]
    pub serial: Option<DueNotice>,
    /// The enrolment is about to end (Koha: `Patron_Expiry`;
    /// docs/specs/circulation/expiry-notices.md, item 2); never a digest.
    #[serde(default)]
    pub expiry: Option<DueNotice>,
    /// A hold still waits and its last day comes (Koha: `Hold_Reminder`;
    /// docs/specs/circulation/hold-reminder.md, item 2); never a digest.
    #[serde(default)]
    pub hold_reminder: Option<DueNotice>,
    /// What becomes of a request to another library (Koha: `Ill_ready`, `Ill_unavailable` and
    /// `Ill_update`; docs/specs/circulation/interlibrary-loan.md, item 60); never a digest.
    #[serde(default)]
    pub request: Option<DueNotice>,
    /// Somebody asked for a loan to be returned sooner, so its due date changed (Koha:
    /// `Recall_Requested`; docs/specs/circulation/recall.md, item 28); never a digest.
    #[serde(default)]
    pub recall: Option<DueNotice>,
}

/// Why preferences are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum DueNoticesError {
    /// Days before the due date outside 1 to [`MAX_DAYS_BEFORE`].
    #[error("the days before the due date are 1 to 30")]
    Days,
    /// A digest of the checkout, check-in, suggestion, serial, enrolment, hold reminder,
    /// request or recall message, which have none.
    #[error(
        "the checkout, check-in, suggestion, serial, enrolment, hold reminder, request and recall messages have no digest"
    )]
    Digest,
}

/// The preferences, if their days are allowed.
///
/// # Errors
///
/// [`DueNoticesError::Days`] for days outside 1 to [`MAX_DAYS_BEFORE`], and
/// [`DueNoticesError::Digest`] for a digest of the checkout, check-in, suggestion or serial
/// message. A preference without a transport is dropped, as no preference.
pub fn checked(mut notices: DueNotices) -> Result<DueNotices, DueNoticesError> {
    if let Some(AdvanceNotice { days, .. }) = notices.advance
        && (days == 0 || days > MAX_DAYS_BEFORE)
    {
        return Err(DueNoticesError::Days);
    }
    if [
        notices.checkout,
        notices.checkin,
        notices.suggestion,
        notices.serial,
        notices.expiry,
        notices.hold_reminder,
        notices.request,
        notices.recall,
    ]
    .iter()
    .flatten()
    .any(|notice| notice.digest)
    {
        return Err(DueNoticesError::Digest);
    }
    notices.advance = notices.advance.filter(|notice| notice.by.any());
    for notice in [
        &mut notices.due,
        &mut notices.renewal,
        &mut notices.hold,
        &mut notices.checkout,
        &mut notices.checkin,
        &mut notices.suggestion,
        &mut notices.serial,
        &mut notices.expiry,
        &mut notices.hold_reminder,
        &mut notices.request,
        &mut notices.recall,
    ] {
        *notice = notice.filter(|notice| notice.by.any());
    }
    Ok(notices)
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
    /// How it goes: one notice is queued for each transport.
    pub by: Transports,
}

/// The notice a loan due in `days` asks for, with whether it is a digest and how it goes.
/// The one before the due date also goes when its day was one of the `days_since` the last run
/// that nobody looked at.
fn wanted(
    notices: DueNotices,
    days: i32,
    days_since: i32,
) -> Option<(DueNoticeKind, bool, Transports)> {
    if days == 0 {
        return notices
            .due
            .filter(|due| due.by.any())
            .map(|due| (DueNoticeKind::Due, due.digest, due.by));
    }
    notices
        .advance
        .filter(|advance| {
            (0..days_since).contains(&(i32::from(advance.days) - days)) && advance.by.any()
        })
        .map(|advance| (DueNoticeKind::Advance, advance.digest, advance.by))
}

/// The notices the loans give `today`: a loan due today gives a due notice to a patron who
/// wants one, and a loan due in exactly the patron's days before gives an advance notice. The
/// `last_run` was some days ago when the server was off: an advance notice whose day fell
/// then goes today, while the due date is still ahead. The one of the due date never goes
/// late (docs/specs/circulation/due-notices.md, item 6a).
/// Without digest each loan has its own notice from its branch; with digest a patron gets
/// one notice of the kind from the home branch with every such loan.
///
/// Koha: `misc/cronjobs/advance_notices.pl -c` with `C4::Circulation::GetUpcomingDueIssues`
/// (`-m 30`, `--frombranch item-issuebranch`) and `send_digests`.
#[must_use]
pub fn due_notices<S: BuildHasher>(
    loans: &[DueLoan],
    patrons: &HashMap<PatronId, DuePatron, S>,
    (last_run, today): (Option<Date>, Date),
) -> Vec<DueNoticeOut> {
    let days_since = last_run.map_or(1, |day| (today - day).get_days().max(1));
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
        let Some((kind, digest, by)) = wanted(patron.notices, days, days_since) else {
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
                    by,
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
                by,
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
            advance: Some(AdvanceNotice::email(days, digest)),
            ..DueNotices::default()
        }
    }

    fn items(notice: &DueNoticeOut) -> Vec<i64> {
        notice.items.iter().map(|(item, _)| item.0).collect()
    }

    #[test]
    fn only_the_exact_days_before_give_a_notice() {
        let loans = [loan(1, EAST, 2), loan(2, EAST, 3), loan(3, EAST, 4)];
        let out = due_notices(&loans, &ana(before(3, false)), (None, TODAY));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, DueNoticeKind::Advance);
        assert_eq!(out[0].branch, EAST);
        assert_eq!(items(&out[0]), [2]);
    }

    #[test]
    fn the_due_day_needs_its_own_preference() {
        let loans = [loan(1, HOME, 0), loan(2, HOME, 1)];
        // "Before" at 1 day says nothing of the loan due today.
        let out = due_notices(&loans, &ana(before(1, false)), (None, TODAY));
        assert_eq!(out.len(), 1);
        assert_eq!(
            (out[0].kind, items(&out[0])),
            (DueNoticeKind::Advance, vec![2])
        );
        let on_the_day = DueNotices {
            due: Some(DueNotice::email(false)),
            ..DueNotices::default()
        };
        let out = due_notices(&loans, &ana(on_the_day), (None, TODAY));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, DueNoticeKind::Due);
        assert_eq!(items(&out[0]), [1]);
    }

    #[test]
    fn without_digest_each_loan_comes_from_its_branch() {
        let loans = [loan(1, HOME, 3), loan(2, EAST, 3)];
        let out = due_notices(&loans, &ana(before(3, false)), (None, TODAY));
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].branch, items(&out[0])), (HOME, vec![1]));
        assert_eq!((out[1].branch, items(&out[1])), (EAST, vec![2]));
    }

    #[test]
    fn a_digest_comes_from_home_with_the_loans_of_that_day_only() {
        let loans = [loan(1, EAST, 3), loan(2, EAST, 5), loan(3, BranchId(30), 3)];
        let out = due_notices(&loans, &ana(before(3, true)), (None, TODAY));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].branch, HOME);
        assert_eq!(items(&out[0]), [1, 3]);
    }

    #[test]
    fn overdue_loans_and_unknown_patrons_give_nothing() {
        let both = DueNotices {
            advance: Some(AdvanceNotice::email(1, false)),
            due: Some(DueNotice::email(true)),
            ..DueNotices::default()
        };
        assert!(due_notices(&[loan(1, HOME, -1)], &ana(both), (None, TODAY)).is_empty());
        assert!(due_notices(&[loan(1, HOME, 1)], &HashMap::new(), (None, TODAY)).is_empty());
    }

    #[test]
    fn days_are_one_to_thirty() {
        assert_eq!(checked(before(0, false)), Err(DueNoticesError::Days));
        assert_eq!(checked(before(31, false)), Err(DueNoticesError::Days));
        assert_eq!(checked(before(30, true)), Ok(before(30, true)));
        assert_eq!(checked(DueNotices::default()), Ok(DueNotices::default()));
    }

    #[test]
    fn checkout_has_no_digest_and_no_transport_is_no_preference() {
        let digest = DueNotices {
            checkout: Some(DueNotice::email(true)),
            ..DueNotices::default()
        };
        assert_eq!(checked(digest), Err(DueNoticesError::Digest));
        let nowhere = DueNotices {
            hold: Some(DueNotice {
                digest: false,
                by: Transports {
                    email: false,
                    sms: false,
                },
            }),
            ..DueNotices::default()
        };
        assert_eq!(checked(nowhere), Ok(DueNotices::default()));
    }

    #[test]
    fn a_notice_by_mobile_alone_goes_by_mobile() {
        let sms = DueNotices {
            due: Some(DueNotice {
                digest: false,
                by: Transports {
                    email: false,
                    sms: true,
                },
            }),
            ..DueNotices::default()
        };
        let notices = due_notices(&[loan(1, HOME, 0)], &ana(sms), (None, TODAY));
        assert_eq!(notices.len(), 1);
        assert_eq!(
            notices.first().map(|notice| notice.by),
            Some(Transports {
                email: false,
                sms: true,
            })
        );
    }
}
