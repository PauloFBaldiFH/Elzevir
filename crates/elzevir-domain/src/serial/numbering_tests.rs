// SPDX-License-Identifier: GPL-3.0-or-later
use jiff::civil::date;

use super::*;

/// English names, as Koha prints them for a subscription without a locale.
pub(in crate::serial) struct English;

impl CalendarNames for English {
    fn weekday(&self, index: u8, short: bool) -> String {
        let names = [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ];
        let name = names.get(usize::from(index)).copied().unwrap_or("?");
        if short {
            name.get(..3).unwrap_or(name).to_owned()
        } else {
            name.to_owned()
        }
    }

    fn month(&self, index: u8, short: bool) -> String {
        let names = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let name = names.get(usize::from(index)).copied().unwrap_or("?");
        if short {
            name.get(..3).unwrap_or(name).to_owned()
        } else {
            name.to_owned()
        }
    }

    fn season(&self, index: u8, short: bool) -> String {
        let (long, abbreviated) = match index {
            0 => ("Spring", "Spr"),
            1 => ("Summer", "Sum"),
            2 => ("Fall", "Fal"),
            _ => ("Winter", "Win"),
        };
        if short { abbreviated } else { long }.to_owned()
    }
}

fn counter(add: i64, every: i64, ceiling: i64, reset_to: i64, display: CounterDisplay) -> Counter {
    Counter {
        label: None,
        add,
        every,
        ceiling,
        reset_to,
        display,
    }
}

#[test]
fn a_formula_renders_counters_and_dates() {
    let pattern = NumberingPattern::new(
        "Vol. {X}, No. {Y} ({MonthName} {Day}, {Year}; {DayName} {Month})",
        [
            Some(counter(1, 12, 99_999, 1, CounterDisplay::Number)),
            Some(counter(1, 1, 12, 1, CounterDisplay::Number)),
            None,
        ],
    )
    .unwrap();
    let text = pattern.render([3, 7, 0], date(2026, 3, 5), &English);
    assert_eq!(text, "Vol. 3, No. 7 (March 5, 2026; Thursday 3)");
}

#[test]
fn counter_names_cycle_from_sunday_january_and_spring() {
    assert_eq!(counter_text(0, CounterDisplay::DayName, &English), "Sunday");
    assert_eq!(
        counter_text(8, CounterDisplay::DayAbbreviation, &English),
        "Mon"
    );
    assert_eq!(
        counter_text(13, CounterDisplay::MonthName, &English),
        "February"
    );
    assert_eq!(
        counter_text(-1, CounterDisplay::MonthAbbreviation, &English),
        "Dec"
    );
    assert_eq!(counter_text(5, CounterDisplay::Season, &English), "Summer");
    assert_eq!(
        counter_text(3, CounterDisplay::SeasonAbbreviation, &English),
        "Win"
    );
    assert_eq!(counter_text(-4, CounterDisplay::Number, &English), "-4");
}

#[test]
fn the_seasonal_sample_starts_at_the_reset_values() {
    let pattern = NumberingPattern::new(
        "{X} {Y}",
        [
            Some(counter(1, 1, 3, 0, CounterDisplay::Season)),
            Some(counter(1, 4, 99_999, 1, CounterDisplay::Number)),
            None,
        ],
    )
    .unwrap();
    assert_eq!(pattern.sample(date(2026, 1, 1), &English), "Spring 1");
}

#[test]
fn refusals_follow_item_10() {
    let filled = Some(counter(1, 1, 10, 1, CounterDisplay::Number));
    assert_eq!(
        NumberingPattern::new("  ", [None, None, None]),
        Err(PatternRefusal::BadFormula)
    );
    let long = "x".repeat(MAX_FORMULA_CHARS + 1);
    assert_eq!(
        NumberingPattern::new(&long, [None, None, None]),
        Err(PatternRefusal::BadFormula)
    );
    assert_eq!(
        NumberingPattern::new("No. {x}", [filled.clone(), None, None]),
        Err(PatternRefusal::UnknownPlaceholder("x".to_owned()))
    );
    assert_eq!(
        NumberingPattern::new("{X}.{Y}", [filled.clone(), None, None]),
        Err(PatternRefusal::MissingCounter(Slot::Y))
    );
    assert_eq!(
        NumberingPattern::new(
            "{X}",
            [
                Some(counter(1, 0, 10, 1, CounterDisplay::Number)),
                None,
                None
            ]
        ),
        Err(PatternRefusal::BadStep(Slot::X))
    );
    assert_eq!(
        NumberingPattern::new(
            "{X}",
            [
                Some(counter(1, 1, 1_000_000, 1, CounterDisplay::Number)),
                None,
                None
            ]
        ),
        Err(PatternRefusal::OutOfRange(Slot::X))
    );
}

#[test]
fn braces_that_are_not_words_are_text_and_unused_counters_are_kept() {
    let kept = Some(counter(1, 1, 10, 1, CounterDisplay::Number));
    let pattern = NumberingPattern::new("{ } {1} {X", [None, None, kept]).unwrap();
    assert_eq!(pattern.pieces(), [Piece::Text("{ } {1} {X".to_owned())]);
    assert!(pattern.counter(Slot::Z).is_some());
    assert!(!pattern.names(Slot::Z));
}

#[test]
fn the_switch_repairs_what_item_10_refuses() {
    let named = KohaCounter {
        add: Some(1),
        every: Some(0),
        ceiling: None,
        reset_to: Some(1),
        ..KohaCounter::default()
    };
    let huge = KohaCounter {
        add: Some(1),
        every: Some(1),
        ceiling: Some(5_000_000),
        reset_to: Some(1),
        display: Some("season".to_owned()),
        ..KohaCounter::default()
    };
    let (pattern, repairs) =
        NumberingPattern::from_koha("Não. {X} {W} {Y}", [named, huge, KohaCounter::default()]);
    assert_eq!(pattern.formula(), "Não. {X} {W} {Y}");
    assert_eq!(
        repairs,
        [
            PatternRepair::KeptAsText("W".to_owned()),
            PatternRepair::FilledWithZero(Slot::X),
            PatternRepair::StepSetToOne(Slot::X),
            PatternRepair::Clamped(Slot::Y),
        ]
    );
    let x = pattern.counter(Slot::X).unwrap();
    assert_eq!((x.every, x.ceiling), (1, 0));
    assert_eq!(
        pattern.counter(Slot::Y).unwrap().display,
        CounterDisplay::Season
    );
    assert!(pattern.counter(Slot::Z).is_none());
    assert_eq!(
        pattern.render([2, 1, 0], date(2026, 1, 1), &English),
        "Não. 2 {W} Summer"
    );
}

proptest::proptest! {
    #[test]
    fn text_without_braces_renders_as_written(text in "[^{}]{1,200}") {
        proptest::prop_assume!(!text.trim().is_empty());
        let pattern = NumberingPattern::new(&text, [None, None, None]).unwrap();
        proptest::prop_assert_eq!(pattern.render([0, 0, 0], date(2026, 1, 1), &English), text);
    }
}

#[test]
fn the_factory_patterns_are_valid_and_number_as_koha() {
    for factory in FactoryPattern::ALL {
        let pattern = factory.pattern();
        assert_eq!(
            NumberingPattern::new(factory.formula(), factory.counters()),
            Ok(pattern.clone())
        );
        assert!(factory.same_counters(&pattern));
        assert_eq!(FactoryPattern::from_key(factory.key()), Some(factory));
    }
    let first = date(2026, 1, 1);
    let samples: Vec<String> = FactoryPattern::ALL
        .iter()
        .map(|factory| factory.pattern().sample(first, &English))
        .collect();
    assert_eq!(
        samples,
        [
            "No. 1",
            "Vol. 1, Number 1, Issue 1",
            "Vol. 1, No. 1",
            "Spring 1"
        ]
    );
}

fn monthly_volume() -> NumberingPattern {
    let volume = Counter {
        label: Some("Volume".to_owned()),
        add: 1,
        every: 3,
        ceiling: 99_999,
        reset_to: 12,
        display: CounterDisplay::Number,
    };
    let number = Counter {
        label: None,
        add: 1,
        every: 1,
        ceiling: 3,
        reset_to: 1,
        display: CounterDisplay::Number,
    };
    NumberingPattern::new("v. {X}, n. {Y}", [Some(volume), Some(number), None]).unwrap()
}

#[test]
fn the_counters_move_every_n_issues_and_reset_past_the_ceiling() {
    let pattern = monthly_volume();
    let days: Vec<_> = (1..=7).map(|day| date(2026, 1, day)).collect();
    assert_eq!(
        pattern.first_issues(&days, &English),
        [
            "v. 12, n. 1",
            "v. 12, n. 2",
            "v. 12, n. 3",
            "v. 13, n. 1",
            "v. 13, n. 2",
            "v. 13, n. 3",
            "v. 14, n. 1",
        ]
    );
}

#[test]
fn a_counter_the_formula_does_not_name_stays_still() {
    let pattern = monthly_volume();
    let unnamed = NumberingPattern::new("n. {Y}", pattern.counters().clone()).unwrap();
    assert_eq!(unnamed.next([12, 1, 0], [0, 0, 0]), ([12, 2, 0], [0, 0, 0]));
    assert_eq!(pattern.next([12, 3, 0], [2, 0, 0]), ([13, 1, 0], [0, 0, 0]));
    assert!(pattern.first_issues(&[], &English).is_empty());
}
