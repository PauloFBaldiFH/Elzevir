// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the automatic barcode formats (docs/specs/catalog/automatic-barcodes.md).

use jiff::civil::date;
use proptest::prelude::*;

use super::*;

fn prefix(text: &str) -> BarcodePrefix {
    BarcodePrefix::parse(text).unwrap()
}

#[test]
fn off_gives_no_barcode() {
    // Edge case 1.
    let today = date(2026, 12, 12);
    assert_eq!(
        next_automatic_barcode(AutoBarcode::Off, today, None, ["41"]),
        Ok(None)
    );
}

#[test]
fn incremental_counts_only_barcodes_of_digits() {
    // Edge case 2.
    assert_eq!(next_incremental(["0041", "41A", "ABC"]), "42");
    assert_eq!(next_incremental(["9", "10", "009"]), "11");
    assert_eq!(next_incremental([]), "1");
}

#[test]
fn annual_counts_within_the_year() {
    let today = date(2026, 12, 12);
    // Edge case 3.
    assert_eq!(next_annual(today, ["2025-0099", "2026-0007"]), "2026-0008");
    assert_eq!(next_annual(today, ["2025-0099"]), "2026-0001");
    // Edge case 4: a fifth digit past 9999.
    assert_eq!(next_annual(today, ["2026-9999"]), "2026-10000");
    // The part after the last hyphen counts, and only when it is digits.
    assert_eq!(
        next_annual(today, ["2026-0003-0009", "2026-12AB", "2026-0002"]),
        "2026-0010"
    );
    assert_eq!(next_annual(today, ["2026-0000"]), "2026-0001");
    assert_eq!(
        next_annual(today, ["X2026-0050", "20260-0050"]),
        "2026-0001"
    );
    assert_eq!(next_annual(date(987, 1, 1), []), "0987-0001");
}

#[test]
fn the_branch_format_shares_one_counter_a_month() {
    let today = date(2026, 12, 12);
    // Edge case 5.
    assert_eq!(
        next_branch_year_month(&prefix("NORTE"), today, ["CENTRO26120004", "NORTE26110009"]),
        "NORTE26120005"
    );
    assert_eq!(
        next_branch_year_month(&prefix("NORTE"), today, []),
        "NORTE26120001"
    );
    // Koha's pattern: at least one leading letter, digit or hyphen, then the month.
    assert_eq!(
        next_branch_year_month(&prefix("A"), today, ["26120400", "0002612", "X-26120007"]),
        "A26122613"
    );
    assert_eq!(
        next_branch_year_month(&prefix("A"), today, ["A_26120400", "B261200AB"]),
        "A26120001"
    );
    assert_eq!(year_month(date(2026, 1, 31)), "2601");
    assert_eq!(year_month(date(2005, 10, 1)), "0510");
}

#[test]
fn the_branch_counter_starts_again_after_9999() {
    let today = date(2026, 12, 12);
    assert_eq!(
        next_branch_year_month(&prefix("NORTE"), today, ["NORTE26129999"]),
        "NORTE26120001"
    );
}

#[test]
fn the_branch_format_needs_a_prefix() {
    // Edge case 6.
    let today = date(2026, 12, 12);
    assert_eq!(
        next_automatic_barcode(AutoBarcode::BranchYearMonth, today, None, []),
        Err(AutomaticRefusal::NoPrefix)
    );
    assert_eq!(
        next_automatic_barcode(
            AutoBarcode::BranchYearMonth,
            today,
            Some(&prefix("CENTRO")),
            []
        ),
        Ok(Some("CENTRO26120001".to_owned()))
    );
}

#[test]
fn ean13_counts_valid_barcodes_only() {
    // Edge case 7.
    assert_eq!(next_ean13([]).as_deref(), Some("0000000000017"));
    assert_eq!(
        next_ean13(["9780000000002", "9780000000000", "97800000000020", "ABC"]).as_deref(),
        Some("9780000000019")
    );
    assert_eq!(next_ean13(["9999999999994"]), None);
    assert_eq!(
        next_automatic_barcode(
            AutoBarcode::Ean13,
            date(2026, 1, 1),
            None,
            ["9999999999994"]
        ),
        Err(AutomaticRefusal::Exhausted)
    );
    assert!(is_ean13("9780000000002"));
    assert!(!is_ean13("9780000000000"));
    assert!(!is_ean13("978000000000"));
}

#[test]
fn a_prefix_is_a_few_ascii_letters_or_digits() {
    assert_eq!(prefix(" Centro2 ").as_str(), "Centro2");
    assert_eq!(BarcodePrefix::parse("  "), Err(BarcodePrefixProblem::Empty));
    assert_eq!(
        BarcodePrefix::parse("ABCDEFGHIJK"),
        Err(BarcodePrefixProblem::TooLong)
    );
    assert_eq!(
        BarcodePrefix::parse("SÃO"),
        Err(BarcodePrefixProblem::Character { character: 'Ã' })
    );
    assert_eq!(
        BarcodePrefix::parse("A-B"),
        Err(BarcodePrefixProblem::Character { character: '-' })
    );
}

#[test]
fn copies_count_on_by_the_format() {
    let centro = prefix("CENTRO");
    let today = date(2026, 12, 12);
    let next = |format, barcode| next_in_format(format, barcode, today, Some(&centro));
    // The default rule for off and incremental.
    assert_eq!(
        next(AutoBarcode::Off, "ABC0099").as_deref(),
        Some("ABC0100")
    );
    assert_eq!(next(AutoBarcode::Incremental, "99").as_deref(), Some("100"));
    // Koha reads the barcode "0" as none; a counter of 0 inside a barcode counts on.
    assert_eq!(
        next(AutoBarcode::Incremental, "0").as_deref(),
        Some("0000001")
    );
    assert_eq!(
        next(AutoBarcode::Annual, "2026-0").as_deref(),
        Some("2026-1")
    );
    // Annual: the typed year stays, what stands before it goes.
    assert_eq!(
        next(AutoBarcode::Annual, "2025-0009").as_deref(),
        Some("2025-0010")
    );
    assert_eq!(
        next(AutoBarcode::Annual, "X2026-0009").as_deref(),
        Some("2026-0010")
    );
    assert_eq!(
        next(AutoBarcode::Annual, "2026-0009-1").as_deref(),
        Some("0009-2")
    );
    assert_eq!(
        next(AutoBarcode::Annual, "2026-99").as_deref(),
        Some("2026-100")
    );
    // Edge case 11.
    assert_eq!(next(AutoBarcode::Annual, "ABC0099"), None);
    assert_eq!(next(AutoBarcode::Annual, "X-1"), None);
    assert_eq!(next(AutoBarcode::Annual, "2026-"), None);
    // The branch format: four digits stay, the prefix replaces what was before them.
    assert_eq!(
        next(AutoBarcode::BranchYearMonth, "CENTRO26120001").as_deref(),
        Some("CENTRO26120002")
    );
    assert_eq!(
        next(AutoBarcode::BranchYearMonth, "X26120001").as_deref(),
        Some("CENTRO26120002")
    );
    assert_eq!(
        next(AutoBarcode::BranchYearMonth, "12345").as_deref(),
        Some("CENTRO12346")
    );
    assert_eq!(
        next_in_format(AutoBarcode::BranchYearMonth, "26120001", today, None).as_deref(),
        Some("26120002")
    );
    assert_eq!(next(AutoBarcode::BranchYearMonth, "ABC0099"), None);
    // EAN-13: the first twelve digits count on and the check digit follows.
    assert_eq!(
        next(AutoBarcode::Ean13, "9780000000002").as_deref(),
        Some("9780000000019")
    );
    assert_eq!(next(AutoBarcode::Ean13, "9780000000000"), None);
    assert_eq!(next(AutoBarcode::Ean13, "9999999999994"), None);
}

#[test]
fn after_zero_comes_the_first_barcode_of_the_format() {
    // Koha reads "0" as no barcode and starts the format (recorded on the oracle,
    // item-batches.md, item 35): the branch format's copies take the home branch prefix.
    let today = date(2026, 12, 12);
    let centro = prefix("CENTRO");
    let next = |format| next_in_format(format, "0", today, Some(&centro));
    assert_eq!(next(AutoBarcode::Off).as_deref(), Some("0000001"));
    assert_eq!(next(AutoBarcode::Annual).as_deref(), Some("2026-0001"));
    assert_eq!(
        next(AutoBarcode::BranchYearMonth).as_deref(),
        Some("CENTRO26120001")
    );
    assert_eq!(
        next_in_format(AutoBarcode::BranchYearMonth, "0", today, None).as_deref(),
        Some("26120001")
    );
    // How Koha's EAN-13 starts from "0" is recorded by the proof (part d6).
    assert_eq!(next(AutoBarcode::Ean13), None);
}

proptest! {
    #[test]
    fn every_ean13_given_is_valid_and_follows(body in 0u64..999_999_999_999) {
        let highest = with_check_digit(&format!("{body:012}"));
        prop_assert!(is_ean13(&highest));
        let next = next_ean13([highest.as_str()]).unwrap();
        prop_assert!(is_ean13(&next));
        prop_assert_eq!(next.get(..12).unwrap().parse::<u64>().unwrap(), body + 1);
        prop_assert_eq!(next_in_format(AutoBarcode::Ean13, &highest, date(2026, 12, 12), None), Some(next));
    }

    #[test]
    fn the_annual_number_is_the_highest_plus_one(numbers in prop::collection::vec(0u32..20_000, 0..8)) {
        let barcodes: Vec<String> = numbers.iter().map(|n| format!("2026-{n:04}")).collect();
        let next = next_annual(date(2026, 6, 1), barcodes.iter().map(String::as_str));
        let expected = numbers.iter().max().map_or(1, |n| n + 1);
        prop_assert_eq!(next, format!("2026-{expected:04}"));
    }
}
