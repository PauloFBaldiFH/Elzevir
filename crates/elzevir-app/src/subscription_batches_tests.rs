// SPDX-License-Identifier: GPL-3.0-or-later
use std::num::NonZeroU16;

use jiff::civil::date;

use super::*;
use crate::subscription_expiry::tests::subscription;

const TODAY: Date = date(2027, 11, 20);

fn monthly() -> FrequencyRule {
    FrequencyRule::from_koha(Some("month"), 1, 1).unwrap()
}

fn twelve_months() -> Length {
    Length::Months(NonZeroU16::new(12).unwrap())
}

/// A subscription of twelve months that ends on 1 January 2028.
fn yearly() -> Subscription {
    subscription(Some(date(2028, 1, 1)), Some(twelve_months()))
}

fn place(branch: i64, sublocation: Option<i64>, collection: Option<i64>) -> ItemPlace {
    ItemPlace {
        branch: BranchId(branch),
        sublocation: sublocation.map(SublocationId),
        collection: collection.map(CollectionId),
    }
}

#[test]
fn a_renewal_starts_on_the_end_date_and_keeps_the_length() {
    let decision = decided(SubscriptionChange::Renew, &yearly(), monthly(), TODAY);
    let BatchDecision::Changes(HeldBySubscription::Term(term), Some(form)) = decision else {
        panic!("expected a renewal, got {decision:?}")
    };
    assert_eq!(term.start, date(2028, 1, 1));
    assert_eq!(term.length, Some(twelve_months()));
    assert_eq!(term.end_date, Some(date(2029, 1, 1)));
    assert_eq!(term.renewed_on, Some(TODAY));
    assert_eq!(form.start, Some(date(2028, 1, 1)));
}

#[test]
fn what_cannot_be_renewed_is_left_alone_with_the_reason() {
    let mut closed = yearly();
    closed.closed = true;
    for (subscription, rule, reason) in [
        (closed, monthly(), SkippedRenewal::Closed),
        (
            subscription(None, Some(twelve_months())),
            monthly(),
            SkippedRenewal::NoEndDate,
        ),
        (
            subscription(Some(date(2028, 1, 1)), None),
            monthly(),
            SkippedRenewal::NoLength,
        ),
        (
            yearly(),
            FrequencyRule::Irregular,
            SkippedRenewal::Irregular,
        ),
    ] {
        assert_eq!(
            decided(SubscriptionChange::Renew, &subscription, rule, TODAY),
            BatchDecision::LeftAlone(reason)
        );
    }
}

#[test]
fn a_vendor_changes_once_and_not_in_a_closed_one() {
    let change = SubscriptionChange::Vendor(VendorId(7));
    let mut held = yearly();
    assert_eq!(
        decided(change, &held, FrequencyRule::Irregular, TODAY),
        BatchDecision::Changes(HeldBySubscription::Vendor(Some(VendorId(7))), None),
        "an irregular frequency matters to a renewal only"
    );
    held.draft.vendor = Some(VendorId(7));
    assert_eq!(
        decided(change, &held, monthly(), TODAY),
        BatchDecision::AlreadyRight
    );
    held.draft.vendor = None;
    held.closed = true;
    assert_eq!(
        decided(change, &held, monthly(), TODAY),
        BatchDecision::LeftAlone(SkippedRenewal::Closed)
    );
}

#[test]
fn another_branch_drops_the_place_of_the_former_one() {
    let mut held = yearly();
    held.draft.sublocation = Some(SublocationId(3));
    held.draft.collection = Some(CollectionId(4));
    let to = |asked| decided(SubscriptionChange::Place(asked), &held, monthly(), TODAY);
    assert_eq!(
        to(place(1, None, None)),
        BatchDecision::AlreadyRight,
        "already in the branch, it keeps its place"
    );
    for (asked, after) in [
        (place(2, None, None), place(2, None, None)),
        (place(2, Some(9), None), place(2, Some(9), None)),
        (place(1, Some(8), None), place(1, Some(8), Some(4))),
    ] {
        assert_eq!(
            to(asked),
            BatchDecision::Changes(HeldBySubscription::Place(after), None)
        );
    }
}
