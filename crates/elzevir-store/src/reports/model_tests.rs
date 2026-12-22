// SPDX-License-Identifier: GPL-3.0-or-later
//! The report model against the migrated schema (docs/specs/operations/reports.md, "Report
//! model"): what it names exists with the type it says, and no column of its tables is left
//! out of reports without a reason written here.

use std::collections::BTreeMap;

use elzevir_app::reports::model::{EntityId, Kind, Scope};
use rusqlite::Connection;

/// Columns no report field offers, each with why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    ("items", "row_version", "edit control"),
    ("instances", "row_version", "edit control"),
    ("works", "row_version", "edit control"),
    ("works", "sort_key", "computed from the title for sorting"),
    ("items", "home_branch", "a relation, with the branch entity"),
    (
        "items",
        "holding_branch",
        "a relation, with the branch entity",
    ),
    ("works", "hub_id", "a relation, with the Hub entity"),
];

#[derive(Debug)]
struct Column {
    stored: String,
    required: bool,
    key: bool,
}

fn columns(db: &Connection, table: &str) -> BTreeMap<String, Column> {
    let mut statement = db
        .prepare("SELECT name, type, \"notnull\", pk FROM pragma_table_info(?1)")
        .unwrap();
    statement
        .query_map([table], |row| {
            let key = row.get::<_, i64>(3)? != 0;
            Ok((
                row.get(0)?,
                Column {
                    stored: row.get(1)?,
                    required: row.get::<_, bool>(2)? || key,
                    key,
                },
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn the_model_names_the_schema_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("model.db")).unwrap();
    for id in EntityId::ALL {
        let entity = id.entity();
        let stored = columns(&db, entity.table);
        let at = |column: &str| {
            stored
                .get(column)
                .unwrap_or_else(|| panic!("{} has no column {column}", entity.table))
        };
        assert!(at(entity.key).key, "{} is not the key", entity.key);
        if let Scope::GrantedBranch(column) = entity.scope {
            at(column);
        }
        for field in entity.fields {
            let name = format!("{}.{}", entity.name, field.name);
            let column = at(field.column);
            let kept_as = match field.kind {
                Kind::Text | Kind::Date => "TEXT",
                Kind::Identifier | Kind::Money | Kind::YesNo | Kind::Coded(_) => "INTEGER",
            };
            assert_eq!(column.stored, kept_as, "{name}");
            assert_eq!(field.kind == Kind::Identifier, column.key, "{name}");
            let zero_is_missing = match field.kind {
                Kind::Coded(list) => {
                    let names = columns(&db, list.table);
                    assert!(names.contains_key(list.key), "{name}: {list:?}");
                    assert!(names.contains_key(list.label), "{name}: {list:?}");
                    if let Some((column, _)) = list.only {
                        assert!(names.contains_key(column), "{name}: {list:?}");
                    }
                    list.zero_is_missing
                }
                _ => false,
            };
            assert_eq!(
                field.optional,
                !column.required || zero_is_missing,
                "{name}"
            );
        }
        for relation in entity.relations {
            let name = format!("{}.{}", entity.name, relation.name);
            let target = relation.target.entity();
            assert_eq!(relation.optional, !at(relation.column).required, "{name}");
            let declared: bool = db
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_list(?1)
                     WHERE \"from\" = ?2 AND \"table\" = ?3 AND \"to\" = ?4)",
                    [entity.table, relation.column, target.table, target.key],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(declared, "{name} follows no foreign key");
        }
    }
}

#[test]
fn a_column_a_report_cannot_read_has_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("model.db")).unwrap();
    let mut unexplained = Vec::new();
    let mut explained = 0;
    for id in EntityId::ALL {
        let entity = id.entity();
        for column in columns(&db, entity.table).into_keys() {
            let offered = entity.fields.iter().any(|field| field.column == column)
                || entity.relations.iter().any(|link| link.column == column);
            let left_out = LEFT_OUT
                .iter()
                .any(|(table, name, _)| *table == entity.table && *name == column);
            explained += usize::from(left_out && !offered);
            if offered == left_out {
                unexplained.push(format!("{}.{column}", entity.table));
            }
        }
    }
    assert_eq!(
        unexplained,
        Vec::<String>::new(),
        "declare the column in the report model or give the reason in LEFT_OUT, never both"
    );
    assert_eq!(
        explained,
        LEFT_OUT.len(),
        "LEFT_OUT names an unknown column"
    );
}
