// SPDX-License-Identifier: GPL-3.0-or-later
//! What a field is in a statement: its value, when it has one, and what is shown.

use elzevir_domain::catalog::{IdentifierKind, WorkRelationKind};

use super::joins::{Builder, From, Reached};
use crate::reports::definition::Reach;
use crate::reports::model::{CodeList, FixedList, Kind, Pick, Rows, Source};

/// A field as expressions. An expression is NULL when the row is not there.
pub(super) struct FieldSql {
    /// What is compared: text, a day, or a number.
    pub(super) value: String,
    /// True when the row has a value.
    pub(super) present: String,
    /// What must hold for `value` to be one, when being NULL does not say it already.
    pub(super) guard: Option<String>,
    /// The name shown for a coded value.
    name: Option<String>,
}

impl FieldSql {
    fn plain(value: String) -> Self {
        Self {
            present: format!("{value} IS NOT NULL"),
            value,
            guard: None,
            name: None,
        }
    }

    /// A value that is one only when `guard` holds.
    fn guarded(value: String, guard: String) -> Self {
        Self {
            value,
            present: guard.clone(),
            guard: Some(guard),
            name: None,
        }
    }

    /// The cell of a column.
    pub(super) fn shown(&self) -> String {
        let shown = self.name.as_ref().unwrap_or(&self.value);
        if self.guard.is_some() {
            format!("CASE WHEN {} THEN {shown} END", self.present)
        } else {
            shown.clone()
        }
    }
}

impl Builder<'_> {
    pub(super) fn field(&mut self, from: &mut From, reach: &Reach) -> FieldSql {
        let row = self.follow(from, &reach.steps);
        let kind = reach.field.kind;
        let column = match reach.field.source {
            Source::Column(column) => format!("{}.{column}", row.alias),
            Source::Rows(rows) => {
                let value = self.rows(&row, rows, kind);
                // Counting for a row that is not there would answer zero.
                return if row.optional {
                    FieldSql::guarded(value, format!("{} IS NOT NULL", row.key()))
                } else {
                    FieldSql::plain(value)
                };
            }
            Source::First => {
                let earlier = self.alias();
                let [of, position] = [0, 1].map(|at| row.entity.key[at]);
                let alias = &row.alias;
                return FieldSql::plain(format!(
                    "(NOT EXISTS (SELECT 1 FROM {table} {earlier} WHERE {earlier}.{of} = \
                     {alias}.{of} AND {earlier}.{position} < {alias}.{position}))",
                    table = row.entity.table,
                ));
            }
        };
        match kind {
            Kind::Identifier | Kind::Number | Kind::Money => FieldSql::plain(column),
            Kind::YesNo => FieldSql::plain(format!("({column} <> 0)")),
            Kind::Text => {
                let filled = format!("{column} <> ''");
                FieldSql::guarded(column, filled)
            }
            // Shown as it is written, and compared only when it is a day of the calendar.
            Kind::Date => FieldSql {
                present: format!("{column} <> ''"),
                guard: Some(format!("date({column}) = {column}")),
                value: column,
                name: None,
            },
            Kind::Coded(list) => self.coded(column, list),
            Kind::Fixed(list) => match terms(list) {
                Some(known) => {
                    let known = format!("{column} IN ({known})");
                    FieldSql::guarded(column, known)
                }
                None => FieldSql::plain(column),
            },
        }
    }

    fn coded(&mut self, column: String, list: CodeList) -> FieldSql {
        let names = self.alias();
        let CodeList {
            table, key, label, ..
        } = list;
        let mut name =
            format!("SELECT {names}.{label} FROM {table} {names} WHERE {names}.{key} = {column}");
        match list.only {
            Some((which, Pick::Text(value))) => {
                name.push_str(&format!(" AND {names}.{which} = '{value}'"));
            }
            Some((which, Pick::Number(value))) => {
                name.push_str(&format!(" AND {names}.{which} = {value}"));
            }
            None => {}
        }
        if let Some(pattern) = list.like {
            name.push_str(&format!(" AND {names}.{label} GLOB '{pattern}'"));
            let named = format!("({name}) IS NOT NULL");
            return FieldSql {
                name: Some(format!("({name})")),
                ..FieldSql::guarded(column, named)
            };
        }
        // A number the library has not named yet is shown as itself, not as nothing.
        let name = Some(format!("coalesce(({name}), {column})"));
        if list.zero_is_missing {
            let set = format!("{column} <> 0");
            FieldSql {
                name,
                ..FieldSql::guarded(column, set)
            }
        } else {
            FieldSql {
                name,
                ..FieldSql::plain(column)
            }
        }
    }

    /// The rows of another entity that belong to this one: how many, or whether there is any.
    fn rows(&mut self, row: &Reached, rows: Rows, kind: Kind) -> String {
        let mut tables = String::new();
        let mut entity = row.entity;
        let mut last = row.key();
        let mut belongs = String::new();
        for name in rows.through {
            // The test of the model follows every declared count to its end.
            let Some(many) = entity.many(name) else { break };
            entity = many.target.entity();
            let alias = self.alias();
            let link = format!("{alias}.{} = {last}", many.column);
            if tables.is_empty() {
                tables = format!("{} {alias}", entity.table);
                belongs = link;
            } else {
                tables.push_str(&format!(" JOIN {} {alias} ON {link}", entity.table));
            }
            last = format!("{alias}.{}", entity.key[0]);
            if let (Some(only), true) = (rows.only, rows.through.last() == Some(name))
                && let Some(Source::Column(column)) = entity.field(only).map(|field| field.source)
            {
                belongs.push_str(&format!(" AND {alias}.{column} <> 0"));
            }
        }
        if kind == Kind::YesNo {
            format!("(EXISTS (SELECT 1 FROM {tables} WHERE {belongs}))")
        } else {
            format!("(SELECT count(*) FROM {tables} WHERE {belongs})")
        }
    }
}

/// The numbers of a list that have a term of BIBFRAME, for the lists that show it.
fn terms(list: FixedList) -> Option<String> {
    let known: fn(u8) -> bool = match list {
        FixedList::IdentifierClass => |code| IdentifierKind::from_code(code).is_some(),
        FixedList::WorkRelationProperty => |code| WorkRelationKind::from_code(code).is_some(),
        FixedList::AgentKind
        | FixedList::SubjectKind
        | FixedList::IdentifierKind
        | FixedList::WorkRelationKind => return None,
    };
    let codes = (0..=u8::MAX).filter(|&code| known(code));
    Some(
        codes
            .map(|code| code.to_string())
            .collect::<Vec<_>>()
            .join(", "),
    )
}
