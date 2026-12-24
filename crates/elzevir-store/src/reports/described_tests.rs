// SPDX-License-Identifier: GPL-3.0-or-later
//! What a report says a record is, and the notes and identifiers it shows, against what the
//! rest of Elzevir reads from the same record.

use std::collections::BTreeSet;

use elzevir_app::description::concept;
use elzevir_app::material::Material;
use elzevir_app::reports::compiler::{Access, CompileError, Filled, compile};
use elzevir_app::reports::definition::open;
use elzevir_app::staff::Permission;
use elzevir_domain::item_note::ItemNotes;
use elzevir_domain::statement::{
    Description, EntityKind, EntityRef, Resource, Statement, Value as Given,
};
use rusqlite::Connection;
use rusqlite::types::Value;
use serde_json::json;

fn library() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("described.db")).unwrap();
    super::run::lend(&db).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'East');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');",
    )
    .unwrap();
    (dir, db)
}

fn describe(db: &Connection, entity: EntityKind, id: i64, described: Description) -> Description {
    let of = EntityRef { entity, id };
    crate::statements::store_description(db, of, &described).unwrap();
    described
}

fn query(
    entity: &str,
    columns: &[&str],
    permissions: &BTreeSet<Permission>,
) -> Result<String, CompileError> {
    let columns: Vec<_> = (columns.iter())
        .map(|field| json!({ "field": field }))
        .collect();
    let body = json!({"version": 2, "entity": entity, "show": {"rows": {"columns": columns}}});
    let report = open(&body.to_string()).unwrap();
    let filled = Filled {
        report: &report,
        answers: &[],
        today: jiff::civil::date(2026, 3, 15),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    let access = Access {
        branches: &[],
        permissions,
        funds: &[],
    };
    let lines = compile(filled, access)?.lines(0, 1000);
    Ok(lines.sql.replace("?1", "1000").replace("?2", "0"))
}

fn lines(db: &Connection, entity: &str, columns: &[&str]) -> Vec<Vec<Value>> {
    let cataloger = BTreeSet::from([Permission::Cataloguing]);
    let mut read = db
        .prepare(&query(entity, columns, &cataloger).unwrap())
        .unwrap();
    read.query_map([], |row| (0..columns.len()).map(|at| row.get(at)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn the_content_and_carrier_are_those_of_the_catalog() {
    let (_dir, db) = library();
    let works: [&[&str]; 5] = [
        &[],
        &["Monograph", "Text"],
        &["Text", "Serial"],
        &["Kit"],
        &["Monograph"],
    ];
    let contents: [&[&str]; 4] = [&[], &["txt"], &["txt", "tcf"], &["prm", "txt"]];
    let instances: [&[&str]; 4] = [&[], &["Tactile"], &["Print"], &["Electronic"]];
    let carriers: [&[&str]; 4] = [&[], &["nc"], &["he", "cr"], &["vd", "nc"]];
    let described = |classes: &[&str], property, scheme, codes: &[&str]| Description {
        classes: classes.iter().map(|class| (*class).to_owned()).collect(),
        statements: (codes.iter())
            .map(|code| concept(property, scheme, code))
            .collect(),
    };
    let mut expected = Vec::new();
    let mut id = 0;
    for work in works {
        for content in contents {
            for instance in instances {
                for carrier in carriers {
                    id += 1;
                    db.execute("INSERT INTO works (id, title) VALUES (?1, 'W')", [id])
                        .unwrap();
                    // The Instance has another number, so one is never taken for the other.
                    db.execute(
                        "INSERT INTO instances (id, work_id, title) VALUES (1000 - ?1, ?1, 'I')",
                        [id],
                    )
                    .unwrap();
                    let work = described(work, "content", "contentTypes", content);
                    describe(&db, EntityKind::Work, id, work);
                    let instance = described(instance, "carrier", "carriers", carrier);
                    describe(&db, EntityKind::Instance, 1000 - id, instance);
                    let Material { content, carrier } =
                        crate::catalog::material(&db, id, 1000 - id).unwrap();
                    let number = |code: Option<u8>| {
                        code.map_or(Value::Null, |code| Value::Integer(code.into()))
                    };
                    expected.push(vec![
                        Value::Integer(1000 - id),
                        number(content.map(elzevir_app::material::ContentKind::code)),
                        number(carrier.map(elzevir_app::material::CarrierKind::code)),
                    ]);
                }
            }
        }
    }
    expected.reverse();
    let read = lines(&db, "instance", &["id", "content", "carrier"]);
    assert_eq!(read, expected);
    let kinds: BTreeSet<_> = read.iter().map(|line| format!("{:?}", line[1])).collect();
    assert_eq!(kinds.len(), 6, "{kinds:?}");
}

#[test]
fn the_notes_of_an_item_are_those_of_its_form() {
    let (_dir, db) = library();
    let typed = |text: Option<&str>, class: &str, types: &[&str]| Statement {
        property: "note".to_owned(),
        value: Given::Resource(Resource {
            class: class.to_owned(),
            label: text.map(str::to_owned),
            statements: (types.iter())
                .map(|kind| Statement {
                    property: "noteType".to_owned(),
                    value: Given::Literal {
                        text: (*kind).to_owned(),
                        language: None,
                    },
                })
                .collect(),
        }),
    };
    let public = |text| typed(Some(text), "Note", &[]);
    let staff = |text| typed(Some(text), "Note", &["internal"]);
    let items = [
        vec![],
        vec![public("Signed"), staff("Gift of 2025")],
        vec![staff("First"), staff("Second"), public("Last")],
        vec![
            typed(None, "Note", &["internal"]),
            typed(Some("Repaired"), "Note", &["repair"]),
            typed(Some("Both"), "Note", &["internal", "repair"]),
            typed(Some("Neither"), "Note", &["repair", "internal"]),
        ],
    ];
    db.execute_batch(
        "INSERT INTO works (id, title) VALUES (1, 'W');
         INSERT INTO instances (id, work_id, title) VALUES (4, 1, 'I');",
    )
    .unwrap();
    // The Instance has a note of its own, under the number of an Item.
    let of_instance = Description {
        classes: Vec::new(),
        statements: vec![staff("Of the Instance")],
    };
    describe(&db, EntityKind::Instance, 4, of_instance);
    let mut expected = Vec::new();
    for (id, statements) in (2..).zip(items) {
        db.execute(
            "INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
             VALUES (?1, 4, 1, 1, 1)",
            [id],
        )
        .unwrap();
        let notes = ItemNotes::of(&statements);
        let described = Description {
            classes: Vec::new(),
            statements,
        };
        describe(&db, EntityKind::Item, id, described);
        let text = |note: Option<String>| note.map_or(Value::Null, Value::Text);
        expected.push(vec![text(notes.public), text(notes.staff)]);
    }
    let read = lines(&db, "item", &["public_note", "staff_note"]);
    assert_eq!(read, expected);
    assert_eq!(read[3], [Value::Null, Value::Text("Both".into())]);
    // Whoever does not catalog reads what the OPAC shows and not what staff wrote.
    let nobody = BTreeSet::new();
    assert!(query("item", &["public_note"], &nobody).is_ok());
    assert_eq!(
        query("item", &["public_note", "staff_note"], &nobody),
        Err(CompileError::Forbidden {
            field: "item-batches-field-staff_note",
            permission: Permission::Cataloguing
        })
    );
}

#[test]
fn the_isbn_beside_a_title_is_the_first_of_the_record() {
    let (_dir, db) = library();
    db.execute_batch(
        "INSERT INTO works (id, title) VALUES (1, 'W');
         INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'A'), (2, 1, 'B'), (3, 1, 'C');
         INSERT INTO instance_identifiers (instance_id, position, kind, value) VALUES
            (1, 0, 6, '10.1/x'), (1, 2, 1, '978-0-306-40615-7'), (1, 3, 1, '85-359-0277-5'),
            (2, 0, 2, '0378-5955'), (2, 1, 1, '');",
    )
    .unwrap();
    let text = |text: &str| Value::Text(text.to_owned());
    assert_eq!(
        lines(&db, "instance", &["isbn", "issn"]),
        [
            [text("978-0-306-40615-7"), Value::Null],
            [Value::Null, text("0378-5955")],
            [Value::Null, Value::Null]
        ]
    );
}
