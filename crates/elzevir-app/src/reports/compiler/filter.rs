// SPDX-License-Identifier: GPL-3.0-or-later
//! A filter as a condition that is true exactly for the rows that pass.
//!
//! A comparison with NULL is unknown, which `AND`, `OR`, and `WHERE` treat as not passing.
//! Only a denial has to tell them apart, so it is written `IS NOT TRUE`; everything else
//! keeps the plain comparison an index can answer.

use jiff::ToSpan;
use jiff::civil::Date;

use super::field::FieldSql;
use super::joins::{Builder, From};
use super::text::place;
use super::{Bound, Given};
use crate::reports::definition::{
    Condition, Filter, Keep, Measurement, Operand, Reach, ReachMany, Related, Test,
};
use crate::reports::model::Kind;
use crate::reports::search_text;

impl Builder<'_> {
    pub(super) fn filter(&mut self, from: &mut From, filter: &Filter<Reach, ReachMany>) -> String {
        match filter {
            Filter::All(parts) => self.group(from, parts, " AND "),
            Filter::Any(parts) => self.group(from, parts, " OR "),
            Filter::Not(part) => format!("({} IS NOT TRUE)", self.filter(from, part)),
            Filter::Where(Condition { field, is }) => {
                let field = self.field(from, field);
                self.test(&field, is)
            }
            Filter::Measured(measured) => {
                let value = self.of_list(from, &measured.list, &measured.measure);
                let measure = measure(&measured.measure, value);
                self.test(&measure, &measured.is)
            }
            Filter::Some(list) => {
                let row = self.follow(from, &list.of.steps);
                let mut rows = self.list(list.of.many, &row);
                let some = format!("(EXISTS (SELECT 1 {}))", self.belonging(&mut rows, list));
                self.lose(&rows);
                some
            }
        }
    }

    /// A filter of the lines of a summary, once their rows are together.
    pub(super) fn kept(&mut self, from: &mut From, keep: &Keep<Reach>) -> String {
        let mut group = |parts: &[Keep<Reach>], with: &str| {
            let parts: Vec<_> = parts.iter().map(|part| self.kept(from, part)).collect();
            format!("({})", parts.join(with))
        };
        match keep {
            Filter::All(parts) => group(parts, " AND "),
            Filter::Any(parts) => group(parts, " OR "),
            Filter::Not(part) => format!("({} IS NOT TRUE)", self.kept(from, part)),
            Filter::Where(Condition { field, is }) => {
                let value = self.measured(from, field);
                self.test(&measure(field, value), is)
            }
            Filter::Some(list) => match list.of {},
            Filter::Measured(measured) => match measured.list.of {},
        }
    }

    /// The rows of a list ([`Builder::list`]) that pass its filter. It comes last, once what
    /// is read of them has joined what it needs.
    pub(super) fn belonging(
        &mut self,
        rows: &mut From,
        list: &Related<Reach, ReachMany>,
    ) -> String {
        let filter = (list.filter.as_ref()).map(|filter| self.filter(rows, filter));
        let conditions: Vec<_> = rows.within().into_iter().chain(filter).collect();
        let passing = if conditions.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", conditions.join(" AND "))
        };
        format!("FROM {}{passing}", rows.sql())
    }

    fn group(&mut self, from: &mut From, parts: &[Filter<Reach, ReachMany>], with: &str) -> String {
        let parts: Vec<_> = parts.iter().map(|part| self.filter(from, part)).collect();
        format!("({})", parts.join(with))
    }

    fn test(&mut self, field: &FieldSql, test: &Test) -> String {
        let value = field.beside.as_ref().unwrap_or(&field.value);
        let compared = match test {
            Test::Equal(operand) => format!("{value} = {}", self.operand(field, operand)),
            Test::NotEqual(operand) => format!("{value} <> {}", self.operand(field, operand)),
            Test::Less(operand) => self.beside(field, "<", operand),
            Test::AtMost(operand) => self.beside(field, "<=", operand),
            Test::More(operand) => self.beside(field, ">", operand),
            Test::AtLeast(operand) => self.beside(field, ">=", operand),
            Test::StartsWith(operand) => format!("{} = 1", self.found(value, operand)),
            Test::Contains(operand) => format!("{} > 0", self.found(value, operand)),
            Test::OneOf(operands) => {
                let values = operands
                    .iter()
                    .map(|operand| self.comparable(field, operand))
                    .collect();
                self.one_of(value, values)
            }
            Test::OneOfAnswers(name) => {
                let values = self
                    .answers(name)
                    .iter()
                    .map(|answer| within(field, answer.bound()))
                    .collect();
                self.one_of(value, values)
            }
            Test::Yes => value.clone(),
            Test::No => format!("NOT {value}"),
            Test::Present => return format!("({})", field.present),
            Test::Missing => return format!("(({}) IS NOT TRUE)", field.present),
        };
        match &field.guard {
            Some(guard) => format!("({compared} AND {guard})"),
            None => format!("({compared})"),
        }
    }

    /// A comparison by order. A text is compared by its key, as rows are sorted.
    fn beside(&mut self, field: &FieldSql, sign: &str, operand: &Operand) -> String {
        match (field.text, self.comparable(field, operand)) {
            (Some(order), Bound::Text(text)) => {
                let key = self.bind(Bound::Text(order.key(&text)));
                format!("{} {sign} {key}", order.of(&field.value))
            }
            (_, given) => {
                let value = field.beside.as_ref().unwrap_or(&field.value);
                format!("{value} {sign} {}", self.bind(given))
            }
        }
    }

    /// Where the text looked for is in the text of the field.
    fn found(&mut self, value: &str, operand: &Operand) -> String {
        let text = match self.value(operand) {
            Bound::Text(text) => Bound::Text(search_text(&text)),
            number @ Bound::Integer(_) => number,
        };
        place(&self.bind(text), value)
    }

    fn operand(&mut self, field: &FieldSql, operand: &Operand) -> String {
        let value = self.comparable(field, operand);
        self.bind(value)
    }

    fn comparable(&self, field: &FieldSql, operand: &Operand) -> Bound {
        within(field, self.value(operand))
    }

    fn value(&self, operand: &Operand) -> Bound {
        match operand {
            // `fit` made sure there is one.
            Operand::Question(name) => self
                .answers(name)
                .first()
                .map_or(Bound::Text(String::new()), Given::bound),
            Operand::Text(text) => Bound::Text(text.clone()),
            Operand::Number(number) => Bound::Integer(*number),
            Operand::Day(day) => Bound::Text(day.to_string()),
            Operand::Amount(amount) => Bound::Integer(amount.0),
            Operand::Today(days) => day(self.today.saturating_add(days.days())),
            Operand::Month(months) => {
                day(self.today.first_of_month().saturating_add(months.months()))
            }
            Operand::Year(years) => day(self.today.first_of_year().saturating_add(years.years())),
        }
    }

    /// One parameter whatever the number of values, so a pasted list neither changes the
    /// statement nor meets the limit on parameters.
    fn one_of(&mut self, value: &str, values: Vec<Bound>) -> String {
        let list: serde_json::Value = values
            .into_iter()
            .map(|value| match value {
                Bound::Integer(number) => serde_json::Value::from(number),
                Bound::Text(text) => serde_json::Value::from(text),
            })
            .collect();
        let list = self.bind(Bound::Text(list.to_string()));
        format!("{value} IN (SELECT value FROM json_each({list}))")
    }
}

/// What a measure comes to, as it is compared.
fn measure(of: &Measurement<Reach>, value: String) -> FieldSql {
    let counts = matches!(of, Measurement::Count(_) | Measurement::Distinct(_));
    if of.field().field.kind == Kind::Price && !counts {
        FieldSql::price(value)
    } else {
        FieldSql::plain(value)
    }
}

/// A day compared with a month or a week stands for the one it is in.
fn within(field: &FieldSql, value: Bound) -> Bound {
    match (field.part, &value) {
        (Some(part), Bound::Text(text)) => text
            .parse()
            .map_or(value, |given: Date| day(part.start(given))),
        _ => value,
    }
}

fn day(day: Date) -> Bound {
    Bound::Text(day.to_string())
}
