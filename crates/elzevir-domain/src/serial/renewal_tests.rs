// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;

use jiff::civil::date;

use super::*;

fn schedule(unit: Option<&str>, issues: i64, units: i64) -> Schedule {
    Schedule {
        rule: FrequencyRule::from_koha(unit, issues, units).unwrap(),
        first_issue: date(2027, 1, 15),
        irregular: BTreeSet::new(),
        skip_numbers: false,
    }
}

fn monthly() -> Schedule {
    schedule(Some("month"), 1, 1)
}

fn irregular() -> Schedule {
    schedule(None, 1, 1)
}

fn renew(start: Date, length: Option<(LengthUnit, i64)>) -> RenewalForm {
    RenewalForm {
        start: Some(start),
        length,
        end: None,
    }
}

fn end_of(schedule: &Schedule, form: RenewalForm) -> Option<Date> {
    form.checked(schedule, Count::ONE).unwrap().end
}

#[test]
fn the_end_date_comes_from_the_new_start_and_length() {
    // Koha's ReNewSubscription.t: 12 months from 2016-01-01 end on 2017-01-01.
    let monthly = monthly();
    assert_eq!(
        end_of(
            &monthly,
            renew(date(2016, 1, 1), Some((LengthUnit::Months, 12)))
        ),
        Some(date(2017, 1, 1))
    );
    // Twelve monthly issues from the 15th end on the date of the thirteenth.
    assert_eq!(
        end_of(
            &monthly,
            renew(date(2027, 1, 15), Some((LengthUnit::Issues, 12)))
        ),
        Some(date(2028, 1, 15))
    );
    assert_eq!(
        end_of(
            &monthly,
            renew(date(2027, 1, 1), Some((LengthUnit::Weeks, 4)))
        ),
        Some(date(2027, 1, 29))
    );
    // A month that is shorter ends on its last day.
    assert_eq!(
        end_of(
            &monthly,
            renew(date(2027, 1, 31), Some((LengthUnit::Months, 1)))
        ),
        Some(date(2027, 2, 28))
    );
}

#[test]
fn a_regular_frequency_takes_its_end_from_the_length_not_from_a_typed_date() {
    let form = RenewalForm {
        end: Some(date(2030, 1, 1)),
        ..renew(date(2027, 1, 1), Some((LengthUnit::Months, 6)))
    };
    assert_eq!(end_of(&monthly(), form), Some(date(2027, 7, 1)));
}

#[test]
fn an_empty_or_bad_form_gives_every_reason() {
    assert_eq!(
        RenewalForm::default().checked(&monthly(), Count::ONE),
        Err(vec![RenewalRefusal::NoStart, RenewalRefusal::NoLength])
    );
    for count in [0, -1, 10_000] {
        assert_eq!(
            renew(date(2027, 1, 1), Some((LengthUnit::Issues, count)))
                .checked(&monthly(), Count::ONE),
            Err(vec![RenewalRefusal::BadLength])
        );
    }
}

#[test]
fn an_irregular_frequency_takes_issues_or_a_typed_end() {
    let irregular = irregular();
    assert_eq!(
        renew(date(2027, 1, 1), None).checked(&irregular, Count::ONE),
        Err(vec![RenewalRefusal::NoLengthOrEnd])
    );
    assert_eq!(
        renew(date(2027, 1, 1), Some((LengthUnit::Months, 6))).checked(&irregular, Count::ONE),
        Err(vec![RenewalRefusal::IrregularNeedsIssues])
    );
    let before = RenewalForm {
        end: Some(date(2026, 12, 31)),
        ..renew(date(2027, 1, 1), None)
    };
    assert_eq!(
        before.checked(&irregular, Count::ONE),
        Err(vec![RenewalRefusal::EndBeforeStart])
    );
    let typed = RenewalForm {
        end: Some(date(2027, 12, 31)),
        ..renew(date(2027, 1, 1), Some((LengthUnit::Issues, 10)))
    };
    assert_eq!(
        typed.checked(&irregular, Count::ONE),
        Ok(Renewal {
            start: date(2027, 1, 1),
            length: Some(Length::Issues(NonZeroU16::new(10).unwrap())),
            end: Some(date(2027, 12, 31)),
        })
    );
    // A length in issues alone gives no end date: the count of issues decides.
    assert_eq!(
        end_of(
            &irregular,
            renew(date(2027, 1, 1), Some((LengthUnit::Issues, 10)))
        ),
        None
    );
}

fn so_far(latest: Option<Date>, published: u32) -> IssuesSoFar {
    IssuesSoFar {
        latest_planned: latest,
        in_unit: Count::ONE,
        published_since_start: published,
    }
}

#[test]
fn a_dated_subscription_expires_by_its_latest_planned_issue() {
    let monthly = monthly();
    let end = Some(date(2027, 12, 15));
    let at = |latest| expiry(&monthly, end, None, so_far(Some(latest), 0));
    assert_eq!(at(date(2027, 10, 15)), Expiry::Running);
    // The next issue, on 15 December, falls on the end date.
    assert_eq!(at(date(2027, 11, 15)), Expiry::AboutToExpire);
    assert_eq!(at(date(2027, 12, 15)), Expiry::Expired);
    assert_eq!(at(date(2028, 1, 15)), Expiry::Expired);
    // Without issues or without an end date, it has not expired.
    assert_eq!(
        expiry(&monthly, end, None, so_far(None, 0)),
        Expiry::Running
    );
    assert_eq!(
        expiry(&monthly, None, None, so_far(Some(date(2030, 1, 1)), 0)),
        Expiry::Running
    );
}

#[test]
fn an_irregular_subscription_expires_by_the_issues_published_since_its_start() {
    let irregular = irregular();
    let twelve = Some(Length::Issues(NonZeroU16::new(12).unwrap()));
    let at = |published| expiry(&irregular, None, twelve, so_far(None, published));
    assert_eq!(at(10), Expiry::Running);
    assert_eq!(at(11), Expiry::AboutToExpire);
    assert_eq!(at(12), Expiry::AboutToExpire);
    assert_eq!(at(13), Expiry::Expired);
    // Without a length it never expires, whatever its end date.
    assert_eq!(
        expiry(
            &irregular,
            Some(date(2020, 1, 1)),
            None,
            so_far(Some(date(2027, 1, 1)), 99)
        ),
        Expiry::Running
    );
}
