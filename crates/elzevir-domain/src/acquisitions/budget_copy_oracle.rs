// SPDX-License-Identifier: GPL-3.0-or-later
//! The copy's amounts against Koha's copies, recorded by
//! `tools/koha-parity/budget_copy.pl` (docs/specs/acquisitions/budgets.md, item 24).

use std::collections::BTreeMap;

use super::*;

/// The recording.
const ORACLE: &str = include_str!("../../tests/data/koha-budget-copy-oracle.tsv");

/// The recorded lines that start with `kind`, split at tabs, without the kind.
fn recorded(kind: &str) -> impl Iterator<Item = Vec<&'static str>> + '_ {
    ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |fields| fields.first() == Some(&kind))
        .map(|fields| fields[1..].to_vec())
}

fn amount(text: &str) -> Amount {
    Amount::parse(text, DecimalMark::Point).unwrap()
}

/// The options of each recorded case, as staff would type them in the Elzevir.
fn options(case: &str) -> CopyOptions {
    let change =
        |percent: &str, step: &str| AmountChange::parse(percent, step, DecimalMark::Point).unwrap();
    let changed = |percent: &str, step: &str| CopyOptions {
        change: change(percent, step),
        ..CopyOptions::default()
    };
    match case {
        // Koha ignores a step without a percentage, which the Elzevir refuses; the copy
        // Koha made is the one without options.
        "as-is" | "step-only-5" => CopyOptions::default(),
        "up-16-step-5" => changed("16", "5"),
        "up-10-step-50" => changed("10", "50"),
        "up-10-step-0.05" => changed("10", "0.05"),
        "up-7-step-0.1" => changed("7", "0.1"),
        "down-12.5-step-0.01" => changed("-12.5", "0.01"),
        "up-33.33" => changed("33.33", ""),
        "down-100" => changed("-100", ""),
        "zero-up-16-step-5" => CopyOptions {
            zero_funds: true,
            ..changed("16", "5")
        },
        "locked-no-total" => changed("10", ""),
        "retire-original" => CopyOptions {
            retire_original: true,
            ..CopyOptions::default()
        },
        other => panic!("unknown case {other}"),
    }
}

/// The original budgets the script made: the books budget, which every case but one
/// copies, and the locked budget without a total.
fn original(case: &str) -> Budget {
    let locked = case == "locked-no-total";
    Budget {
        description: "Original".to_owned(),
        first_day: jiff::civil::date(2027, 1, 1),
        last_day: jiff::civil::date(2027, 12, 31),
        total: (!locked).then(|| amount("1000")),
        active: !locked,
        locked,
    }
}

/// Each original fund's amount by code, as the script stored them.
fn original_funds() -> BTreeMap<&'static str, Amount> {
    let mut funds: BTreeMap<_, _> = recorded("fund")
        .filter(|fields| fields[0] == "as-is")
        .map(|fields| (fields[1], amount(fields[5])))
        .collect();
    funds.insert("REV", amount("100"));
    funds
}

#[test]
fn the_recording_has_every_case() {
    assert_eq!(recorded("budget").count(), 12);
    assert_eq!(recorded("fund").count(), 67);
    assert_eq!(
        AmountChange::parse("", "5", DecimalMark::Point),
        Err(CopyRefusal::StepWithoutChange)
    );
}

#[test]
fn each_copy_has_koha_s_total_and_flags() {
    for fields in recorded("budget") {
        let [
            case,
            description,
            first,
            last,
            total,
            active,
            locked,
            original_active,
        ] = fields[..]
        else {
            panic!("bad budget {fields:?}");
        };
        let options = options(case);
        let copy = options
            .budget(
                &original(case),
                description.to_owned(),
                first.parse().unwrap(),
                last.parse().unwrap(),
            )
            .unwrap();
        // Koha writes no total as 0, which the Elzevir reads as none (item 8).
        let koha_total = Some(amount(total)).filter(|total| *total != Amount::ZERO);
        assert_eq!(copy.total, koha_total, "{case}");
        assert_eq!(
            (copy.active, copy.locked),
            (active == "1", locked == "1"),
            "{case}"
        );
        let stays_active = original(case).active && !options.retire_original;
        assert_eq!(stays_active, original_active == "1", "{case}");
    }
}

#[test]
fn each_copied_fund_has_koha_s_amount_to_the_millionth() {
    let originals = original_funds();
    let mut compared = 0;
    for fields in recorded("fund") {
        let (case, code, recorded) = (fields[0], fields[1], amount(fields[5]));
        let copied = options(case).fund_amount(originals[code]).unwrap();
        assert_eq!(copied, recorded, "{case} {code}");
        compared += 1;
    }
    assert_eq!(compared, 67);
}

#[test]
fn a_copied_fund_keeps_everything_but_its_amount() {
    let as_is: BTreeMap<_, _> = recorded("fund")
        .filter(|fields| fields[0] == "as-is")
        .map(|fields| (fields[1], fields))
        .collect();
    for fields in recorded("fund").filter(|fields| fields[1] != "REV") {
        let kept = |row: &[&'static str]| [&row[1..5], &row[6..]].concat();
        assert_eq!(kept(&fields), kept(&as_is[fields[1]]), "{fields:?}");
    }
}
