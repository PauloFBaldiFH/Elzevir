// SPDX-License-Identifier: GPL-3.0-or-later
use jiff::civil::{Date, date};

use super::*;
use crate::serial::numbering::FactoryPattern;

fn rule(unit: &str, issues: i64, units: i64) -> FrequencyRule {
    FrequencyRule::from_koha(Some(unit), issues, units).unwrap()
}

fn monthly() -> FrequencyRule {
    rule("month", 1, 1)
}

fn form(length: Option<(LengthUnit, i64)>) -> TermsForm {
    TermsForm {
        first_issue: Some(date(2027, 1, 15)),
        start: Some(date(2027, 1, 1)),
        length,
        values: [1, 0, 0],
        ..TermsForm::default()
    }
}

fn terms(rule: FrequencyRule, length: Option<(LengthUnit, i64)>) -> Terms {
    form(length).check(rule).unwrap()
}

fn issues(count: u16) -> Length {
    Length::Issues(NonZeroU16::new(count).unwrap())
}

#[test]
fn an_empty_form_gives_every_missing_reason() {
    assert_eq!(
        TermsForm::default().check(monthly()),
        Err(vec![
            TermsRefusal::NoFirstIssue,
            TermsRefusal::NoStart,
            TermsRefusal::NoLengthOrEnd,
        ])
    );
}

#[test]
fn refusals_follow_item_3() {
    let refused = |change: &dyn Fn(&mut TermsForm), rule| {
        let mut form = form(Some((LengthUnit::Issues, 12)));
        change(&mut form);
        form.check(rule).unwrap_err()
    };
    let monthly = monthly();
    for count in [0, -1, 10_000] {
        let refusals = refused(
            &|form| form.length = Some((LengthUnit::Months, count)),
            monthly,
        );
        assert_eq!(refusals, [TermsRefusal::BadLength], "{count}");
    }
    assert_eq!(
        refused(&|form| form.end = Some(date(2026, 12, 31)), monthly),
        [TermsRefusal::EndBeforeStart]
    );
    for days in [-1, 366] {
        assert_eq!(
            refused(&|form| form.grace_days = days, monthly),
            [TermsRefusal::BadGracePeriod]
        );
    }
    assert_eq!(
        refused(&|form| form.irregular = [0, 3].into(), monthly),
        [TermsRefusal::BadIrregular]
    );
    assert_eq!(
        refused(&|form| form.irregular = (1..=1_001).collect(), monthly),
        [TermsRefusal::BadIrregular]
    );
    assert_eq!(
        refused(&|form| form.values = [1, 1_000_000, 0], monthly),
        [TermsRefusal::BadCounter(Slot::Y)]
    );
    assert_eq!(
        refused(&|form| form.inner = [0, 0, -1], monthly),
        [TermsRefusal::BadCounter(Slot::Z)]
    );
    assert_eq!(
        refused(&|form| form.call_number = Some("x".repeat(256)), monthly),
        [TermsRefusal::CallNumberTooLong]
    );
    assert_eq!(
        refused(
            &|form| {
                form.note = Some("é".repeat(2_001));
                form.staff_note = Some("n".repeat(2_001));
            },
            monthly
        ),
        [TermsRefusal::NoteTooLong, TermsRefusal::StaffNoteTooLong]
    );
    for unit in [LengthUnit::Weeks, LengthUnit::Months] {
        assert_eq!(
            refused(
                &|form| form.length = Some((unit, 3)),
                FrequencyRule::Irregular
            ),
            [TermsRefusal::IrregularNeedsIssues]
        );
    }
}

#[test]
fn accepted_terms_keep_the_values_and_trim_the_texts() {
    let mut typed = form(None);
    typed.end = Some(date(2027, 12, 31));
    typed.grace_days = 365;
    typed.irregular = [1, 7].into();
    typed.call_number = Some("  050 REV  ".to_owned());
    typed.note = Some("   ".to_owned());
    typed.staff_note = Some("n".repeat(2_000));
    let terms = typed.check(monthly()).unwrap();
    assert_eq!(terms.length, None);
    assert_eq!(terms.typed_end, Some(date(2027, 12, 31)));
    assert_eq!(terms.grace_days, 365);
    assert_eq!(terms.call_number.as_deref(), Some("050 REV"));
    assert_eq!(terms.note, None);
    assert_eq!(terms.staff_note.map(|note| note.len()), Some(2_000));
    let longest = form(Some((LengthUnit::Issues, 9_999)))
        .check(monthly())
        .unwrap();
    assert_eq!(longest.length, Some(issues(9_999)));
}

#[test]
fn koha_form_end_dates() {
    let (start, first) = (date(2027, 1, 1), date(2027, 1, 15));
    let end = |rule, length| guessed_end_date(rule, start, first, length);
    let count = |n| NonZeroU16::new(n).unwrap();
    assert_eq!(end(monthly(), issues(12)), Some(date(2028, 1, 15)));
    // 3 issues, two a month: 1.5 months, the fraction dropped.
    assert_eq!(end(rule("month", 2, 1), issues(3)), Some(date(2027, 2, 15)));
    // 2 issues, three a week: 14 / 3 days, the fraction dropped.
    assert_eq!(end(rule("week", 3, 1), issues(2)), Some(date(2027, 1, 19)));
    assert_eq!(end(rule("week", 1, 2), issues(3)), Some(date(2027, 2, 26)));
    assert_eq!(end(rule("day", 2, 1), issues(5)), Some(date(2027, 1, 17)));
    assert_eq!(end(rule("day", 1, 12), issues(2)), Some(date(2027, 2, 8)));
    assert_eq!(end(rule("year", 1, 2), issues(3)), Some(date(2033, 1, 15)));
    assert_eq!(end(rule("year", 9, 1), issues(9)), Some(date(2028, 1, 15)));
    assert_eq!(end(FrequencyRule::Irregular, issues(10)), None);
    // Weeks and months count from the start date, whatever the frequency.
    assert_eq!(
        end(FrequencyRule::Irregular, Length::Weeks(count(2))),
        Some(date(2027, 1, 15))
    );
    assert_eq!(
        end(monthly(), Length::Months(count(12))),
        Some(date(2028, 1, 1))
    );
    let month_end = guessed_end_date(
        monthly(),
        date(2027, 1, 31),
        first,
        Length::Months(count(1)),
    );
    assert_eq!(month_end, Some(date(2027, 2, 28)));
}

#[test]
fn a_typed_end_date_wins_over_the_length() {
    let mut typed = form(Some((LengthUnit::Issues, 12)));
    assert_eq!(
        typed.clone().check(monthly()).unwrap().end_date(monthly()),
        Some(date(2028, 1, 15))
    );
    typed.end = Some(date(2027, 6, 30));
    assert_eq!(
        typed.check(monthly()).unwrap().end_date(monthly()),
        Some(date(2027, 6, 30))
    );
    let irregular = terms(FrequencyRule::Irregular, Some((LengthUnit::Issues, 12)));
    assert_eq!(irregular.end_date(FrequencyRule::Irregular), None);
}

#[test]
fn the_first_expected_issue_is_the_first_issue_numbered_from_the_starting_values() {
    let mut typed = form(Some((LengthUnit::Issues, 12)));
    typed.values = [3, 7, 0];
    typed.inner = [2, 0, 0];
    typed.irregular = [1].into();
    let first = typed.check(monthly()).unwrap().first_expected();
    assert_eq!(first.date.published, date(2027, 1, 15));
    assert_eq!(first.date.in_unit, Count::ONE);
    assert_eq!((first.values, first.inner), ([3, 7, 0], [2, 0, 0]));
}

#[test]
fn starting_values_are_the_reset_values() {
    assert_eq!(
        starting_values(&FactoryPattern::Number.pattern()),
        [1, 0, 0]
    );
    assert_eq!(
        starting_values(&FactoryPattern::Seasonal.pattern()),
        [0, 1, 0]
    );
}

fn dates(previews: &[PreviewIssue]) -> Vec<String> {
    previews
        .iter()
        .map(|preview| {
            preview
                .published
                .map_or_else(|| "-".to_owned(), |date| date.to_string())
        })
        .collect()
}

#[test]
fn the_preview_stops_after_the_length() {
    let number = FactoryPattern::Number.pattern();
    let weekly = rule("week", 1, 1);
    let previews = terms(weekly, Some((LengthUnit::Issues, 3))).preview(weekly, &number);
    assert_eq!(dates(&previews), ["2027-01-15", "2027-01-22", "2027-01-29"]);
    assert_eq!(
        previews.iter().map(|p| p.position).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(
        previews.iter().map(|p| p.values[0]).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    // Four weeks from the first issue: the issue on the fourth week's end is not shown.
    let previews = terms(weekly, Some((LengthUnit::Weeks, 4))).preview(weekly, &number);
    assert_eq!(previews.len(), 4);
    let previews = terms(monthly(), Some((LengthUnit::Months, 3))).preview(monthly(), &number);
    assert_eq!(dates(&previews), ["2027-01-15", "2027-02-15", "2027-03-15"]);
    let mut typed = form(Some((LengthUnit::Issues, 12)));
    typed.end = Some(date(2027, 3, 15));
    let previews = typed.check(monthly()).unwrap().preview(monthly(), &number);
    assert_eq!(
        dates(&previews),
        ["2027-01-15", "2027-02-15"],
        "the end date stops it"
    );
    let open = Terms {
        length: None,
        ..terms(monthly(), Some((LengthUnit::Issues, 1)))
    };
    assert_eq!(open.preview(monthly(), &number).len(), DEFAULT_PREVIEW);
    let daily = rule("day", 1, 1);
    let long = terms(daily, Some((LengthUnit::Months, 120)));
    assert_eq!(long.preview(daily, &number).len(), MAX_PREVIEW);
}

#[test]
fn the_preview_marks_irregular_positions_without_skipping_them() {
    let number = FactoryPattern::Number.pattern();
    let mut typed = form(Some((LengthUnit::Issues, 5)));
    typed.irregular = [2, 4].into();
    typed.skip_numbers = true;
    let previews = typed.check(monthly()).unwrap().preview(monthly(), &number);
    assert_eq!(
        dates(&previews),
        [
            "2027-01-15",
            "2027-02-15",
            "2027-03-15",
            "2027-04-15",
            "2027-05-15"
        ]
    );
    assert_eq!(
        previews.iter().map(|p| p.values[0]).collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
    assert_eq!(
        previews.iter().map(|p| p.irregular).collect::<Vec<_>>(),
        [false, true, false, true, false]
    );
}

#[test]
fn an_irregular_frequency_previews_numbers_without_dates() {
    let number = FactoryPattern::VolumeNumber.pattern();
    let irregular = FrequencyRule::Irregular;
    let mut typed = form(Some((LengthUnit::Issues, 4)));
    typed.values = [1, 11, 0];
    let previews = typed.check(irregular).unwrap().preview(irregular, &number);
    assert_eq!(dates(&previews), ["2027-01-15", "-", "-", "-"]);
    assert_eq!(
        previews
            .iter()
            .map(|p| (p.values[0], p.values[1]))
            .collect::<Vec<_>>(),
        [(1, 11), (1, 12), (1, 1), (1, 2)]
    );
}

#[test]
fn a_preview_from_the_expected_issue_continues_the_first_one() {
    let number = FactoryPattern::Number.pattern();
    let mut typed = form(Some((LengthUnit::Issues, 5)));
    typed.irregular = [4].into();
    let terms = typed.check(monthly()).unwrap();
    let whole = terms.preview(monthly(), &number);
    let third = ExpectedIssue {
        date: IssueDate {
            published: date(2027, 3, 15),
            in_unit: Count::ONE,
        },
        values: [3, 0, 0],
        inner: [0, 0, 0],
    };
    let rest = terms.preview_from(monthly(), &number, third, PreviewStart::Dated(3));
    assert_eq!(rest, whole[2..], "positions, numbers and marks carry on");
    assert_eq!(
        terms.preview_from(
            monthly(),
            &number,
            terms.first_expected(),
            PreviewStart::Dated(1)
        ),
        whole
    );
    let past = ExpectedIssue {
        date: IssueDate {
            published: date(2027, 6, 15),
            in_unit: Count::ONE,
        },
        values: [6, 0, 0],
        inner: [0, 0, 0],
    };
    assert!(
        terms
            .preview_from(monthly(), &number, past, PreviewStart::Dated(6))
            .is_empty(),
        "a length in issues counts the issues passed"
    );
    let irregular = FrequencyRule::Irregular;
    let undated = form(Some((LengthUnit::Issues, 4)))
        .check(irregular)
        .unwrap();
    let rest = undated.preview_from(irregular, &number, third, PreviewStart::Undated(3));
    assert_eq!(dates(&rest), ["-", "-"]);
    assert_eq!(rest.iter().map(|p| p.values[0]).collect::<Vec<_>>(), [3, 4]);
}

/// The recording of `tools/koha-parity/serials_preview.py`.
const ORACLE: &str = include_str!("../../tests/data/koha-preview-oracle.tsv");

#[test]
fn the_preview_is_koha_s() {
    let number = FactoryPattern::Number.pattern();
    let mut previews = 0;
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [
            _,
            unit,
            issues,
            units,
            first,
            unit_of_length,
            length,
            end,
            recorded @ ..,
        ] = &fields[..]
        else {
            panic!("bad line {line}");
        };
        let rule = if *unit == "-" {
            FrequencyRule::Irregular
        } else {
            rule(unit, issues.parse().unwrap(), units.parse().unwrap())
        };
        let length_unit = match *unit_of_length {
            "issues" => LengthUnit::Issues,
            "weeks" => LengthUnit::Weeks,
            _ => LengthUnit::Months,
        };
        let first: Date = first.parse().unwrap();
        let end: Option<Date> = (*end != "-").then(|| end.parse().unwrap());
        // Koha's page ignores the start date; it only has to be on or before the end.
        let start = end.map_or(first, |end| end.min(first));
        let typed = TermsForm {
            first_issue: Some(first),
            start: Some(start),
            length: Some((length_unit, length.parse().unwrap())),
            end,
            values: starting_values(&number),
            ..TermsForm::default()
        };
        let predicted: Vec<String> = typed
            .check(rule)
            .unwrap()
            .preview(rule, &number)
            .iter()
            .map(|issue| {
                // Koha offers no tick box on the first issue nor for an irregular frequency.
                let tick = if issue.position == 1 || rule == FrequencyRule::Irregular {
                    "-".to_owned()
                } else {
                    issue.position.to_string()
                };
                let date = issue
                    .published
                    .map_or_else(|| "-".to_owned(), |date| date.to_string());
                format!(
                    "{date}|{}|{tick}",
                    number.render(
                        issue.values,
                        first,
                        &crate::serial::numbering::tests::English
                    )
                )
            })
            .collect();
        assert_eq!(predicted, recorded, "{}", fields[..8].join(" "));
        previews += 1;
    }
    assert_eq!(previews, 150);
}
