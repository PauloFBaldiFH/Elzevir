// SPDX-License-Identifier: GPL-3.0-or-later
//! How a subscription's numbers read in its language, carried by the commands that must
//! write a number staff did not type into the received and missing lists
//! (docs/specs/serials/receiving.md, items 13 and 15).
//!
//! Day, month and season names come from the interface's language packs, and a factory
//! pattern reads through its translated formula
//! (docs/specs/serials/frequencies-and-patterns.md, items 7 and 18); the writer has neither,
//! so the interface hands them over as plain text.

use serde::{Deserialize, Serialize};

use super::numbering::{CalendarNames, NumberingPattern};

/// Day, month and season names, full and short, as a language pack gives them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameTable {
    weekdays: [String; 7],
    weekdays_short: [String; 7],
    months: [String; 12],
    months_short: [String; 12],
    seasons: [String; 4],
    seasons_short: [String; 4],
}

impl NameTable {
    /// The names `names` gives.
    #[must_use]
    pub fn from_names(names: &dyn CalendarNames) -> Self {
        Self {
            weekdays: std::array::from_fn(|index| names.weekday(small(index), false)),
            weekdays_short: std::array::from_fn(|index| names.weekday(small(index), true)),
            months: std::array::from_fn(|index| names.month(small(index), false)),
            months_short: std::array::from_fn(|index| names.month(small(index), true)),
            seasons: std::array::from_fn(|index| names.season(small(index), false)),
            seasons_short: std::array::from_fn(|index| names.season(small(index), true)),
        }
    }
}

/// An array index below 12 as the trait's `u8`.
fn small(index: usize) -> u8 {
    u8::try_from(index).unwrap_or(u8::MAX)
}

/// The name at `index` of `full` or `short`, empty past the end.
fn pick(full: &[String], short: &[String], index: u8, abbreviated: bool) -> String {
    let list = if abbreviated { short } else { full };
    list.get(usize::from(index)).cloned().unwrap_or_default()
}

impl CalendarNames for NameTable {
    fn weekday(&self, index: u8, short: bool) -> String {
        pick(&self.weekdays, &self.weekdays_short, index % 7, short)
    }

    fn month(&self, index: u8, short: bool) -> String {
        pick(&self.months, &self.months_short, index % 12, short)
    }

    fn season(&self, index: u8, short: bool) -> String {
        pick(&self.seasons, &self.seasons_short, index % 4, short)
    }
}

/// How a subscription's numbers read: the names of its language and, for a factory
/// pattern, its formula in that language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbering {
    /// The day, month and season names.
    pub names: NameTable,
    /// A factory pattern's formula in the subscription's language; none for a pattern the
    /// library wrote, which reads as stored.
    pub factory_formula: Option<String>,
}

impl Numbering {
    /// `stored` as the subscription reads it: the translated formula with the stored
    /// counters, or `stored` itself when there is none or it does not parse.
    #[must_use]
    pub fn pattern(&self, stored: &NumberingPattern) -> NumberingPattern {
        self.factory_formula
            .as_deref()
            .and_then(|formula| NumberingPattern::new(formula, stored.counters().clone()).ok())
            .unwrap_or_else(|| stored.clone())
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::serial::numbering::FactoryPattern;

    struct Letters;

    impl CalendarNames for Letters {
        fn weekday(&self, index: u8, short: bool) -> String {
            format!("w{index}{}", if short { "s" } else { "" })
        }

        fn month(&self, index: u8, short: bool) -> String {
            format!("m{index}{}", if short { "s" } else { "" })
        }

        fn season(&self, index: u8, short: bool) -> String {
            format!("s{index}{}", if short { "s" } else { "" })
        }
    }

    #[test]
    fn a_table_keeps_every_name_it_was_given() {
        let table = NameTable::from_names(&Letters);
        for index in 0..7 {
            assert_eq!(table.weekday(index, false), Letters.weekday(index, false));
            assert_eq!(table.weekday(index, true), Letters.weekday(index, true));
        }
        for index in 0..12 {
            assert_eq!(table.month(index, false), Letters.month(index, false));
            assert_eq!(table.month(index, true), Letters.month(index, true));
        }
        for index in 0..4 {
            assert_eq!(table.season(index, false), Letters.season(index, false));
            assert_eq!(table.season(index, true), Letters.season(index, true));
        }
        assert_eq!(table.month(13, false), "m1");
    }

    #[test]
    fn a_factory_pattern_reads_through_its_translated_formula() {
        let factory = FactoryPattern::from_key("number").unwrap();
        let stored = NumberingPattern::new(factory.formula(), factory.counters()).unwrap();
        let on = date(2026, 3, 1);
        let names = NameTable::from_names(&Letters);
        let translated = Numbering {
            names: names.clone(),
            factory_formula: Some("Nº {X}".to_owned()),
        };
        assert_eq!(
            translated.pattern(&stored).render([7, 0, 0], on, &names),
            "Nº 7"
        );
        let own = Numbering {
            names: names.clone(),
            factory_formula: None,
        };
        assert_eq!(
            own.pattern(&stored).render([7, 0, 0], on, &names),
            stored.render([7, 0, 0], on, &names)
        );
        let broken = Numbering {
            names: names.clone(),
            factory_formula: Some("{nada}".to_owned()),
        };
        assert_eq!(broken.pattern(&stored), stored);
    }
}
