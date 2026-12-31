// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the policy in force: where each value comes from.

use super::*;
use crate::calendar::Calendar;
use crate::due_date::{LibraryHours, LoanRule};

/// The values are those every structure had as its `Default` before the single
/// resolution: moving the assembly changes no value (ADR 0021, item 1).
#[test]
fn the_koha_defaults_are_the_values_the_operations_used() {
    let policy = CirculationPolicy::koha_defaults();
    assert_eq!(policy.checkout().debt, policy.debt());
    assert_eq!(policy.debt().limit.value, Some(Money(500)));
    assert!(policy.debt().all_need_override.value);
    assert_eq!(policy.renewal().fine_limit.value, Some(Money(10_000)));
    assert_eq!(
        policy.hold(HoldPlacer::Patron).max_outstanding,
        Some(Money(500))
    );
    assert_eq!(policy.hold(HoldPlacer::Staff).max_outstanding, None);
    assert_eq!(policy.hold(HoldPlacer::Staff).max_reserves, Some(50));
    assert!(policy.checkin().block_withdrawn);
    assert!(policy.fine().on_return);
    assert!(!policy.suspension().cumulative);
    assert!(!policy.notice().calendar);
    // No row or file sets the values the refusals name yet: each says Koha's default.
    assert_eq!(policy.debt().limit.source, Source::KohaDefault);
    assert_eq!(policy.debt().all_need_override.source, Source::KohaDefault);
    assert_eq!(policy.checkout().lost_item.source, Source::KohaDefault);
    assert_eq!(policy.renewal().fine_limit.source, Source::KohaDefault);
    assert_eq!(policy.renewal().overdues.source, Source::KohaDefault);
}

/// A key in the file wins over Koha's default and says so; an absent key gives Koha's
/// default (ADR 0021, item 5).
#[test]
fn a_file_value_wins_over_the_koha_default_and_carries_its_key() {
    let defaults = CirculationPolicy::koha_defaults();
    assert_eq!(
        defaults.renewal_base(),
        Resolved {
            value: RenewalBase::DueDate,
            source: Source::KohaDefault
        }
    );
    assert!(defaults.patrons_suspend_holds().value);
    assert!(defaults.automatic_renewal_notices().value);
    assert_eq!(
        defaults.enrolment_renewal_base().value,
        EnrolmentRenewalBase::Now
    );
    let file = CirculationFile {
        renewal_base: Some(RenewalBase::Now),
        patrons_suspend_holds: Some(false),
        ..CirculationFile::default()
    };
    let policy = CirculationPolicy::resolve(&file, &CirculationRow::EMPTY);
    assert_eq!(
        policy.renewal_base(),
        Resolved {
            value: RenewalBase::Now,
            source: Source::File("[circulation] renewal_base")
        }
    );
    assert_eq!(
        policy.patrons_suspend_holds().source,
        Source::File("[circulation.holds] patrons_suspend")
    );
    // A key set to Koha's own value still comes from the file.
    let same = CirculationPolicy::resolve(
        &CirculationFile {
            record_local_use: Some(false),
            ..CirculationFile::default()
        },
        &CirculationRow::EMPTY,
    );
    assert_eq!(
        same.record_local_use().source,
        Source::File("[circulation] record_local_use")
    );
    assert_eq!(policy.on_site_checkouts(), defaults.on_site_checkouts());
}

/// Koha: `Koha::Patron::can_place_holds`, where an empty or zero `maxreserves` is false.
#[test]
fn a_total_of_zero_holds_is_no_limit() {
    for (saved, limit) in [(None, Some(50)), (Some(0), None), (Some(3), Some(3))] {
        let row = CirculationRow {
            total_holds_limit: saved,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        for placer in [HoldPlacer::Staff, HoldPlacer::Patron] {
            assert_eq!(policy.hold(placer).max_reserves, limit, "{saved:?}");
        }
    }
}

#[test]
fn a_saved_value_wins_over_the_file() {
    let file = CirculationFile {
        renewal_base: Some(RenewalBase::Now),
        on_site_checkouts: Some(true),
        ..CirculationFile::default()
    };
    let row = CirculationRow {
        renewal_base: Some(RenewalBase::DueDate),
        enrolment_renewal_base: Some(EnrolmentRenewalBase::Combination),
        row_version: 7,
        ..CirculationRow::EMPTY
    };
    let policy = CirculationPolicy::resolve(&file, &row);
    let saved = Source::Institution { row_version: 7 };
    assert_eq!(
        policy.renewal_base(),
        Resolved {
            value: RenewalBase::DueDate,
            source: saved
        }
    );
    assert_eq!(
        policy.enrolment_renewal_base(),
        Resolved {
            value: EnrolmentRenewalBase::Combination,
            source: saved
        }
    );
    // A column left empty still reads the file.
    assert_eq!(
        policy.on_site_checkouts().source,
        Source::File("[circulation] on_site_checkouts")
    );
}

#[test]
fn the_due_date_takes_return_before_expiry_from_the_registry() {
    let rule = LoanRule {
        issue_length: 14,
        renewal_period: None,
        unit: crate::due_date::LengthUnit::Days,
        days_mode: crate::due_date::DaysMode::Days,
        hard_due_date: None,
    };
    let (calendar, hours) = (Calendar::always_open(), LibraryHours::default());
    let context = CirculationPolicy::koha_defaults().due_date(&rule, (&calendar, &hours), None);
    assert!(!context.return_before_expiry);
    assert_eq!(context.consider_hours, ConsiderLibraryHours::Close);
    assert_eq!(*context.hours, hours);
}

#[test]
fn the_institution_row_wins_and_names_its_version() {
    let row = CirculationRow {
        return_before_expiry: Some(true),
        row_version: 4,
        ..CirculationRow::EMPTY
    };
    let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
    assert_eq!(
        policy.return_before_expiry(),
        Resolved {
            value: true,
            source: Source::Institution { row_version: 4 },
        }
    );
    // An empty column leaves Koha's default, and the other choices keep their sources.
    let empty = CirculationPolicy::resolve(
        &CirculationFile {
            record_local_use: Some(true),
            ..CirculationFile::default()
        },
        &CirculationRow {
            row_version: 4,
            ..CirculationRow::EMPTY
        },
    );
    assert_eq!(
        empty.return_before_expiry(),
        Resolved {
            value: false,
            source: Source::KohaDefault,
        }
    );
    assert_eq!(
        empty.record_local_use().source,
        Source::File("[circulation] record_local_use")
    );
}

/// The choice decides (ADR 0021, item 6): its two values give two due dates for a
/// patron whose enrolment ends before the loan would.
///
/// Koha: `C4::Circulation::CalcDateDue`, `ReturnBeforeExpiry`.
#[test]
fn return_before_expiry_stops_the_due_date_at_the_enrolment_end() {
    let rule = LoanRule {
        issue_length: 14,
        renewal_period: None,
        unit: crate::due_date::LengthUnit::Days,
        days_mode: crate::due_date::DaysMode::Days,
        hard_due_date: None,
    };
    let calendar = Calendar::always_open();
    let start: jiff::Zoned = "2026-03-02T10:00:00[America/Sao_Paulo]".parse().unwrap();
    let expiry = jiff::civil::date(2026, 3, 9);
    let due = |saved: Option<bool>| {
        let row = CirculationRow {
            return_before_expiry: saved,
            row_version: 2,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        crate::due_date::calc_date_due(
            &start,
            false,
            &policy.due_date(&rule, (&calendar, &LibraryHours::default()), Some(expiry)),
        )
        .unwrap()
    };
    assert_eq!(due(None).date(), jiff::civil::date(2026, 3, 16));
    assert_eq!(due(Some(false)).date(), jiff::civil::date(2026, 3, 16));
    assert_eq!(due(Some(true)).date(), expiry);
}

/// The debt limit for holds placed by patrons and the fine cap decide (W1-8b): no
/// limit, an amount, and Koha's default when nothing is saved. The staff desk never
/// looks at the debt of a hold.
#[test]
fn the_debt_choices_reach_the_settings_the_operations_read() {
    let defaults = CirculationPolicy::koha_defaults();
    assert_eq!(
        defaults.hold_debt_limit(),
        Resolved {
            value: MoneyLimit::Above(Money(500)),
            source: Source::KohaDefault,
        }
    );
    assert_eq!(defaults.overdue_fine_cap().value, MoneyLimit::NoLimit);
    let row = CirculationRow {
        hold_debt_limit: Some(MoneyLimit::NoLimit),
        overdue_fine_cap: Some(MoneyLimit::Above(Money(2_000))),
        row_version: 7,
        ..CirculationRow::EMPTY
    };
    let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
    assert_eq!(policy.hold(HoldPlacer::Patron).max_outstanding, None);
    assert_eq!(policy.hold(HoldPlacer::Staff).max_outstanding, None);
    assert_eq!(policy.debt().max_fine, Some(Money(2_000)));
    assert_eq!(policy.checkout().debt.max_fine, Some(Money(2_000)));
    assert_eq!(
        policy.overdue_fine_cap().source,
        Source::Institution { row_version: 7 }
    );
    let limited = CirculationPolicy::resolve(
        &CirculationFile::default(),
        &CirculationRow {
            hold_debt_limit: Some(MoneyLimit::Above(Money(1))),
            ..CirculationRow::EMPTY
        },
    );
    assert_eq!(
        limited.hold(HoldPlacer::Patron).max_outstanding,
        Some(Money(1))
    );
    assert_eq!(MoneyLimit::from_cents(Some(0)), MoneyLimit::Above(Money(0)));
    assert_eq!(MoneyLimit::from_cents(None), MoneyLimit::NoLimit);
}

#[test]
fn the_checkout_and_renewal_limits_reach_their_checks_with_their_source() {
    let defaults = CirculationPolicy::koha_defaults();
    assert_eq!(
        defaults.checkout_debt_limit().value,
        MoneyLimit::Above(Money(500))
    );
    assert_eq!(
        defaults.renewal_debt_limit().value,
        MoneyLimit::Above(Money(10_000))
    );
    let row = CirculationRow {
        checkout_debt_limit: Some(MoneyLimit::Above(Money(0))),
        renewal_debt_limit: Some(MoneyLimit::NoLimit),
        row_version: 4,
        ..CirculationRow::EMPTY
    };
    let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
    let saved = Source::Institution { row_version: 4 };
    assert_eq!(
        policy.checkout().debt.limit,
        Resolved {
            value: Some(Money(0)),
            source: saved,
        }
    );
    assert_eq!(
        policy.renewal().fine_limit,
        Resolved {
            value: None,
            source: saved,
        }
    );
}
