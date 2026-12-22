// SPDX-License-Identifier: GPL-3.0-or-later
//! The report model against the migrated schema (docs/specs/operations/reports.md, "Report
//! model"): what it names exists with the type it says, and no column of its tables is left
//! out of reports without a reason written here.

use std::collections::BTreeMap;

use elzevir_app::reports::model::{Entity, EntityId, FixedList, Kind, Link, Scope, Source};
use rusqlite::Connection;

/// Columns no report field offers, each with why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    ("items", "row_version", "edit control"),
    ("instances", "row_version", "edit control"),
    ("works", "row_version", "edit control"),
    ("works", "sort_key", "computed from the title for sorting"),
    ("works", "nonsort", "part of how the title is sorted"),
    ("instances", "nonsort", "part of how the title is sorted"),
    ("hubs", "nonsort", "part of how the title is sorted"),
    ("hubs", "title_key", "computed from the title for finding"),
    ("hubs", "row_version", "edit control"),
    ("hubs", "sort_key", "computed from the title for sorting"),
    ("agents", "row_version", "edit control"),
    ("agents", "name_parts", "what each part of the heading is"),
    (
        "agents",
        "identity",
        "tells apart equal headings when linking",
    ),
    ("subjects", "row_version", "edit control"),
    (
        "subjects",
        "subdivisions",
        "what each part of the heading is",
    ),
    ("subjects", "name_parts", "what each part of the heading is"),
    (
        "subjects",
        "identity",
        "tells apart equal headings when linking",
    ),
    ("branches", "row_version", "edit control"),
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
        let key = key(&stored);
        assert_eq!(key, sorted(entity.key), "{}", entity.name);
        if let Scope::GrantedBranch(column) = entity.scope {
            at(column);
        }
        for field in entity.fields {
            let name = format!("{}.{}", entity.name, field.name);
            if let Source::Year(source) = field.source {
                assert_eq!(at(source).stored, "TEXT", "{name}");
                assert!(field.optional, "{name}: not every date has a year");
                continue;
            }
            if let Source::MainClass(source) = field.source {
                assert_eq!(at(source).stored, "TEXT", "{name}");
                assert!(field.optional, "{name}: not every call number has a class");
                continue;
            }
            // `flaws` checks what these follow; nothing says the record has one.
            if matches!(
                field.source,
                Source::Entry(_) | Source::Content | Source::Carrier | Source::Note(_)
            ) {
                assert!(field.optional, "{name}");
                continue;
            }
            let Source::Column(source) = field.source else {
                // Computed, so it always has a value; `flaws` checks what it follows.
                assert!(!field.optional, "{name}");
                continue;
            };
            let column = at(source);
            let kept_as = match field.kind {
                Kind::Text | Kind::CallNumber | Kind::Date => "TEXT",
                Kind::Identifier
                | Kind::Number
                | Kind::Money
                | Kind::YesNo
                | Kind::Coded(_)
                | Kind::Fixed(_) => "INTEGER",
            };
            assert_eq!(column.stored, kept_as, "{name}");
            let identifies = key == [source];
            assert_eq!(field.kind == Kind::Identifier, identifies, "{name}");
            let can_be_missing = match field.kind {
                Kind::Coded(list) => {
                    let names = columns(&db, list.table);
                    assert!(names.contains_key(list.key), "{name}: {list:?}");
                    assert!(names.contains_key(list.label), "{name}: {list:?}");
                    if let Some((column, _)) = list.only {
                        assert!(names.contains_key(column), "{name}: {list:?}");
                    }
                    list.zero_is_missing || list.like.is_some()
                }
                Kind::Fixed(FixedList::IdentifierClass | FixedList::WorkRelationProperty) => true,
                _ => false,
            };
            assert_eq!(field.optional, !column.required || can_be_missing, "{name}");
        }
        for relation in entity.relations {
            let name = format!("{}.{}", entity.name, relation.name);
            let target = relation.target.entity();
            match relation.link {
                Link::Column(column) => {
                    assert_eq!(relation.optional, !at(column).required, "{name}");
                    assert!(references(&db, entity.table, column, target), "{name}");
                }
                Link::First(first) => {
                    // The two columns are the primary key, so one row comes first.
                    let joining = columns(&db, first.table);
                    let from = sorted(&[first.from, first.order]);
                    assert_eq!(self::key(&joining), from, "{name}");
                    assert!(joining.contains_key(first.flag), "{name}");
                    assert!(references(&db, first.table, first.from, entity), "{name}");
                    assert!(references(&db, first.table, first.to, target), "{name}");
                    assert!(relation.optional, "{name}: nothing says a row exists");
                }
            }
        }
        for many in entity.many {
            let table = many.target.entity().table;
            let name = format!("{}.{}", entity.name, many.name);
            assert!(references(&db, table, many.column, entity), "{name}");
        }
    }
}

fn sorted<'a>(names: &[&'a str]) -> Vec<&'a str> {
    let mut names = names.to_vec();
    names.sort_unstable();
    names
}

/// The columns of the primary key, by name.
fn key(columns: &BTreeMap<String, Column>) -> Vec<&str> {
    (columns.iter())
        .filter(|(_, column)| column.key)
        .map(|(name, _)| name.as_str())
        .collect()
}

/// Whether a foreign key leads from this column to the entity.
fn references(db: &Connection, table: &str, column: &str, target: &Entity) -> bool {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_list(?1)
         WHERE \"from\" = ?2 AND \"table\" = ?3 AND \"to\" = ?4)",
        [table, column, target.table, target.key[0]],
        |row| row.get(0),
    )
    .unwrap()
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
            let offered = (entity.fields.iter())
                .any(|field| matches!(field.source, Source::Column(source) if source == column))
                || entity
                    .relations
                    .iter()
                    .any(|relation| matches!(relation.link, Link::Column(link) if link == column));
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
