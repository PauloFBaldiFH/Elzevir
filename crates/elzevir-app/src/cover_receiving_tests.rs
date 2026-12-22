// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::serial::frequency::{Count, TimeUnit};
use elzevir_domain::serial::receiving::Missing;
use jiff::civil::date;

use super::*;

const MONTHLY: Option<FrequencyRule> = Some(FrequencyRule::OneEvery {
    unit: TimeUnit::Month,
    units: Count::ONE,
});

fn today() -> Date {
    date(2026, 12, 10)
}

fn issue(id: i64, state: IssueState, planned: Option<Date>) -> Issue {
    Issue {
        id: IssueId(id),
        state,
        planned,
        published: planned,
        in_unit: Count::ONE,
        values: [0; 3],
        number: None,
        published_on: None,
        note: None,
        row_version: 1,
        items: 0,
    }
}

fn subscription(id: i64, branch: i64, issues: &[Issue]) -> TitleSubscription<'_> {
    TitleSubscription {
        id: SubscriptionId(id),
        branch: BranchId(branch),
        closed: false,
        pattern: None,
        frequency: MONTHLY,
        issues,
    }
}

const fn offer(subscription: i64, issue: i64) -> Offer {
    Offer {
        subscription: SubscriptionId(subscription),
        issue: IssueId(issue),
    }
}

/// Subscription 1 waits for December, claimed October and has November.
fn autumn() -> [Issue; 3] {
    [
        issue(12, IssueState::Expected, Some(date(2026, 12, 1))),
        issue(11, IssueState::Arrived, Some(date(2026, 11, 1))),
        issue(10, IssueState::Claimed, Some(date(2026, 10, 1))),
    ]
}

fn read(add_on: Option<u8>, subscriptions: &[TitleSubscription<'_>]) -> CoverReading {
    read_cover(
        add_on.map(AddOn::Two),
        Some(BranchId(1)),
        today(),
        subscriptions,
    )
}

#[test]
fn the_one_issue_the_add_on_names_is_received_also_out_of_order() {
    let issues = autumn();
    let title = [subscription(1, 1, &issues)];
    assert_eq!(
        read(Some(12), &title),
        CoverReading::Receive(offer(1, 12)),
        "the expected issue"
    );
    assert_eq!(
        read(Some(10), &title),
        CoverReading::Receive(offer(1, 10)),
        "an older one, claimed"
    );
}

#[test]
fn an_issue_that_is_here_is_said_and_not_received_again() {
    let issues = autumn();
    let title = [subscription(1, 1, &issues)];
    assert_eq!(read(Some(11), &title), CoverReading::Already(offer(1, 11)));
}

#[test]
fn a_cover_without_an_add_on_offers_the_expected_issue_first_in_line() {
    let issues = autumn();
    let title = [subscription(1, 1, &issues)];
    assert_eq!(
        read(None, &title),
        CoverReading::Choose {
            offers: vec![offer(1, 12), offer(1, 10)],
            likely: Some(0),
        }
    );
}

#[test]
fn an_add_on_that_names_no_issue_leaves_the_choice_open() {
    let issues = autumn();
    let title = [subscription(1, 1, &issues)];
    assert_eq!(
        read(Some(3), &title),
        CoverReading::Choose {
            offers: vec![offer(1, 12), offer(1, 10)],
            likely: None,
        }
    );
}

#[test]
fn two_subscriptions_that_wait_for_the_issue_ask_with_the_branch_first() {
    let ours = [issue(21, IssueState::Expected, Some(date(2026, 12, 1)))];
    let theirs = [issue(11, IssueState::Expected, Some(date(2026, 12, 1)))];
    let title = [subscription(1, 2, &theirs), subscription(2, 1, &ours)];
    assert_eq!(
        read(Some(12), &title),
        CoverReading::Choose {
            offers: vec![offer(2, 21), offer(1, 11)],
            likely: Some(0),
        }
    );
}

#[test]
fn a_cover_read_twice_never_goes_to_the_other_subscription_alone() {
    let ours = [issue(21, IssueState::Arrived, Some(date(2026, 12, 1)))];
    let theirs = [issue(11, IssueState::Expected, Some(date(2026, 12, 1)))];
    let title = [subscription(1, 2, &theirs), subscription(2, 1, &ours)];
    assert_eq!(
        read(Some(12), &title),
        CoverReading::Choose {
            offers: vec![offer(1, 11)],
            likely: Some(0),
        }
    );
}

#[test]
fn the_same_month_of_another_year_is_not_named() {
    let issues = [
        issue(2, IssueState::Expected, Some(date(2027, 12, 1))),
        issue(1, IssueState::Arrived, Some(date(2026, 12, 1))),
    ];
    let title = [subscription(1, 1, &issues)];
    assert_eq!(read(Some(12), &title), CoverReading::Already(offer(1, 1)));
    let old = [
        issue(2, IssueState::Expected, Some(date(2026, 12, 1))),
        issue(1, IssueState::Arrived, Some(date(2025, 12, 1))),
    ];
    let title = [subscription(1, 1, &old)];
    assert_eq!(read(Some(12), &title), CoverReading::Receive(offer(1, 2)));
}

#[test]
fn a_missing_issue_is_offered_only_when_the_add_on_names_it() {
    let issues = [
        issue(3, IssueState::Expected, Some(date(2026, 12, 1))),
        issue(
            2,
            IssueState::Missing(Missing::NeverReceived),
            Some(date(2026, 11, 1)),
        ),
        issue(1, IssueState::NotIssued, Some(date(2026, 10, 1))),
    ];
    let title = [subscription(1, 1, &issues)];
    assert_eq!(read(Some(11), &title), CoverReading::Receive(offer(1, 2)));
    assert_eq!(
        read(None, &title),
        CoverReading::Choose {
            offers: vec![offer(1, 3)],
            likely: Some(0),
        }
    );
    assert_eq!(
        read(Some(10), &title),
        CoverReading::Choose {
            offers: vec![offer(1, 3)],
            likely: None,
        },
        "an issue never published does not arrive"
    );
}

#[test]
fn the_day_a_supplement_was_received_is_not_its_month() {
    let supplement = Issue {
        published: None,
        number: Some("Christmas supplement".to_owned()),
        ..issue(13, IssueState::Arrived, Some(date(2026, 12, 9)))
    };
    let [december, ..] = autumn();
    let issues = [supplement, december];
    assert_eq!(
        read(Some(12), &[subscription(1, 1, &issues)]),
        CoverReading::Receive(offer(1, 12))
    );
}

#[test]
fn closed_subscriptions_receive_nothing() {
    let issues = autumn();
    let closed = TitleSubscription {
        closed: true,
        ..subscription(1, 1, &issues)
    };
    assert_eq!(
        read(Some(12), &[closed]),
        CoverReading::Closed(SubscriptionId(1))
    );
    let ended = [issue(9, IssueState::Arrived, Some(date(2026, 9, 1)))];
    assert_eq!(
        read(Some(12), &[closed, subscription(2, 1, &ended)]),
        CoverReading::NothingExpected(SubscriptionId(2))
    );
    assert_eq!(read(Some(12), &[]), CoverReading::NoSubscription);
}
