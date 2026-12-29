// SPDX-License-Identifier: GPL-3.0-or-later
use jiff::civil::{Date, date};
use proptest::prelude::*;

use super::*;
use crate::serial::numbering::tests::English;
use crate::serial::numbering::{Counter, CounterDisplay, FactoryPattern, Slot};
use crate::serial::subscription::Terms;

fn rule(unit: &str, issues: i64, units: i64) -> FrequencyRule {
    FrequencyRule::from_koha(Some(unit), issues, units).unwrap()
}

fn schedule(rule: FrequencyRule, first: Date, irregular: &[i64]) -> Schedule {
    Schedule {
        rule,
        first_issue: first,
        irregular: irregular.iter().copied().collect(),
        skip_numbers: false,
    }
}

fn count(value: i64) -> Count {
    Count::new(value).unwrap()
}

/// The dates after the first issue, as Koha's `GetNextDate.t` chains them.
fn chain(schedule: &Schedule, steps: usize) -> Vec<String> {
    let mut issue = IssueDate {
        published: schedule.first_issue,
        in_unit: Count::ONE,
    };
    (0..steps)
        .map(|_| {
            issue = schedule.next_date(issue).unwrap();
            issue.published.to_string()
        })
        .collect()
}

fn first_1970(rule: FrequencyRule, irregular: &[i64]) -> Schedule {
    schedule(rule, date(1970, 1, 1), irregular)
}

#[test]
fn koha_next_date_by_day() {
    let daily = rule("day", 1, 1);
    assert_eq!(
        chain(&first_1970(daily, &[]), 3),
        ["1970-01-02", "1970-01-03", "1970-01-04"]
    );
    assert_eq!(
        chain(&first_1970(daily, &[2, 4]), 3),
        ["1970-01-03", "1970-01-05", "1970-01-06"]
    );
    let twice = rule("day", 2, 1);
    assert_eq!(
        chain(&first_1970(twice, &[]), 4),
        ["1970-01-01", "1970-01-02", "1970-01-02", "1970-01-03"]
    );
    assert_eq!(
        chain(&first_1970(twice, &[3, 5, 6]), 5),
        [
            "1970-01-01",
            "1970-01-02",
            "1970-01-04",
            "1970-01-04",
            "1970-01-05"
        ]
    );
    let every_two = rule("day", 1, 2);
    assert_eq!(
        chain(&first_1970(every_two, &[]), 2),
        ["1970-01-03", "1970-01-05"]
    );
    assert_eq!(
        chain(&first_1970(every_two, &[3]), 3),
        ["1970-01-03", "1970-01-07", "1970-01-09"]
    );
}

#[test]
fn koha_next_date_by_week() {
    let weekly = rule("week", 1, 1);
    assert_eq!(
        chain(&first_1970(weekly, &[]), 2),
        ["1970-01-08", "1970-01-15"]
    );
    assert_eq!(
        chain(&first_1970(weekly, &[3]), 3),
        ["1970-01-08", "1970-01-22", "1970-01-29"]
    );
    let every_two = rule("week", 1, 2);
    assert_eq!(
        chain(&first_1970(every_two, &[]), 3),
        ["1970-01-15", "1970-01-29", "1970-02-12"]
    );
    assert_eq!(
        chain(&first_1970(every_two, &[3]), 3),
        ["1970-01-15", "1970-02-12", "1970-02-26"]
    );
    let twice = rule("week", 2, 1);
    assert_eq!(
        chain(&first_1970(twice, &[]), 4),
        ["1970-01-04", "1970-01-08", "1970-01-11", "1970-01-15"]
    );
    assert_eq!(
        chain(&first_1970(twice, &[3, 5, 6]), 5),
        [
            "1970-01-04",
            "1970-01-11",
            "1970-01-22",
            "1970-01-25",
            "1970-01-29"
        ]
    );
    let six = rule("week", 6, 1);
    let from_sixth = |irregular: &[i64]| schedule(six, date(1970, 1, 6), irregular);
    assert_eq!(
        chain(&from_sixth(&[]), 6),
        [
            "1970-01-07",
            "1970-01-08",
            "1970-01-09",
            "1970-01-10",
            "1970-01-11",
            "1970-01-13"
        ]
    );
    assert_eq!(
        chain(&from_sixth(&[3, 5, 6]), 4),
        ["1970-01-07", "1970-01-09", "1970-01-13", "1970-01-14"]
    );
}

#[test]
fn koha_next_date_by_month() {
    let monthly = rule("month", 1, 1);
    assert_eq!(
        chain(&first_1970(monthly, &[]), 3),
        ["1970-02-01", "1970-03-01", "1970-04-01"]
    );
    assert_eq!(
        chain(&first_1970(monthly, &[2, 4]), 3),
        ["1970-03-01", "1970-05-01", "1970-06-01"]
    );
    let every_two = rule("month", 1, 2);
    assert_eq!(
        chain(&first_1970(every_two, &[]), 3),
        ["1970-03-01", "1970-05-01", "1970-07-01"]
    );
    assert_eq!(
        chain(&first_1970(every_two, &[2, 3]), 3),
        ["1970-07-01", "1970-09-01", "1970-11-01"]
    );
    let twice = rule("month", 2, 1);
    assert_eq!(
        chain(&first_1970(twice, &[]), 4),
        ["1970-01-16", "1970-02-01", "1970-02-16", "1970-03-01"]
    );
    assert_eq!(
        chain(&first_1970(twice, &[3, 5, 6]), 5),
        [
            "1970-01-16",
            "1970-02-16",
            "1970-04-01",
            "1970-04-16",
            "1970-05-01"
        ]
    );
}

#[test]
fn koha_next_date_by_year() {
    let yearly = rule("year", 1, 1);
    assert_eq!(
        chain(&first_1970(yearly, &[]), 3),
        ["1971-01-01", "1972-01-01", "1973-01-01"]
    );
    assert_eq!(
        chain(&first_1970(yearly, &[2, 4]), 3),
        ["1972-01-01", "1974-01-01", "1975-01-01"]
    );
    let every_two = rule("year", 1, 2);
    assert_eq!(
        chain(&first_1970(every_two, &[]), 3),
        ["1972-01-01", "1974-01-01", "1976-01-01"]
    );
    let skipping = first_1970(every_two, &[2, 4]);
    assert_eq!(
        chain(&skipping, 3),
        ["1974-01-01", "1978-01-01", "1980-01-01"]
    );
    // Test +2 year from Feb 29, with the subscription where the chain above left it.
    let leap = IssueDate {
        published: date(1980, 2, 29),
        in_unit: Count::ONE,
    };
    assert_eq!(
        skipping.next_date(leap).unwrap().published,
        date(1982, 2, 28)
    );
    let twice = rule("year", 2, 1);
    assert_eq!(
        chain(&first_1970(twice, &[]), 4),
        ["1970-07-02", "1971-01-01", "1971-07-02", "1972-01-01"]
    );
    assert_eq!(
        chain(&first_1970(twice, &[3, 5, 6]), 5),
        [
            "1970-07-02",
            "1971-07-02",
            "1973-01-01",
            "1973-07-02",
            "1974-01-01"
        ]
    );
}

#[test]
fn koha_next_date_nine_a_year_comes_back_each_year() {
    let nine = schedule(rule("year", 9, 1), date(1970, 8, 10), &[]);
    let dates = chain(&nine, 27);
    assert_eq!(dates[8], "1971-08-10", "1 year passed");
    assert_eq!(dates[17], "1972-08-10", "2 years passed (leap year)");
    assert_eq!(dates[26], "1973-08-10", "3 years passed");
    let back = |in_unit| {
        let issue = IssueDate {
            published: date(1973, 8, 1),
            in_unit: count(in_unit),
        };
        nine.next_date(issue).unwrap().published
    };
    assert_eq!(
        back(1),
        date(1973, 9, 10),
        "back 9 days, without annual correction"
    );
    assert_eq!(
        back(9),
        date(1973, 9, 15),
        "last in cycle, with annual correction"
    );
}

#[test]
fn an_irregular_frequency_predicts_nothing() {
    let irregular = first_1970(FrequencyRule::Irregular, &[]);
    let first = IssueDate {
        published: date(1970, 1, 1),
        in_unit: Count::ONE,
    };
    assert_eq!(irregular.next_date(first), None);
    assert_eq!(irregular.position(date(1972, 12, 31), Count::ONE), None);
    assert_eq!(
        irregular.end_date(first, Length::Issues(NonZeroU16::MIN)),
        None
    );
    assert_eq!(irregular.number_steps(date(1972, 12, 31), Count::ONE), 1);
}

#[test]
fn koha_fictive_issue_numbers() {
    let at = |unit, issues, units, first, published, in_unit| {
        schedule(rule(unit, issues, units), first, &[])
            .position(published, count(in_unit))
            .unwrap()
    };
    let d = date;
    // Yearly.
    assert_eq!(at("year", 1, 1, d(1972, 2, 10), d(1973, 2, 9), 1), 1);
    assert_eq!(at("year", 1, 1, d(1972, 2, 10), d(1973, 2, 10), 1), 2);
    assert_eq!(at("year", 1, 3, d(1972, 2, 20), d(1975, 2, 19), 1), 1);
    assert_eq!(at("year", 1, 3, d(1972, 2, 20), d(1975, 2, 20), 1), 2);
    assert_eq!(at("year", 5, 1, d(1972, 2, 29), d(1972, 5, 11), 1), 1);
    assert_eq!(at("year", 5, 1, d(1972, 2, 29), d(1972, 5, 12), 2), 2);
    assert_eq!(at("year", 5, 1, d(1972, 2, 29), d(1973, 2, 27), 5), 5);
    assert_eq!(at("year", 5, 1, d(1972, 2, 29), d(1973, 2, 28), 1), 6);
    // Monthly.
    assert_eq!(at("month", 1, 5, d(1972, 2, 10), d(1972, 7, 9), 1), 1);
    assert_eq!(at("month", 1, 5, d(1972, 2, 10), d(1972, 7, 10), 1), 2);
    assert_eq!(at("month", 1, 5, d(1972, 2, 10), d(1973, 5, 9), 1), 3);
    assert_eq!(at("month", 1, 5, d(1972, 2, 10), d(1973, 5, 10), 1), 4);
    assert_eq!(at("month", 4, 1, d(1972, 2, 22), d(1972, 2, 28), 1), 1);
    assert_eq!(at("month", 4, 1, d(1972, 2, 22), d(1972, 2, 29), 2), 2);
    assert_eq!(at("month", 4, 1, d(1972, 2, 22), d(1972, 3, 21), 4), 4);
    assert_eq!(at("month", 4, 1, d(1972, 2, 22), d(1972, 3, 22), 1), 5);
    // Weekly.
    assert_eq!(at("week", 1, 7, d(1972, 2, 10), d(1972, 3, 29), 1), 1);
    assert_eq!(at("week", 1, 7, d(1972, 2, 10), d(1972, 3, 30), 1), 2);
    assert_eq!(at("week", 3, 1, d(1972, 2, 3), d(1972, 2, 9), 3), 3);
    assert_eq!(at("week", 3, 1, d(1972, 2, 3), d(1972, 2, 10), 1), 4);
    // Daily.
    assert_eq!(at("day", 1, 12, d(1972, 3, 16), d(1972, 3, 27), 1), 1);
    assert_eq!(at("day", 1, 12, d(1972, 3, 16), d(1972, 3, 28), 1), 2);
    assert_eq!(at("day", 3, 1, d(1972, 4, 23), d(1972, 5, 1), 3), 27);
    assert_eq!(at("day", 3, 1, d(1972, 4, 23), d(1972, 5, 2), 1), 28);
}

fn plain(add: i64, every: i64, ceiling: i64, reset_to: i64, display: CounterDisplay) -> Counter {
    Counter {
        label: None,
        add,
        every,
        ceiling,
        reset_to,
        display,
    }
}

/// Koha's `t/db_dependent/Serials/GetNextSeq.t`: one issue a day from 1970-01-01, the
/// numbers of irregular issues skipped, and each number taken with the issue's own date,
/// as the test's `_next_seq` takes it.
fn skipped_numbers(
    irregular: &[i64],
    formula: &str,
    counters: [Option<Counter>; 3],
    start: [i64; 3],
    issues: usize,
) -> Vec<String> {
    let mut schedule = first_1970(rule("day", 1, 1), irregular);
    schedule.skip_numbers = true;
    let pattern = NumberingPattern::new(formula, counters).unwrap();
    let (mut values, mut inner) = (start, [0; 3]);
    let mut issue = IssueDate {
        published: schedule.first_issue,
        in_unit: Count::ONE,
    };
    let mut numbers = Vec::new();
    for index in 0..issues {
        if index > 0 {
            issue = schedule.next_date(issue).unwrap();
        }
        for _ in 0..schedule.number_steps(issue.published, issue.in_unit) {
            (values, inner) = pattern.next(values, inner);
        }
        numbers.push(pattern.render(values, issue.published, &English));
    }
    numbers
}

#[test]
fn koha_next_numbers_skip_irregular_issues() {
    let one =
        |ceiling, reset_to, display| [Some(plain(1, 1, ceiling, reset_to, display)), None, None];
    let number = CounterDisplay::Number;
    assert_eq!(
        skipped_numbers(&[3, 5], "X: {X}", one(4, 1, number), [1; 3], 4),
        ["X: 2", "X: 4", "X: 2", "X: 3"]
    );
    assert_eq!(
        skipped_numbers(
            &[3, 4, 6],
            "X: {X}",
            one(7, 1, CounterDisplay::DayName),
            [1; 3],
            5
        ),
        [
            "X: Tuesday",
            "X: Friday",
            "X: Sunday",
            "X: Monday",
            "X: Tuesday"
        ]
    );
    let months = [
        Some(plain(2, 1, 11, 0, CounterDisplay::MonthName)),
        None,
        None,
    ];
    assert_eq!(
        skipped_numbers(&[3, 4, 6], "X: {X}", months, [0, 1, 1], 5),
        [
            "X: March",
            "X: September",
            "X: January",
            "X: March",
            "X: May"
        ]
    );
    assert_eq!(
        skipped_numbers(
            &[3, 4, 6],
            "X: {X}",
            one(3, 0, CounterDisplay::Season),
            [0, 1, 1],
            5
        ),
        [
            "X: Summer",
            "X: Spring",
            "X: Fall",
            "X: Winter",
            "X: Spring"
        ]
    );
    let two = [
        Some(plain(1, 1, 4, 1, number)),
        Some(plain(1, 4, 12, 1, number)),
        None,
    ];
    assert_eq!(
        skipped_numbers(&[3, 4, 6], "Y: {Y}, X: {X}", two, [1; 3], 5),
        [
            "Y: 1, X: 2",
            "Y: 2, X: 1",
            "Y: 2, X: 3",
            "Y: 2, X: 4",
            "Y: 3, X: 1"
        ]
    );
    let three = [
        Some(plain(1, 1, 4, 1, number)),
        Some(plain(1, 4, 8, 1, number)),
        Some(plain(1, 32, 12, 1, number)),
    ];
    let numbers = skipped_numbers(
        &[3, 4, 6, 110],
        "Z: {Z}, Y: {Y}, X: {X}",
        three,
        [1; 3],
        108,
    );
    assert_eq!(
        numbers[..4],
        [
            "Z: 1, Y: 1, X: 2",
            "Z: 1, Y: 2, X: 1",
            "Z: 1, Y: 2, X: 3",
            "Z: 1, Y: 2, X: 4"
        ]
    );
    assert_eq!(
        numbers[104..],
        [
            "Z: 4, Y: 4, X: 1",
            "Z: 4, Y: 4, X: 3",
            "Z: 4, Y: 4, X: 4",
            "Z: 4, Y: 5, X: 1"
        ],
        "the 110th issue is skipped"
    );
}

#[test]
fn numbers_move_once_without_skipping() {
    let mut schedule = first_1970(rule("day", 1, 1), &[2, 3]);
    assert_eq!(
        schedule.number_steps(date(1970, 1, 1), Count::ONE),
        1,
        "skip_serialseq off"
    );
    schedule.skip_numbers = true;
    assert_eq!(schedule.number_steps(date(1970, 1, 1), Count::ONE), 3);
    assert_eq!(schedule.number_steps(date(1970, 1, 3), Count::ONE), 1);
    schedule.irregular.clear();
    assert_eq!(schedule.number_steps(date(1970, 1, 1), Count::ONE), 1);
}

#[test]
fn end_dates_by_issues_weeks_and_months() {
    let monthly = schedule(rule("month", 1, 1), date(2027, 1, 15), &[]);
    let start = IssueDate {
        published: date(2027, 1, 15),
        in_unit: Count::ONE,
    };
    let length = |n| NonZeroU16::new(n).unwrap();
    assert_eq!(
        monthly.end_date(start, Length::Issues(length(12))),
        Some(date(2028, 1, 15))
    );
    assert_eq!(
        monthly.end_date(start, Length::Weeks(length(2))),
        Some(date(2027, 1, 29))
    );
    assert_eq!(
        monthly.end_date(start, Length::Months(length(12))),
        Some(date(2028, 1, 15))
    );
    let month_end = IssueDate {
        published: date(2027, 1, 31),
        in_unit: Count::ONE,
    };
    assert_eq!(
        monthly.end_date(month_end, Length::Months(length(1))),
        Some(date(2027, 2, 28))
    );
    // Koha's ReNewSubscription.t: renewed from 2016-01-01 for 12 months.
    let renewed = IssueDate {
        published: date(2016, 1, 1),
        in_unit: Count::ONE,
    };
    assert_eq!(
        monthly.end_date(renewed, Length::Months(length(12))),
        Some(date(2017, 1, 1))
    );
    // Irregular issues are skipped on the way, as `GetNextDate` skips them.
    let skipping = schedule(rule("month", 1, 1), date(2027, 1, 15), &[3]);
    assert_eq!(
        skipping.end_date(start, Length::Issues(length(2))),
        Some(date(2027, 4, 15))
    );
}

#[test]
fn expiry_compares_the_latest_issue_with_the_end() {
    let end = date(2027, 12, 31);
    assert!(!has_expired(None, end));
    assert!(!has_expired(Some(date(2027, 12, 30)), end));
    assert!(has_expired(Some(end), end));
    assert!(!has_strictly_expired(end, end));
    assert!(has_strictly_expired(date(2028, 1, 1), end));
    let monthly = schedule(rule("month", 1, 1), date(2027, 1, 31), &[]);
    let latest = |published| IssueDate {
        published,
        in_unit: Count::ONE,
    };
    assert!(!monthly.about_to_expire(latest(date(2027, 10, 31)), end));
    assert!(monthly.about_to_expire(latest(date(2027, 12, 1)), end));
    let irregular = schedule(FrequencyRule::Irregular, date(2027, 1, 31), &[]);
    assert!(!irregular.about_to_expire(latest(date(2027, 12, 30)), end));
}

/// The recording of `tools/koha-parity/serials_prediction.pl`.
const ORACLE: &str = include_str!("../../tests/data/koha-prediction-oracle.tsv");

fn oracle_lines(kind: &str) -> impl Iterator<Item = Vec<&'static str>> + '_ {
    ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |fields| fields.first() == Some(&kind))
}

fn parse_date(text: &str) -> Date {
    text.parse().unwrap()
}

#[test]
fn the_units_between_two_dates_are_koha_s() {
    let mut pairs = 0;
    for fields in oracle_lines("delta") {
        let [_, from, to, days, weeks, months, years] = fields[..] else {
            panic!("bad line {fields:?}");
        };
        let (from, to) = (parse_date(from), parse_date(to));
        let units = TimeUnit::ALL.map(|unit| units_between(from, to, unit).unwrap().to_string());
        assert_eq!(units, [days, weeks, months, years], "from {from} to {to}");
        pairs += 1;
    }
    assert_eq!(pairs, 123);
}

/// The counters a subscription starts with: each counter's reset value, as the recording
/// sets them.
fn starting_values(pattern: &NumberingPattern) -> [i64; 3] {
    Slot::ALL.map(|slot| pattern.counter(slot).map_or(0, |counter| counter.reset_to))
}

fn shown(issue: &ExpectedIssue, pattern: &NumberingPattern) -> String {
    format!(
        "{}|{}|{}",
        issue.date.published,
        issue.date.in_unit.get(),
        pattern.render(issue.values, issue.date.published, &English)
    )
}

#[test]
fn the_next_24_issues_are_koha_s() {
    let mut on_purpose = Vec::new();
    let mut scenarios = 0;
    for fields in oracle_lines("scenario") {
        let [
            _,
            unit,
            issues,
            units,
            first,
            irregular,
            skip,
            key,
            recorded @ ..,
        ] = &fields[..]
        else {
            panic!("bad line {fields:?}");
        };
        let rule = rule(unit, issues.parse().unwrap(), units.parse().unwrap());
        let irregular: Vec<i64> = if *irregular == "-" {
            Vec::new()
        } else {
            irregular
                .split(';')
                .map(|position| position.parse().unwrap())
                .collect()
        };
        let mut schedule = schedule(rule, parse_date(first), &irregular);
        schedule.skip_numbers = *skip == "1";
        let pattern = FactoryPattern::from_key(key).unwrap().pattern();
        let mut issue = ExpectedIssue {
            date: IssueDate {
                published: schedule.first_issue,
                in_unit: Count::ONE,
            },
            values: starting_values(&pattern),
            inner: [0; 3],
        };
        let mut predicted = vec![shown(&issue, &pattern)];
        while predicted.len() < recorded.len() {
            issue = schedule.next_issue(&pattern, issue).unwrap();
            predicted.push(shown(&issue, &pattern));
        }
        if predicted != recorded {
            on_purpose.push(fields[1..7].join(" "));
        }
        scenarios += 1;
    }
    assert_eq!(scenarios, 162);
    // Koha counts the position from the date, one short after a month step fell on a shorter
    // month, so it skips the issue after the one marked (item 7.1).
    let differ = [
        ("month 1 1 2027-01-31 2;3;7", ["0", "1"]),
        ("month 1 3 2028-02-29 2;3;7", ["0", "1"]),
        ("month 1 6 2028-02-29 2;3;7", ["0", "1"]),
    ];
    let differ: Vec<String> = differ
        .iter()
        .flat_map(|(scenario, skip)| skip.map(|skip| format!("{scenario} {skip}")))
        .collect();
    assert_eq!(on_purpose, differ);
}

/// The issues the preview marks "not published" are the ones prediction skips, whatever the day
/// of the first issue (item 7.1; audit of rules, ACQ-7).
#[test]
fn what_the_preview_marks_is_what_prediction_skips() {
    let starts = [
        date(2027, 1, 5),
        date(2027, 1, 29),
        date(2027, 1, 30),
        date(2027, 1, 31),
        date(2028, 2, 29),
        date(2027, 8, 31),
    ];
    let rules = [
        ("month", 1, 1),
        ("month", 1, 2),
        ("month", 1, 3),
        ("month", 1, 6),
        ("month", 2, 1),
        ("month", 3, 1),
        ("year", 1, 1),
        ("year", 4, 1),
        ("week", 1, 2),
    ];
    let pattern = FactoryPattern::Number.pattern();
    for start in starts {
        for (unit, issues, units) in rules {
            for marked in [vec![2], vec![5], vec![3, 5, 6], vec![4, 9]] {
                let schedule = schedule(rule(unit, issues, units), start, &marked);
                let terms = Terms {
                    first_issue: start,
                    start,
                    length: None,
                    typed_end: None,
                    grace_days: 0,
                    irregular: schedule.irregular.clone(),
                    skip_numbers: false,
                    values: [1, 0, 0],
                    inner: [0; 3],
                    call_number: None,
                    note: None,
                    staff_note: None,
                };
                let marks = terms.preview(schedule.rule, &pattern);
                let expected: Vec<Date> = marks
                    .iter()
                    .filter(|issue| !issue.irregular)
                    .filter_map(|issue| issue.published)
                    .collect();
                let mut at = IssueDate {
                    published: start,
                    in_unit: Count::ONE,
                };
                let mut predicted = vec![at.published];
                while predicted.len() < expected.len() {
                    at = schedule.next_date(at).unwrap();
                    predicted.push(at.published);
                }
                assert_eq!(
                    predicted, expected,
                    "{unit} {issues} {units} {start} {marked:?}"
                );
            }
        }
    }
}

proptest! {
    #[test]
    fn one_issue_every_n_days_or_weeks_moves_one_position(
        days in 0_i64..20_000,
        units in 1_i64..=99,
        week in any::<bool>(),
        issues in 1_usize..30,
    ) {
        let first = date(2000, 1, 1).checked_add(days.days()).unwrap();
        let unit = if week { "week" } else { "day" };
        let length = if week { 7 * units } else { units };
        let schedule = schedule(rule(unit, 1, units), first, &[]);
        let mut issue = IssueDate { published: first, in_unit: Count::ONE };
        for position in 1..=issues {
            prop_assert_eq!(schedule.position(issue.published, issue.in_unit), Some(i64::try_from(position).unwrap()));
            let next = schedule.next_date(issue).unwrap();
            prop_assert_eq!(days_between(issue.published, next.published), length);
            issue = next;
        }
    }

    #[test]
    fn days_and_weeks_between_change_sign_with_the_order(
        from in 0_i64..40_000,
        to in 0_i64..40_000,
    ) {
        let base = date(1950, 1, 1);
        let (from, to) = (base.checked_add(from.days()).unwrap(), base.checked_add(to.days()).unwrap());
        for unit in [TimeUnit::Day, TimeUnit::Week] {
            prop_assert_eq!(units_between(from, to, unit), units_between(to, from, unit).map(|units| -units));
        }
    }

    #[test]
    fn a_month_step_keeps_the_day_or_the_month_end(
        days in 0_i64..40_000,
        months in -1200_i64..1200,
    ) {
        let start = date(1950, 1, 1).checked_add(days.days()).unwrap();
        let moved = add_months(start, months).unwrap();
        prop_assert!(moved.day() == start.day() || (moved.day() < start.day() && moved.day() == moved.days_in_month()));
        let index = |date: Date| i64::from(date.year()) * 12 + i64::from(date.month());
        prop_assert_eq!(index(moved) - index(start), months);
    }
}
