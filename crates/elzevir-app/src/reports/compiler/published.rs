// SPDX-License-Identifier: GPL-3.0-or-later
//! The entities of the report model as the relations a statement written in SQL reads
//! (docs/specs/operations/reports.md, "Relations for SQL"; ADR 0035).
//!
//! The rows and the values are those of a block report, made by the same parts of the
//! compiler, so what an account may see is decided once.

use elzevir_domain::acquisitions::totals::FundValues;
use jiff::civil::Date;

use super::field::FieldSql;
use super::joins::Builder;
use super::{Access, CompileError, DECLARED, Rules, Statement};
use crate::reports::model::{Entity, EntityId, Exposure, FixedList, Kind, Link, Relation};
use crate::staff::Permission;

/// How a column keeps its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// Whole numbers.
    Integer,
    /// Texts, days, and names.
    Text,
}

/// An entity as an account can name it in SQL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    /// The entity, whose name is that of the relation.
    pub entity: EntityId,
    /// Its columns, in the order `*` gives them.
    pub columns: Vec<&'static str>,
}

/// Without the permission that sees patrons, a patron keeps what is not personal. An entity
/// that asks for any other permission is closed as in a block report.
const PUBLISHED: Rules = Rules {
    needs: |entity| match entity.needs {
        &[needed] if only_guards_people(entity, needed) => &[],
        needs => needs,
    },
    ..DECLARED
};

fn only_guards_people(entity: &Entity, needed: Permission) -> bool {
    (entity.fields.iter()).any(|field| field.exposure == Exposure::Personal(needed))
}

/// Every column of the relation of an entity, whoever reads it: its fields, then the row each
/// of its relations leads to.
pub fn columns(entity: EntityId) -> impl Iterator<Item = &'static str> {
    let entity = entity.entity();
    let fields = entity.fields.iter().map(|field| field.name);
    fields.chain(entity.relations.iter().map(|relation| relation.name))
}

/// The columns that identify a row of the relation. An entry of a list has the row it belongs
/// to, under the name of the relation that leads there, and its position. A movement has none:
/// what tells it apart is the number of a row of the library, which says nothing to a reader.
#[must_use]
pub fn key(entity: EntityId) -> Vec<&'static str> {
    let entity = entity.entity();
    let columns: Option<_> = (entity.key.iter())
        .map(|column| {
            (entity.relations.iter())
                .find(|relation| relation.link == Link::Column(column))
                .map(|relation| relation.name)
                .or_else(|| entity.field(column).map(|field| field.name))
        })
        .collect();
    columns.unwrap_or_default()
}

/// How this column of the relation keeps its values.
#[must_use]
pub fn storage(entity: EntityId, column: &str) -> Storage {
    match entity.entity().field(column).map(|field| field.kind) {
        Some(Kind::Text | Kind::CallNumber | Kind::Date | Kind::Moment | Kind::Coded(_)) => {
            Storage::Text
        }
        Some(Kind::Fixed(list)) if list.has_terms() => Storage::Text,
        _ => Storage::Integer,
    }
}

/// The relations this account can read, each with the columns it may see.
#[must_use]
pub fn published(access: Access<'_>) -> Vec<Published> {
    // What the account may read is the same on any day and however its funds are summed.
    let readable = |entity, columns: &[_]| {
        rows(
            entity,
            columns,
            &[],
            Date::MIN,
            FundValues::default(),
            access,
        )
        .is_ok()
    };
    (EntityId::ALL.into_iter())
        .filter(|&entity| readable(entity, &key(entity)))
        .map(|entity| Published {
            entity,
            columns: columns(entity)
                .filter(|column| readable(entity, &[column]))
                .collect(),
        })
        .collect()
}

/// Reads these columns of an entity, in no order, and of its rows those a block report could
/// show to the account. `read` is every relation the statement reads, with its columns: what
/// is part of a row, as the patron is of a loan, is there when the statement can reach it.
/// `today` is the day of the library, which tells what is overdue, and `funds` how the
/// library sums its funds.
///
/// # Errors
/// Returns the field or the entity that is not for this account.
pub fn rows(
    entity: EntityId,
    columns: &[&'static str],
    read: &[(EntityId, Vec<&'static str>)],
    today: Date,
    funds: FundValues,
    access: Access<'_>,
) -> Result<Statement, CompileError> {
    let mut builder = Builder::bare(access, PUBLISHED, today, funds);
    let mut from = builder.from(entity);
    let of = entity.entity();
    let cells: Vec<_> = (columns.iter())
        .filter_map(|&column| {
            if let Some(relation) = of.relation(column) {
                return Some(builder.follow(&mut from, &[relation]).key());
            }
            let field = of.field(column)?;
            let value = builder.plain_field(&mut from, field);
            Some(cell(&value, field.kind))
        })
        .collect();
    let within = from.within().map(|within| {
        let led = led_to(&mut builder, entity, read);
        let key = from.key().collect::<Vec<_>>().join(", ");
        let reached = (led.iter()).map(|rows| format!(" OR {key} IN ({rows})"));
        format!("\nWHERE {within}{}", reached.collect::<String>())
    });
    let sql = format!(
        "SELECT {}\nFROM {}{}",
        cells.join(", "),
        from.sql(),
        within.unwrap_or_default()
    );
    builder.finish(&sql)
}

/// The keys of the rows of this entity that are part of rows of another the statement reads.
fn led_to(
    builder: &mut Builder<'_>,
    entity: EntityId,
    read: &[(EntityId, Vec<&'static str>)],
) -> Vec<String> {
    let mut keys = Vec::new();
    for (start, columns) in read {
        let leads = |relation: &&Relation| {
            relation.whole && relation.target == entity && columns.contains(&relation.name)
        };
        for relation in start.entity().relations.iter().filter(leads) {
            let mut from = builder.from(*start);
            let key = builder.follow(&mut from, &[relation]).key();
            let within =
                (from.within()).map_or_else(String::new, |within| format!(" WHERE {within}"));
            keys.push(format!("SELECT {key} FROM {}{within}", from.sql()));
        }
    }
    keys
}

/// The value of a column. The number of a fixed list means nothing to who writes SQL, so its
/// term stands for it.
fn cell(value: &FieldSql, kind: Kind) -> String {
    let Kind::Fixed(list) = kind else {
        return value.shown();
    };
    let terms: Vec<_> = (0..=u8::MAX)
        .filter_map(|code| Some(format!("WHEN {code} THEN '{}'", list.term(code)?)))
        .collect();
    if terms.is_empty() {
        value.held()
    } else {
        format!("CASE {} {} END", value.held(), terms.join(" "))
    }
}

impl FixedList {
    /// Whether its values are published by a term.
    fn has_terms(self) -> bool {
        (0..=u8::MAX).any(|code| self.term(code).is_some())
    }
}
