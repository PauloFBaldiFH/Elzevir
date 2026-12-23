// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::receiving::Missing;
use jiff::civil::date;

use super::*;
use crate::subscription_expiry::tests::{issue, subscription};
use crate::subscriptions::ExpectedIssueRow;
use crate::vendors::VendorId;

const TODAY: Date = date(2027, 6, 1);

/// An open subscription of a vendor that ends in 2099, with an issue expected.
fn running() -> Subscription {
    let mut running = subscription(Some(date(2099, 1, 1)), None);
    running.draft.vendor = Some(VendorId(1));
    running.expected = Some(ExpectedIssueRow {
        planned: Some(date(2027, 7, 1)),
        in_unit: Count::ONE,
        values: [1, 0, 0],
    });
    running
}

fn in_state(id: i64, state: IssueState, planned: Date) -> Issue {
    Issue {
        state,
        ..issue(id, Some(planned), Some(planned))
    }
}

#[test]
fn a_running_subscription_asks_for_nothing_and_counts_what_came() {
    let issues = [
        in_state(1, IssueState::Arrived, date(2027, 3, 1)),
        in_state(2, IssueState::Bound, date(2027, 4, 1)),
        in_state(3, IssueState::NotIssued, date(2027, 5, 1)),
        in_state(4, IssueState::Expected, date(2027, 7, 1)),
    ];
    assert_eq!(
        panel(&running(), &issues, None, TODAY),
        Panel {
            attention: Vec::new(),
            came: 2,
            latest: Some(date(2027, 4, 1)),
            absent: 0,
        }
    );
}

#[test]
fn late_missing_and_overdue_issues_are_to_claim_only_from_a_vendor() {
    let issues = [
        in_state(1, IssueState::Late, date(2027, 3, 1)),
        in_state(2, IssueState::Claimed, date(2027, 4, 1)),
        in_state(3, IssueState::Missing(Missing::Lost), date(2027, 5, 1)),
        in_state(4, IssueState::Expected, TODAY),
    ];
    let with_vendor = panel(&running(), &issues, None, TODAY);
    assert_eq!(with_vendor.absent, 4);
    assert_eq!(with_vendor.attention, [Attention::ToClaim { issues: 4 }]);
    let mut without = running();
    without.draft.vendor = None;
    let without_vendor = panel(&without, &issues, None, TODAY);
    assert_eq!(without_vendor.absent, 4);
    assert_eq!(
        without_vendor.attention,
        [Attention::NoVendor { issues: 4 }]
    );
}

#[test]
fn the_end_is_near_from_thirty_days_before_it_or_when_its_issues_say_so() {
    let ending = |end, expiry| {
        let mut ending = running();
        ending.end_date = end;
        panel(&ending, &[], expiry, TODAY).attention
    };
    let line = |on, days, ended| vec![Attention::Ending { on, days, ended }];
    let (after, last) = (Some(date(2027, 7, 2)), Some(date(2027, 7, 1)));
    let past = Some(date(2027, 5, 30));
    let running = Some(Expiry::Running);
    assert_eq!(ending(after, running), []);
    assert_eq!(ending(None, running), []);
    assert_eq!(ending(last, running), line(last, Some(30), false));
    assert_eq!(ending(past, running), line(past, Some(-2), true));
    // The issues warn before the date is near, and without one.
    let soon = Some(Expiry::AboutToExpire);
    assert_eq!(ending(after, soon), line(after, Some(31), false));
    assert_eq!(ending(None, soon), line(None, None, false));
    // Issues past an end date still ahead: no "days left" beside "has expired".
    let expired = Some(Expiry::Expired);
    assert_eq!(ending(after, expired), line(after, None, true));
    assert_eq!(ending(past, expired), line(past, Some(-2), true));
}

#[test]
fn a_subscription_with_no_expected_issue_says_so_and_a_closed_one_says_only_that() {
    let mut stopped = running();
    stopped.expected = None;
    assert_eq!(
        panel(&stopped, &[], None, TODAY).attention,
        [Attention::NothingExpected]
    );
    stopped.closed = true;
    stopped.draft.vendor = None;
    stopped.end_date = Some(date(2027, 1, 1));
    let issues = [in_state(1, IssueState::Late, date(2027, 3, 1))];
    let closed = panel(&stopped, &issues, None, TODAY);
    assert_eq!(closed.attention, [Attention::Closed]);
    assert_eq!(closed.absent, 1);
}

#[test]
fn the_cost_of_a_year_leaves_cancelled_lines_out() {
    let cents = |cents: i128| Balance::from_millionths(cents * 10_000);
    let lines = [
        (date(2026, 2, 1), LineStatus::Complete, cents(4_000)),
        (date(2026, 9, 1), LineStatus::Ordered, cents(1_050)),
        (date(2027, 1, 9), LineStatus::New, cents(4_500)),
        (date(2027, 1, 9), LineStatus::Cancelled, cents(9_999)),
    ];
    assert_eq!(
        cost_by_year(lines),
        [(2027, cents(4_500)), (2026, cents(5_050))]
    );
    assert_eq!(cost_by_year([]), []);
}
