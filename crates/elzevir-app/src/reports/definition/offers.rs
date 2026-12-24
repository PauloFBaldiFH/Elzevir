// SPDX-License-Identifier: GPL-3.0-or-later
//! What an editor offers for a field, by the names a definition writes
//! (docs/specs/operations/reports.md, "Blocks of a report", item 4).
//!
//! It lives beside the check so that the two agree: a test below tries every name on every
//! field of the model.

use crate::reports::model::Kind;

/// Tests of a value that has an order and no name.
const ORDERED: &[&str] = &[
    "equal",
    "not_equal",
    "less",
    "at_most",
    "more",
    "at_least",
    "one_of",
    "one_of_answers",
];
/// Tests of a text.
const WORDED: &[&str] = &[
    "contains",
    "starts_with",
    "equal",
    "not_equal",
    "less",
    "at_most",
    "more",
    "at_least",
    "one_of",
    "one_of_answers",
];
/// Tests of a value picked by its name, whose number says nothing by its size.
const NAMED: &[&str] = &["equal", "not_equal", "one_of", "one_of_answers"];

impl Kind {
    /// The tests offered for a field of this type, the most used first. "Missing" and
    /// "present" depend on the way to the field too ([`super::Reach::optional`]).
    #[must_use]
    pub const fn tests(self) -> &'static [&'static str] {
        match self {
            Self::Text | Self::CallNumber => WORDED,
            Self::Number | Self::Date | Self::Moment | Self::Money | Self::Price => ORDERED,
            Self::Identifier | Self::Coded(_) | Self::Fixed(_) => NAMED,
            Self::YesNo => &["yes", "no", "equal"],
        }
    }

    /// The measurements of a field of this type.
    #[must_use]
    pub const fn measures(self) -> &'static [&'static str] {
        match self {
            Self::Number | Self::Money | Self::Price => {
                &["count", "distinct", "sum", "average", "least", "greatest"]
            }
            Self::Date | Self::Moment => &["count", "distinct", "least", "greatest"],
            Self::Text
            | Self::CallNumber
            | Self::Identifier
            | Self::Coded(_)
            | Self::Fixed(_)
            | Self::YesNo => &["count", "distinct"],
        }
    }

    /// Whether the values of a list are joined in one text. The others are written by the page,
    /// in the words and signs of its language.
    #[must_use]
    pub const fn joins(self) -> bool {
        match self {
            Self::Text | Self::CallNumber | Self::Coded(_) | Self::Number | Self::Identifier => {
                true
            }
            Self::Date
            | Self::Moment
            | Self::Money
            | Self::Price
            | Self::YesNo
            | Self::Fixed(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::reports::definition::{Answer, Definition};
    use crate::reports::model::{EntityId, Field};

    fn passes(body: &Value) -> bool {
        Definition::read(&body.to_string()).is_ok()
    }

    fn fields() -> impl Iterator<Item = (EntityId, &'static Field)> {
        (EntityId::ALL.into_iter()).flat_map(|id| id.entity().fields.iter().map(move |f| (id, f)))
    }

    #[test]
    fn every_test_offered_is_one_the_check_accepts() {
        for (entity, field) in fields() {
            let answer = field.kind.answer();
            let value = match answer {
                Answer::Text => json!({"text": "a"}),
                Answer::Number => json!({"number": 1}),
                Answer::Day => json!({"day": "2026-12-22"}),
                Answer::Amount => json!({"amount": 100}),
            };
            let accepted = |test: &str| {
                let is = match test {
                    "missing" | "present" | "yes" | "no" => json!(test),
                    "one_of" => json!({ "one_of": [value] }),
                    "one_of_answers" => json!({"one_of_answers": "q"}),
                    _ => json!({ test: value }),
                };
                let questions = if test == "one_of_answers" {
                    json!([{"name": "q"}])
                } else {
                    json!([])
                };
                passes(&json!({
                    "version": 2,
                    "entity": entity,
                    "questions": questions,
                    "show": {"rows": {"columns": [{"field": field.name}]}},
                    "filter": {"where": {"field": field.name, "is": is}}
                }))
            };
            let offered = field.kind.tests();
            for test in offered {
                assert!(accepted(test), "{entity:?} {} {test}", field.name);
            }
            // What is accepted and not offered: the order of numbers that stand for names, and
            // for a yes or no, whatever "yes" and "no" already say.
            let left: Vec<_> = (WORDED.iter().chain(&["yes", "no"]))
                .filter(|test| !offered.contains(test) && accepted(test))
                .copied()
                .collect();
            let expected: &[&str] = match field.kind {
                Kind::Identifier | Kind::Coded(_) | Kind::Fixed(_) => {
                    &["less", "at_most", "more", "at_least"]
                }
                Kind::YesNo => &[
                    "not_equal",
                    "less",
                    "at_most",
                    "more",
                    "at_least",
                    "one_of",
                    "one_of_answers",
                ],
                _ => &[],
            };
            assert_eq!(left, expected, "{entity:?} {}", field.name);
            assert_eq!(accepted("missing"), field.optional, "{}", field.name);
        }
    }

    #[test]
    fn the_measures_offered_are_those_the_check_accepts() {
        for (entity, field) in fields() {
            for measure in ["count", "distinct", "sum", "average", "least", "greatest"] {
                let accepted = passes(&json!({
                    "version": 2,
                    "entity": entity,
                    "show": {"summary": {"measures": [{"of": {measure: field.name}}]}}
                }));
                let offered = field.kind.measures().contains(&measure);
                assert_eq!(accepted, offered, "{entity:?} {} {measure}", field.name);
            }
        }
    }
}
