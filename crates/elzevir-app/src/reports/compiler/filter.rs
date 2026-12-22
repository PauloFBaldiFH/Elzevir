// SPDX-License-Identifier: GPL-3.0-or-later
//! A filter as a condition that is true exactly for the rows that pass.
//!
//! A comparison with NULL is unknown, which `AND`, `OR`, and `WHERE` treat as not passing.
//! Only a denial has to tell them apart, so it is written `IS NOT TRUE`; everything else
//! keeps the plain comparison an index can answer.

use super::field::FieldSql;
use super::joins::{Builder, From};
use super::{Bound, Given};
use crate::reports::definition::{Condition, Filter, Operand, Reach, ReachMany, Related, Test};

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
            Filter::Some(Related { of, filter }) => {
                let row = self.follow(from, &of.steps);
                let mut list = self.from(of.many.target);
                let belongs = format!("{}.{} = {}", list.alias(), of.many.column, row.key());
                let filter = filter.as_ref().map(|filter| self.filter(&mut list, filter));
                let conditions: Vec<_> = std::iter::once(belongs)
                    .chain(list.within())
                    .chain(filter)
                    .collect();
                format!(
                    "(EXISTS (SELECT 1 FROM {} WHERE {}))",
                    list.sql(),
                    conditions.join(" AND ")
                )
            }
        }
    }

    fn group(&mut self, from: &mut From, parts: &[Filter<Reach, ReachMany>], with: &str) -> String {
        let parts: Vec<_> = parts.iter().map(|part| self.filter(from, part)).collect();
        format!("({})", parts.join(with))
    }

    fn test(&mut self, field: &FieldSql, test: &Test) -> String {
        let value = &field.value;
        let compared = match test {
            Test::Equal(operand) => format!("{value} = {}", self.operand(operand)),
            Test::NotEqual(operand) => format!("{value} <> {}", self.operand(operand)),
            Test::Less(operand) => format!("{value} < {}", self.operand(operand)),
            Test::AtMost(operand) => format!("{value} <= {}", self.operand(operand)),
            Test::More(operand) => format!("{value} > {}", self.operand(operand)),
            Test::AtLeast(operand) => format!("{value} >= {}", self.operand(operand)),
            Test::OneOf(operands) => {
                let values = operands.iter().map(|operand| self.value(operand)).collect();
                self.one_of(value, values)
            }
            Test::OneOfAnswers(name) => {
                let values = self.answers(name).iter().map(Given::bound).collect();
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

    fn operand(&mut self, operand: &Operand) -> String {
        let value = self.value(operand);
        self.bind(value)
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
