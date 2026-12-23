// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading what was answered to the questions of a report
//! (docs/specs/operations/reports.md, "Report questions").

use elzevir_domain::acquisitions::amount::{DecimalMark, MAX_AMOUNT, parse_scaled};
use elzevir_domain::catalog::Money;
use jiff::civil::Date;

use super::compiler::Given;
use super::definition::{Answer, Asked};

/// Values of one list at most.
pub const MAX_VALUES: usize = 10_000;

/// Why an answer is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Mistake {
    /// Nothing was answered.
    #[error("no answer")]
    Missing,
    /// It is not of the type the question takes.
    #[error("not a {expected:?}{}", at(*line))]
    NotOne {
        /// The type it takes.
        expected: Answer,
        /// The first wrong line of a list, from 1.
        line: Option<usize>,
    },
    /// It is not in the list offered, or no longer.
    #[error("not in the list")]
    NotOffered,
    /// More than one, where one is asked.
    #[error("more than one answer")]
    Several,
    /// A list over [`MAX_VALUES`].
    #[error("{given} values, over the limit of {MAX_VALUES}")]
    TooMany {
        /// How many there are.
        given: usize,
    },
}

fn at(line: Option<usize>) -> String {
    line.map_or_else(String::new, |line| format!(" on line {line}"))
}

/// The values of one answer, from the fields of a form that have the name of the question.
/// A list that is typed is one field with a value on each line. `offered` has the numbers to
/// pick from, for a question with a list to choose from.
///
/// # Errors
/// Returns the first mistake.
pub fn read(
    asked: Asked,
    typed: &[&str],
    offered: Option<&[i64]>,
    mark: DecimalMark,
) -> Result<Vec<Given>, Mistake> {
    let written: Vec<_> = typed
        .iter()
        .flat_map(|field| field.lines())
        .enumerate()
        .map(|(line, value)| (line + 1, value.trim()))
        .filter(|(_, value)| !value.is_empty())
        .collect();
    match written.len() {
        0 => return Err(Mistake::Missing),
        1 => {}
        _ if !asked.several => return Err(Mistake::Several),
        given if given > MAX_VALUES => return Err(Mistake::TooMany { given }),
        _ => {}
    }
    let is_list = asked.several && offered.is_none();
    written
        .into_iter()
        .map(|(line, value)| {
            let given = value_of(asked.answer, value, mark).ok_or(Mistake::NotOne {
                expected: asked.answer,
                line: is_list.then_some(line),
            })?;
            match (&given, offered) {
                (Given::Number(number), Some(offered)) if !offered.contains(number) => {
                    Err(Mistake::NotOffered)
                }
                _ => Ok(given),
            }
        })
        .collect()
}

fn value_of(answer: Answer, value: &str, mark: DecimalMark) -> Option<Given> {
    match answer {
        Answer::Text => Some(Given::Text(value.to_owned())),
        Answer::Number => value.parse().ok().map(Given::Number),
        // The parser of the calendar also takes other ways to write a day.
        Answer::Day => (value.parse::<Date>().ok())
            .filter(|day| day.to_string() == value)
            .map(Given::Day),
        Answer::Amount => parse_scaled(value, 2, mark, MAX_AMOUNT)
            .ok()
            .map(|cents| Given::Amount(Money(cents))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reports::model::EntityId;

    fn asked(field: &str, several: bool) -> Asked {
        Asked {
            answer: field_of(field).kind.answer(),
            several,
            field: field_of(field),
            through: None,
            part: None,
            measure: None,
            choice: None,
        }
    }

    fn field_of(name: &str) -> &'static crate::reports::model::Field {
        EntityId::Item.entity().field(name).unwrap()
    }

    fn read_one(field: &str, typed: &str) -> Result<Given, Mistake> {
        read(asked(field, false), &[typed], None, DecimalMark::Comma)
            .map(|mut given| given.remove(0))
    }

    #[test]
    fn one_answer_is_read_as_the_type_of_its_field() {
        assert_eq!(
            read_one("barcode", " It's ; --1 "),
            Ok(Given::Text("It's ; --1".into()))
        );
        assert_eq!(read_one("id", "42"), Ok(Given::Number(42)));
        assert_eq!(
            read_one("last_seen", "2026-02-28"),
            Ok(Given::Day(jiff::civil::date(2026, 2, 28)))
        );
        assert_eq!(
            read_one("price", "1.234,5"),
            Ok(Given::Amount(Money(123_450)))
        );
    }

    #[test]
    fn another_type_is_refused() {
        for (field, typed) in [
            ("id", "4.2"),
            ("id", "0x2"),
            ("id", "9223372036854775808"),
            ("last_seen", "2026-02-29"),
            ("last_seen", "28/02/2026"),
            ("last_seen", "2026-02-28T10:00"),
            ("price", "-1"),
            ("price", "1.5"),
            ("price", "1,234"),
        ] {
            let expected = field_of(field).kind.answer();
            let mistake = Mistake::NotOne {
                expected,
                line: None,
            };
            assert_eq!(read_one(field, typed), Err(mistake), "{typed}");
        }
        assert_eq!(read_one("barcode", " \t"), Err(Mistake::Missing));
        assert_eq!(read_one("barcode", "a\nb"), Err(Mistake::Several));
        assert_eq!(
            read(asked("barcode", false), &[], None, DecimalMark::Point),
            Err(Mistake::Missing)
        );
    }

    #[test]
    fn a_pasted_list_has_a_value_on_each_line() {
        let list = |typed: &str| read(asked("id", true), &[typed], None, DecimalMark::Point);
        assert_eq!(
            list("1\r\n\r\n 2 \n1\n"),
            Ok([1, 2, 1].map(Given::Number).to_vec())
        );
        // The line is counted as the person sees it, blank ones included.
        assert_eq!(
            list("1\n\nx\ny"),
            Err(Mistake::NotOne {
                expected: Answer::Number,
                line: Some(3)
            })
        );
        assert_eq!(list("\n \n"), Err(Mistake::Missing));
        let most = "7\n".repeat(MAX_VALUES);
        assert_eq!(list(&most).map(|values| values.len()), Ok(MAX_VALUES));
        assert_eq!(
            list(&format!("{most}7")),
            Err(Mistake::TooMany {
                given: MAX_VALUES + 1
            })
        );
    }

    #[test]
    fn a_choice_is_one_of_those_offered() {
        let pick = |several, typed: &[&str]| {
            let asked = asked("location", several);
            read(asked, typed, Some(&[3, 5]), DecimalMark::Point)
        };
        assert_eq!(pick(false, &["5"]), Ok(vec![Given::Number(5)]));
        assert_eq!(
            pick(true, &["3", "5"]),
            Ok([3, 5].map(Given::Number).to_vec())
        );
        assert_eq!(pick(false, &["3", "5"]), Err(Mistake::Several));
        assert_eq!(pick(true, &["3", "4"]), Err(Mistake::NotOffered));
        assert_eq!(
            pick(true, &["3", "all"]),
            Err(Mistake::NotOne {
                expected: Answer::Number,
                line: None
            })
        );
    }
}
