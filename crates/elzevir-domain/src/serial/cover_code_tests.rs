// SPDX-License-Identifier: GPL-3.0-or-later

use jiff::civil::date;
use proptest::prelude::*;

use super::super::numbering::FactoryPattern;
use super::*;
use crate::serial::frequency::Count;

fn code(issn: &str, add_on: Option<AddOn>) -> CoverCode {
    CoverCode {
        issn: Issn::read(issn).unwrap(),
        add_on,
    }
}

#[test]
fn a_cover_gives_its_issn_with_the_check_digit_the_barcode_leaves_out() {
    assert_eq!(
        CoverCode::barcode("9770174736005"),
        Some(code("0174-7363", None))
    );
    // The ISSN's own check digit may be an X.
    let issn = CoverCode::barcode(" 9772434561006 ").unwrap().issn;
    assert_eq!(issn.as_str(), "2434561X");
    assert_eq!(issn.to_string(), "2434-561X");
}

#[test]
fn the_variant_digits_do_not_change_the_title() {
    assert_eq!(
        CoverCode::barcode("9770174736012"),
        Some(code("01747363", None))
    );
}

#[test]
fn the_add_on_comes_joined_or_apart() {
    for text in [
        "977017473600505",
        "9770174736005 05",
        "9770174736005-05",
        "9770174736005+05",
        "9770174736005  05",
    ] {
        assert_eq!(
            CoverCode::barcode(text),
            Some(code("0174-7363", Some(AddOn::Two(5)))),
            "{text}"
        );
    }
    let five = CoverCode::barcode("977017473600502718").unwrap();
    assert_eq!(five.add_on, Some(AddOn::Five(2718)));
    assert_eq!(five.add_on.unwrap().to_string(), "02718");
    assert_eq!(AddOn::Two(5).to_string(), "05");
}

#[test]
fn what_is_not_a_cover_is_not_read_as_one() {
    for text in [
        "",
        "977",
        // A wrong check digit.
        "9770174736006",
        // Half an add-on, or something after it.
        "97701747360050",
        "9770174736005 123",
        "9770174736005 1234567",
        "9770174736005 AB",
        "9770174736005 05 1",
        // A book, and an ISSN typed by hand.
        "9788535910667",
        "0174-7363",
        "977017473600é",
        "٩770174736005",
    ] {
        assert_eq!(CoverCode::barcode(text), None, "{text}");
    }
}

#[test]
fn an_issn_typed_by_hand_is_read_with_its_add_on() {
    assert_eq!(CoverCode::read("0034-7280"), Some(code("00347280", None)));
    assert_eq!(CoverCode::read("2434561x"), Some(code("2434-561X", None)));
    assert_eq!(
        CoverCode::read(" 0034-7280 05 "),
        Some(code("0034-7280", Some(AddOn::Two(5))))
    );
    assert_eq!(
        CoverCode::read("9770174736005 02718"),
        Some(code("0174-7363", Some(AddOn::Five(2718))))
    );
    for text in [
        "0034-7281",
        "00-347280",
        "0034728005",
        "0034-7280 5",
        "0034-7280 05 06",
        "0034-728é",
        "revista",
    ] {
        assert_eq!(CoverCode::read(text), None, "{text}");
    }
}

fn every(unit: TimeUnit) -> FrequencyRule {
    FrequencyRule::OneEvery {
        unit,
        units: Count::ONE,
    }
}

/// An issue numbered "Vol. 12, No. 3".
fn third(pattern: &NumberingPattern, unit: TimeUnit, date: Option<Date>) -> CoverIssue<'_> {
    CoverIssue {
        pattern: Some(pattern),
        frequency: Some(every(unit)),
        values: [12, 3, 0],
        typed: None,
        date,
    }
}

#[test]
fn two_digits_are_the_month_or_the_iso_week_of_the_issue() {
    let pattern = FactoryPattern::VolumeNumber.pattern();
    let march = Some(date(2026, 3, 20));
    let monthly = third(&pattern, TimeUnit::Month, march);
    assert_eq!(monthly.named_by(AddOn::Two(3)), Naming::Names);
    assert_eq!(monthly.named_by(AddOn::Two(4)), Naming::No);
    let weekly = third(&pattern, TimeUnit::Week, march);
    assert_eq!(weekly.named_by(AddOn::Two(12)), Naming::Names);
    // 1 January 2027 is still in week 53 of 2026.
    let first = third(&pattern, TimeUnit::Day, Some(date(2027, 1, 1)));
    assert_eq!(first.named_by(AddOn::Two(53)), Naming::Names);
}

#[test]
fn a_number_against_the_date_only_may_name_the_issue() {
    let pattern = FactoryPattern::VolumeNumber.pattern();
    // The third issue of a volume that starts in March is May's.
    let may = third(&pattern, TimeUnit::Month, Some(date(2026, 5, 1)));
    assert_eq!(may.named_by(AddOn::Two(3)), Naming::Perhaps);
    let undated = third(&pattern, TimeUnit::Month, None);
    assert_eq!(undated.named_by(AddOn::Two(3)), Naming::Names);
    // Volume 12 is not issue 12.
    assert_eq!(undated.named_by(AddOn::Two(12)), Naming::No);
    let unknown = CoverIssue {
        pattern: None,
        frequency: None,
        ..undated
    };
    assert_eq!(unknown.named_by(AddOn::Two(3)), Naming::No);
}

#[test]
fn five_digits_are_the_edition_unless_staff_numbered_it_otherwise() {
    let pattern = FactoryPattern::Number.pattern();
    let issue = CoverIssue {
        pattern: Some(&pattern),
        frequency: Some(every(TimeUnit::Week)),
        values: [2718, 0, 0],
        typed: None,
        date: Some(date(2026, 3, 20)),
    };
    assert_eq!(issue.named_by(AddOn::Five(2718)), Naming::Names);
    assert_eq!(issue.named_by(AddOn::Five(2719)), Naming::No);
    let as_shown = CoverIssue {
        typed: Some("No. 2718 (20 March 2026)"),
        ..issue
    };
    assert_eq!(as_shown.named_by(AddOn::Five(2718)), Naming::Names);
    let corrected = CoverIssue {
        typed: Some("No. 2720"),
        ..issue
    };
    assert_eq!(corrected.named_by(AddOn::Five(2718)), Naming::No);
}

proptest! {
    #[test]
    fn reading_any_text_never_fails(text in "\\PC{0,40}") {
        let read = CoverCode::read(&text);
        prop_assert!(read.is_none() || text.trim().len() >= 8);
    }

    #[test]
    fn every_issn_survives_the_barcode(first7 in "[0-9]{7}", variant in "[0-9]{2}") {
        let body = format!("977{first7}{variant}");
        let digits: Vec<u8> = body.bytes().map(|byte| byte - b'0').collect();
        let ean = format!("{body}{}", crate::symbology::ean13_check_digit(&digits));
        let read = CoverCode::read(&ean).unwrap();
        prop_assert_eq!(Issn::read(&read.issn.to_string()), Some(read.issn.clone()));
        prop_assert!(read.issn.as_str().starts_with(&first7));
        prop_assert_eq!(read.add_on, None);
    }
}
