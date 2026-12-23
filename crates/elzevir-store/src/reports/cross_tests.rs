// SPDX-License-Identifier: GPL-3.0-or-later
//! A summary with a column for each value of a field, against the fixed report of the
//! collection and a count written by hand (docs/specs/operations/reports.md, "Report
//! definition", item 3).

use std::collections::BTreeMap;

use elzevir_app::description::concept;
use elzevir_app::material::ContentKind;
use elzevir_app::reports::compiler::{Filled, MAX_ACROSS};
use elzevir_app::reports::definition::{Checked, open};
use elzevir_app::reports::run::{Asked, DEADLINE, Heads, ReportPage, RunError};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::StaffId;
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::run::page;

const AUTHOR: StaffId = StaffId(7);

/// Texts, music, a film, and a record that does not say what it is, with call numbers in
/// several classes, in none, and missing. The music about music is withdrawn.
fn library() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("cross.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'author', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (7, 'staff_interface'), (7, 'report_studio');
         INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');",
    )
    .unwrap();
    let contents = ["txt", "prm", "tdi", ""];
    for (id, content) in (1_i64..).zip(contents) {
        db.execute("INSERT INTO works (id, title) VALUES (?1, 'W')", [id])
            .unwrap();
        db.execute(
            "INSERT INTO instances (id, work_id, title) VALUES (10 + ?1, ?1, 'I')",
            [id],
        )
        .unwrap();
        let described = Description {
            classes: Vec::new(),
            statements: (!content.is_empty())
                .then(|| concept("content", "contentTypes", content))
                .into_iter()
                .collect(),
        };
        let work = EntityRef {
            entity: EntityKind::Work,
            id,
        };
        crate::statements::store_description(&db, work, &described).unwrap();
    }
    let calls = [
        Some("869.3 A848d"),
        Some("R 030 E56"),
        Some("780.92 B3"),
        Some("Shelf 4"),
        None,
        Some("869.93 L79"),
        Some("791.43 K9"),
    ];
    for id in 1..=56_i64 {
        let at = usize::try_from(id).unwrap();
        let call = calls[at % calls.len()];
        db.execute(
            "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                                withdrawn, lost, call_number, price_cents)
             VALUES (?1, 11 + ?1 % 4, 'B' || ?1, 1 + ?1 % 2, 1, 1, ?1 % 4 = 1 AND ?1 % 7 IN (2, 6), 0, ?2, ?1 * 100)",
            rusqlite::params![id, call],
        )
        .unwrap();
    }
    (dir, db)
}

fn run(db: &mut Connection, body: &Value) -> Result<ReportPage, RunError> {
    let report: Checked = open(&body.to_string()).unwrap();
    let filled = Filled {
        report: &report,
        answers: &[],
        today: jiff::civil::date(2026, 3, 15),
    };
    let asked = Asked {
        filled,
        skip: 0,
        most: 200,
    };
    page(db, AUTHOR, asked, DEADLINE)
}

fn number(cell: Option<&Cell>) -> Option<i64> {
    cell.map(|cell| match cell {
        Cell::Integer(number) => *number,
        other => panic!("{other:?} is no number"),
    })
}

/// The proof of `RS2-05`.
#[test]
fn a_cross_of_class_by_content_has_the_cells_of_the_fixed_report() {
    let (_dir, mut db) = library();
    let fixed: BTreeMap<_, _> = (super::collection(&db).unwrap().into_iter())
        .map(|line| {
            let content = line.content.map(|kind| i64::from(ContentKind::code(kind)));
            ((line.class.map(i64::from), content), line.items)
        })
        .collect();
    // Four classes, one of them none, by four contents, without the music about music.
    assert_eq!(fixed.len(), 15, "{fixed:?}");
    let page = run(
        &mut db,
        &json!({
            "version": 2, "entity": "item",
            "show": {"summary": {
                "groups": [{"field": "main_class"}],
                "across": "instance.content",
                "measures": [{"of": {"count": "id"}}],
                "totals": true
            }},
            "filter": {"where": {"field": "withdrawn", "is": "no"}}
        }),
    )
    .unwrap();
    let mut cross = BTreeMap::new();
    for line in &page.lines {
        let class = number(line[0].as_ref());
        for (head, cell) in page.heads.iter().zip(&line[2..]) {
            let items = u64::try_from(number(cell.as_ref()).unwrap()).unwrap();
            // The fixed report has no line for what the collection does not hold.
            if items > 0 {
                cross.insert((class, number(head.as_ref())), items);
            }
        }
    }
    assert_eq!(cross, fixed);
    let totals = page.totals.unwrap();
    assert_eq!(totals[1], Some(Cell::Integer(52)));
    let of_columns = totals[2..]
        .iter()
        .map(|cell| number(cell.as_ref()).unwrap());
    assert_eq!(of_columns.sum::<i64>(), 52);
}

#[test]
fn every_measure_is_taken_under_each_value() {
    let (_dir, mut db) = library();
    let body = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.name"}],
            "across": "main_class",
            "measures": [
                {"of": {"count": "id"}, "share": true}, {"of": {"sum": "price"}},
                {"of": {"average": "price"}}, {"of": {"greatest": "price"}}
            ],
            "order": [{"by": {"measure": {"sum": "price"}}, "descending": true}],
            "totals": true
        }},
        "filter": {"where": {"field": "price", "is": {"at_most": {"amount": 800}}}}
    });
    let page = run(&mut db, &body).unwrap();
    let heads: Heads = [None, Some(0), Some(700), Some(800)]
        .map(|class| class.map(Cell::Integer))
        .to_vec();
    assert_eq!(page.heads, heads);
    let shown = |line: &[Option<Cell>]| {
        line.iter()
            .map(|cell| {
                cell.as_ref().map_or("-".to_owned(), |cell| match cell {
                    Cell::Real(number) => format!("{number:.1}"),
                    cell => cell.to_string(),
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Items 1 to 8 cost 1.00 to 8.00, the even ones are of East, and by class they are 3 and
    // 4; 1 and 8; 2 and 6; 5 and 7.
    let read: Vec<_> = page.lines.iter().map(|line| shown(line)).collect();
    assert_eq!(
        read,
        [
            "East 50.0 2000 500.0 800 12.5 400 400.0 400 12.5 800 800.0 800 \
             25.0 800 400.0 600 0.0 - - -",
            "West 50.0 1600 400.0 700 12.5 300 300.0 300 12.5 100 100.0 100 \
             0.0 - - - 25.0 1200 600.0 700"
        ]
    );
    assert_eq!(
        shown(&page.totals.unwrap()),
        "- 100.0 3600 450.0 800 25.0 700 350.0 400 25.0 900 450.0 800 \
         25.0 800 400.0 600 25.0 1200 600.0 700"
    );
}

#[test]
fn a_field_with_too_many_values_is_refused_and_one_with_none_has_no_column() {
    let (_dir, mut db) = library();
    let mut body = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.name"}], "across": "barcode",
            "measures": [{"of": {"count": "id"}}]
        }}
    });
    // Its 56 bar codes are within the limit once and not twice.
    assert_eq!(run(&mut db, &body).unwrap().heads.len(), 56);
    let two = json!([{"of": {"count": "id"}}, {"of": {"sum": "price"}}]);
    body["show"]["summary"]["measures"] = two;
    let most = MAX_ACROSS / 2;
    assert_eq!(run(&mut db, &body), Err(RunError::TooWide { most }));
    body["filter"] = json!({"where": {"field": "price", "is": {"less": {"amount": 0}}}});
    let none = run(&mut db, &body).unwrap();
    assert_eq!((none.heads.len(), none.lines.len()), (0, 0));
}
