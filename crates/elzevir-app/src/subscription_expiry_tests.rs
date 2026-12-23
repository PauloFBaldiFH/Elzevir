// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::serial::subscription::Terms;
use jiff::civil::{Date, date};

use super::*;
use crate::serial_issues::IssueId;
use crate::serials::{FrequencyId, PatternId};
use crate::subscriptions::{HistorySettings, SubscriptionDraft, SubscriptionId};

pub(crate) fn subscription(end: Option<Date>, length: Option<Length>) -> Subscription {
    Subscription {
        id: SubscriptionId(1),
        draft: SubscriptionDraft {
            instance: InstanceId(1),
            branch: BranchId(1),
            sublocation: None,
            collection: None,
            adds_items: false,
            item_policy: None,
            previous_policy: None,
            vendor: None,
            frequency: FrequencyId(1),
            pattern: PatternId(1),
            language: None,
            terms: Terms {
                first_issue: date(2027, 1, 15),
                start: date(2027, 1, 1),
                length,
                typed_end: end,
                grace_days: 0,
                irregular: BTreeSet::new(),
                skip_numbers: false,
                values: [1, 0, 0],
                inner: [0, 0, 0],
                call_number: None,
                note: None,
                staff_note: None,
            },
            history: HistorySettings::default(),
        },
        in_unit: Count::ONE,
        end_date: end,
        closed: false,
        renewed_on: None,
        expected: None,
        row_version: 1,
    }
}

pub(crate) fn issue(id: i64, planned: Option<Date>, published: Option<Date>) -> Issue {
    Issue {
        id: IssueId(id),
        state: IssueState::Arrived,
        planned,
        published,
        in_unit: Count::ONE,
        values: [id, 0, 0],
        number: None,
        published_on: None,
        note: None,
        row_version: 1,
        items: 0,
    }
}

fn monthly() -> FrequencyRule {
    FrequencyRule::from_koha(Some("month"), 1, 1).unwrap()
}

fn twelve_issues() -> Length {
    Length::Issues(NonZeroU16::new(12).unwrap())
}

#[test]
fn the_issues_give_the_latest_planned_date_and_count_those_published_after_the_start() {
    let issues = [
        issue(1, Some(date(2027, 2, 15)), Some(date(2027, 2, 15))),
        issue(2, Some(date(2027, 3, 15)), None),
        // Published on the start date itself is not after it (Koha: `publisheddate >`).
        issue(3, None, Some(date(2027, 1, 1))),
        issue(4, Some(date(2026, 12, 15)), Some(date(2027, 1, 2))),
    ];
    let so_far = issues_so_far(&subscription(None, None), &issues);
    assert_eq!(so_far.latest_planned, Some(date(2027, 3, 15)));
    assert_eq!(so_far.published_since_start, 2);
    assert_eq!(so_far.in_unit, Count::ONE);
}

#[test]
fn a_dated_subscription_warns_from_the_issue_before_its_end() {
    let open = subscription(Some(date(2027, 12, 15)), Some(twelve_issues()));
    let at = |planned| expiry_of(&open, monthly(), &[issue(1, Some(planned), None)]);
    assert_eq!(at(date(2027, 10, 15)), Some(Expiry::Running));
    assert_eq!(at(date(2027, 11, 15)), Some(Expiry::AboutToExpire));
    assert_eq!(at(date(2027, 12, 15)), Some(Expiry::Expired));
    assert_eq!(expiry_of(&open, monthly(), &[]), Some(Expiry::Running));
}

#[test]
fn a_closed_subscription_shows_no_warning() {
    let closed = Subscription {
        closed: true,
        ..subscription(Some(date(2027, 12, 15)), Some(twelve_issues()))
    };
    let late = [issue(1, Some(date(2028, 6, 15)), None)];
    assert_eq!(expiry_of(&closed, monthly(), &late), None);
}

#[test]
fn an_irregular_subscription_counts_the_issues_published_since_its_start() {
    let open = subscription(None, Some(twelve_issues()));
    let published = |count: i64| -> Vec<Issue> {
        (1..=count)
            .map(|day| {
                issue(
                    day,
                    None,
                    Some(date(2027, 2, 1) + jiff::Span::new().days(day)),
                )
            })
            .collect()
    };
    assert_eq!(
        expiry_of(&open, FrequencyRule::Irregular, &published(10)),
        Some(Expiry::Running)
    );
    assert_eq!(
        expiry_of(&open, FrequencyRule::Irregular, &published(11)),
        Some(Expiry::AboutToExpire)
    );
    assert_eq!(
        expiry_of(&open, FrequencyRule::Irregular, &published(13)),
        Some(Expiry::Expired)
    );
}

#[test]
fn several_start_again_on_their_end_date_with_their_own_length() {
    let monthly = monthly();
    let weeks = Some(Length::Weeks(NonZeroU16::new(52).unwrap()));
    let open = subscription(Some(date(2028, 1, 1)), weeks);
    assert_eq!(
        renewal_of_several(&open, monthly),
        Ok(RenewalForm {
            start: Some(date(2028, 1, 1)),
            length: Some((LengthUnit::Weeks, 52)),
            end: None,
        })
    );
    let closed = Subscription {
        closed: true,
        ..open.clone()
    };
    assert_eq!(
        renewal_of_several(&closed, monthly),
        Err(SkippedRenewal::Closed)
    );
    assert_eq!(
        renewal_of_several(&subscription(None, weeks), monthly),
        Err(SkippedRenewal::NoEndDate)
    );
    assert_eq!(
        renewal_of_several(&subscription(Some(date(2028, 1, 1)), None), monthly),
        Err(SkippedRenewal::NoLength)
    );
    assert_eq!(
        renewal_of_several(&open, FrequencyRule::Irregular),
        Err(SkippedRenewal::Irregular)
    );
}
