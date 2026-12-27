// SPDX-License-Identifier: GPL-3.0-or-later
//! What the compiler emits, run on the migrated schema (docs/specs/operations/reports.md,
//! "Report query"), beside today's Studio over the same fictional catalog.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use elzevir_app::reports;
use elzevir_app::reports::behind;
use elzevir_app::reports::catalog::{Field, FieldComparison, InventorySource};
use elzevir_app::reports::compiler::{
    Access, Bound, CompileError, Filled, Given, Query, Statement,
};
use elzevir_app::reports::definition::{self, Checked};
use elzevir_app::reports::studio::{Cell, Definition, Predicate};
use elzevir_app::staff::Permission;
use elzevir_data::personal_data::PERSONAL_TABLES;
use elzevir_domain::catalog::BranchId;
use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, Authorization};
use rusqlite::types::Value;

use super::studio;

#[path = "../../../elzevir-app/src/reports/compiler/any_report.rs"]
pub(super) mod any_report;

/// Every way a value can be missing or odd: a Work without a Hub, a Hub without Works, no
/// main entry, a role with no name, a status with no name, empty text, a day that is none.
fn catalog() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("compiler.db")).unwrap();
    super::run::lend(&db).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
         INSERT INTO terms (id, vocabulary, code, label) VALUES
            (901, 1, 'zz1', 'Odd code'), (902, 1, 'qaa', 'Local language'),
            (903, 2, 'xtr', 'Translator here'), (904, 6, 'xth', 'Local thesaurus');
         INSERT INTO hubs (id, title) VALUES (10, 'Hub'), (23, 'Alone');
         INSERT INTO works (id, title, hub_id) VALUES
            (5, 'Five', NULL), (7, 'Seven', 10), (9, 'Nine', NULL), (11, 'Eleven', 10);
         INSERT INTO instances (id, work_id, title, publisher) VALUES
            (1, 5, 'One', ''), (2, 5, 'Two', 'House'), (3, 7, 'Three', NULL), (4, 11, 'Four', 'house');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                            withdrawn, lost, acquired_on, price_cents) VALUES
            (1, 1, 'A1', 1, 1, 1, 0, 0, '2024-02-29', 1050),
            (2, 1, '',   1, 2, 1, 1, 0, '2023',       NULL),
            (3, 2, NULL, 2, 2, 1, 2, 7, NULL,         0),
            (4, 3, 'B2', 2, 1, 1, 0, 1, '2025-01-01', 990);
         DELETE FROM item_status_names;
         INSERT INTO item_status_names (kind, number, label) VALUES ('lost', 1, 'Missing');
         INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Ada'), (2, 2, 'Press'), (3, 1, 'Nobody');
         INSERT INTO contributions (work_id, position, agent_id, role, is_primary) VALUES
            (5, 0, 1, NULL, 0), (5, 1, 2, 903, 1), (5, 2, 1, 903, 1), (7, 0, 1, 903, 0);
         INSERT INTO subjects (id, kind, heading, thesaurus, uncontrolled) VALUES
            (4, 1, 'Rivers', 904, 0), (6, 2, 'Nowhere', NULL, 1), (8, 1, 'Unused', NULL, 0);
         INSERT INTO work_subjects (work_id, position, subject_id) VALUES (5, 0, 4), (5, 1, 6), (11, 0, 4);
         INSERT INTO work_languages (work_id, position, language) VALUES (5, 1, 901), (5, 2, 902), (7, 0, 902);
         INSERT INTO work_relations (work_id, position, kind, related_work_id) VALUES
            (7, 0, 1, 5), (9, 0, 5, 7), (9, 1, 200, 11);
         INSERT INTO instance_identifiers (instance_id, position, kind, value) VALUES
            (1, 1, 1, '9780306406157'), (1, 2, 6, '10.1/x'), (3, 0, 200, '?');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
            VALUES (1, 'P1', 'Fictional', 1, 1, '2024-01-01', '2030-01-01');
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (4, 1, 1, '2026-03-01T10:00:00-03:00', '2026-03-15T23:59:00-03:00', 0);
         INSERT INTO returned_loans (item_id, branch_id, issued_at, due, on_site, returned_at,
                                     return_branch_id) VALUES
            (4, 2, '2024-02-29T10:00:00-03:00', '2024-03-15T23:59:00-03:00', 0,
             '2024-03-01T09:00:00-03:00', 1),
            (90, 1, '2023-01-01T10:00:00-03:00', '2023-01-15T23:59:00-03:00', 1,
             '2023-01-01T11:00:00-03:00', 1);",
    )
    .unwrap();
    of_the_desk(&db);
    (dir, db)
}

/// Some rows of what the desk keeps about a patron, so reports about them have lines too.
fn of_the_desk(db: &Connection) {
    db.execute_batch(
        "INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown,
                                    searchable) VALUES
            (1, 'Course', 3, 0, 0, 0, 0, 0), (2, 'Class', 1, 1, 0, 0, 0, 0);
         INSERT INTO patron_field_options (id, field_id, label, position) VALUES
            (5, 1, 'Letters', 0);
         INSERT INTO patron_field_values (patron_id, field_id, option_id, text) VALUES
            (1, 1, 5, NULL), (1, 2, NULL, '8B'), (1, 2, NULL, '9A');
         INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                            created_at, item_level, suspended, channel) VALUES
            (1, 1, NULL, 1, 1, '2026-03-01', '2026-03-01T09:00:00-03:00', 0, 0, 2),
            (1, 3, 4, 2, 1, '2026-03-02', '2026-03-02T09:00:00-03:00', 1, 1, 1);
         INSERT INTO account_lines (patron_id, debit_type, credit_type, status, amount,
                                    outstanding, item_id, branch_id, created_at, updated_at) VALUES
            (1, 'OVERDUE', NULL, 'RETURNED', 1001, 501, 1, 1, '2026-03-01T23:30:00-03:00',
             '2026-03-02T09:00:00-03:00'),
            (1, NULL, 'PAYMENT', NULL, -500, 0, NULL, 1, '2026-03-02T09:00:00-03:00',
             '2026-03-02T09:00:00-03:00');
         INSERT INTO desk_exception_reasons (id, name) VALUES (1, 'Course reading');
         INSERT INTO desk_exceptions (kind, item_id, branch_id, reason_id, opened_at) VALUES
            (1, 1, 1, 1, '2024-03-10T09:00:00-04:00'), (3, 1, 2, NULL, '2024-03-12T09:00:00-04:00');
         INSERT INTO opac_sign_ins (day, branch_id, category_id, sign_ins) VALUES
            ('2024-03-10', 1, 1, 4), ('2024-03-11', 2, 1, 2);
         INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at, arrived_at) VALUES
            (1, 1, 2, 'Manual', '2026-03-01T23:30:00-03:00', '2026-03-04T09:00:00-03:00'),
            (2, 2, 1, 'ReturnToHome', '2026-03-05T09:00:00-03:00', NULL);
         INSERT INTO notices (patron_id, kind, level, branch_id, transport, to_address, status,
                              day, created_at, sent_at) VALUES
            (1, 'OVERDUE', 2, 1, 'email', 'ada@example.org', 'sent', '2026-03-01',
             '2026-03-01T06:00:00-03:00', '2026-03-01T06:05:00-03:00'),
            (1, 'HOLD', NULL, 1, 'print', NULL, 'pending', '2026-03-02',
             '2026-03-02T06:00:00-03:00', NULL);",
    )
    .unwrap();
}

fn compile(report: &Checked, answers: &[Vec<Given>]) -> Result<Query, CompileError> {
    let access = Access {
        branches: &[BranchId(1)],
        permissions: &BTreeSet::from(Permission::ALL),
        funds: &[],
    };
    let filled = Filled {
        report,
        answers,
        today: jiff::civil::date(2026, 3, 15),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    reports::compiler::compile(filled, access)
}

/// Every line of the report, after checking that the total counts them.
fn run(db: &Connection, query: &Query) -> Vec<Vec<Value>> {
    let mut lines = read(db, &query.lines(0, u64::MAX));
    for line in &mut lines {
        line.truncate(query.width());
    }
    let count = i64::try_from(lines.len()).unwrap();
    let total = read(db, query.total());
    assert_eq!(total.len(), 1);
    assert_eq!(total[0][0], Value::Integer(count));
    let columns = lines.first().map_or(total[0].len() - 1, Vec::len);
    let expected = if query.totals() { columns + 1 } else { 1 };
    assert_eq!(total[0].len(), expected);
    lines
}

fn read(db: &Connection, statement: &Statement) -> Vec<Vec<Value>> {
    let mut prepared = db
        .prepare(&statement.sql)
        .unwrap_or_else(|error| panic!("{error}\n{}", statement.sql));
    let width = prepared.column_count();
    let values = statement.values.iter().map(|value| match value {
        Bound::Integer(number) => Value::Integer(*number),
        Bound::Text(text) => Value::Text(text.clone()),
    });
    prepared
        .query_map(rusqlite::params_from_iter(values), |row| {
            (0..width).map(|at| row.get(at)).collect()
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The first column of each row of a report over the fixture.
fn first(db: &Connection, body: &serde_json::Value, answers: &[Vec<Given>]) -> Vec<Value> {
    let report = definition::open(&body.to_string()).unwrap();
    run(db, &compile(&report, answers).unwrap())
        .into_iter()
        .map(|row| row.into_iter().next().unwrap())
        .collect()
}

fn ids(ids: &[i64]) -> Vec<Value> {
    ids.iter().copied().map(Value::Integer).collect()
}

fn item_ids(db: &Connection, filter: &serde_json::Value) -> Vec<Value> {
    let body = serde_json::json!({
        "version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": filter
    });
    first(db, &body, &[])
}

/// Every filter version 1 offers on a source, alone and denied.
fn filters(source: InventorySource) -> Vec<Option<Predicate>> {
    // In the order of `FieldComparison::ALL`.
    let comparisons: [fn(Field) -> Predicate; 10] = [
        Predicate::Equal,
        Predicate::Greater,
        Predicate::NotEqual,
        Predicate::Less,
        Predicate::LessOrEqual,
        Predicate::GreaterOrEqual,
        Predicate::IsNull,
        Predicate::IsNotNull,
        Predicate::IsYes,
        Predicate::IsNo,
    ];
    let mut filters = vec![None];
    for field in source.fields() {
        for (comparison, build) in FieldComparison::ALL.into_iter().zip(comparisons) {
            if comparison.accepts(source, *field) {
                filters.push(Some(build(*field)));
            }
        }
    }
    for relation in source.memberships() {
        let lists: &[&str] = if relation.requires_pair() {
            &["1,903", ":value,903", "5,1", "9,200"]
        } else {
            &[":value", "1,6", "903", "4,902", "200"]
        };
        filters.extend(
            lists
                .iter()
                .map(|list| relation.predicate((*list).to_owned())),
        );
    }
    let denied = filters
        .iter()
        .flatten()
        .map(|filter| Some(Predicate::Not(Box::new(filter.clone()))))
        .collect::<Vec<_>>();
    filters.extend(denied);
    filters
}

#[test]
fn every_version_1_report_gives_the_same_rows_on_the_new_engine() {
    let (_dir, db) = catalog();
    let mut compared = 0;
    for source in InventorySource::ALL {
        for filter in filters(source) {
            let old = Definition {
                version: source as u8,
                count: None,
                group_by: Vec::new(),
                columns: source.fields().to_vec(),
                filter,
            };
            let body = serde_json::to_string(&old).unwrap();
            let report = definition::open(&body).unwrap();
            let asks = report.questions().count();
            for value in [0, 1, 5, 7, 903] {
                let sql = old.sql().unwrap();
                let plan = studio::query_plan(&sql).unwrap();
                let sample = plan.sample(&db, value).unwrap();
                let before = studio::run_sample(sample, &sql, value, &plan).unwrap();
                assert!(!before.partial_source && !before.partial_result);
                let before = before.rows;
                let answers = vec![vec![Given::Number(value)]; asks];
                let after = run(&db, &compile(&report, &answers).unwrap());
                assert_eq!(after.len(), before.len(), "{value} {body}");
                for (after, before) in after.iter().zip(&before) {
                    for ((after, before), field) in after.iter().zip(before).zip(source.fields()) {
                        assert!(
                            same(*field, before.as_ref(), after),
                            "{value} {body} {field:?}: {before:?} {after:?}"
                        );
                    }
                }
                compared += 1;
                if asks == 0 {
                    break;
                }
            }
        }
    }
    assert!(compared > 500, "{compared}");
}

/// Whether two cells say the same. A coded value was a number and is now a name, and a term
/// of BIBFRAME is put on its number by the screen.
fn same(field: Field, before: Option<&Cell>, after: &Value) -> bool {
    match (before, after) {
        (None, Value::Null) => true,
        (Some(Cell::Integer(number)), Value::Integer(same)) => number == same,
        (Some(Cell::Text(text)), Value::Text(same)) => text == same,
        (Some(Cell::Integer(_)), Value::Text(_)) => {
            matches!(
                field,
                Field::RoleId | Field::LanguageId | Field::ThesaurusId
            )
        }
        (Some(Cell::Text(_)), Value::Integer(_)) => {
            matches!(field, Field::IdentifierClass | Field::RelationProperty)
        }
        _ => false,
    }
}

#[test]
fn a_column_shows_names_and_leaves_what_is_missing_empty() {
    let (_dir, db) = catalog();
    let body = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": [
            {"field": "id"}, {"field": "barcode"}, {"field": "policy"}, {"field": "lost_status"},
            {"field": "acquired_on"}, {"field": "home_branch.name"}, {"field": "holding_branch.name"},
            {"field": "instance.work.primary_agent.heading"}, {"field": "instance.work.hub.item_count"},
            {"field": "instance.work.hub.has_works"}
        ]}}
    });
    let report = definition::open(&body.to_string()).unwrap();
    let text = |text: &str| Value::Text(text.to_owned());
    let policy = || text("Regular");
    assert_eq!(
        run(&db, &compile(&report, &[]).unwrap()),
        [
            // The first of the two primary contributions, not the first contribution.
            vec![
                Value::Integer(1),
                text("A1"),
                policy(),
                Value::Null,
                text("2024-02-29"),
                text("East"),
                text("East"),
                text("Press"),
                Value::Null,
                Value::Null
            ],
            vec![
                Value::Integer(2),
                Value::Null,
                policy(),
                Value::Null,
                text("2023"),
                text("East"),
                text("West"),
                text("Press"),
                Value::Null,
                Value::Null
            ],
            // A status the library has not named shows its number.
            vec![
                Value::Integer(3),
                Value::Null,
                policy(),
                Value::Integer(7),
                Value::Null,
                text("West"),
                text("West"),
                text("Press"),
                Value::Null,
                Value::Null
            ],
            vec![
                Value::Integer(4),
                text("B2"),
                policy(),
                text("Missing"),
                text("2025-01-01"),
                text("West"),
                text("East"),
                Value::Null,
                Value::Integer(1),
                Value::Integer(1)
            ],
        ]
    );
}

fn is(field: &str, is: impl Into<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({"where": {"field": field, "is": is.into()}})
}

fn not(filter: impl Into<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({ "not": filter.into() })
}

fn text(text: &str) -> serde_json::Value {
    serde_json::json!({ "text": text })
}

#[test]
fn each_test_keeps_the_rows_it_says() {
    let (_dir, db) = catalog();
    for (filter, expected) in [
        // Missing and empty text are the same answer.
        (is("barcode", "missing"), &[2, 3][..]),
        (is("barcode", "present"), &[1, 4]),
        (is("barcode", serde_json::json!({"equal": text("")})), &[]),
        (
            is("barcode", serde_json::json!({"not_equal": text("A1")})),
            &[4],
        ),
        (
            not(is("barcode", serde_json::json!({"equal": text("A1")}))),
            &[2, 3, 4],
        ),
        (
            is(
                "barcode",
                serde_json::json!({"one_of": [text("B2"), text(""), text("A1")]}),
            ),
            &[1, 4],
        ),
        // What is not a day is present and passes no comparison.
        (is("acquired_on", "missing"), &[3]),
        (
            is(
                "acquired_on",
                serde_json::json!({"less": {"day": "2024-12-31"}}),
            ),
            &[1],
        ),
        (
            is(
                "acquired_on",
                serde_json::json!({"at_least": {"day": "2024-02-29"}}),
            ),
            &[1, 4],
        ),
        (
            is("price", serde_json::json!({"at_most": {"amount": 990}})),
            &[3, 4],
        ),
        (is("lost", "yes"), &[3, 4]),
        (is("lost", "no"), &[1, 2]),
        (
            is("withdrawn", serde_json::json!({"equal": {"number": 1}})),
            &[2, 3],
        ),
        (is("lost_status", "missing"), &[1, 2]),
        (
            is(
                "lost_status",
                serde_json::json!({"not_equal": {"number": 7}}),
            ),
            &[4],
        ),
    ] {
        assert_eq!(item_ids(&db, &filter), ids(expected), "{filter}");
    }
}

#[test]
fn a_test_beyond_a_relation_keeps_the_rows_it_says() {
    let (_dir, db) = catalog();
    let hub = "instance.work.hub.id";
    for (filter, expected) in [
        // Beyond a Hub that is not there, nothing is known but that it is missing.
        (is("instance.work.hub.has_works", "no"), &[][..]),
        (is("instance.work.hub.has_works", "missing"), &[1, 2, 3]),
        (
            is(
                "instance.work.hub.item_count",
                serde_json::json!({"equal": {"number": 0}}),
            ),
            &[],
        ),
        (
            not(is(hub, serde_json::json!({"equal": {"number": 10}}))),
            &[1, 2, 3],
        ),
        (
            not(not(is(hub, serde_json::json!({"equal": {"number": 10}})))),
            &[4],
        ),
        (
            serde_json::json!({"any": [
                is("barcode", serde_json::json!({"equal": text("A1")})),
                {"all": [is("lost", "yes"), is("withdrawn", "no")]}
            ]}),
            &[1, 4],
        ),
        (
            serde_json::json!({"some": {"of": "instance.work.subjects"}}),
            &[1, 2, 3],
        ),
        (
            not(serde_json::json!({"some": {"of": "instance.identifiers"}})),
            &[3],
        ),
        // Both conditions on the same contribution: Ada is there, and so is a translator.
        (
            serde_json::json!({"some": {"of": "instance.work.contributions", "where": {"all": [
                is("agent.heading", serde_json::json!({"equal": text("Press")})),
                is("position", serde_json::json!({"equal": {"number": 0}}))
            ]}}}),
            &[],
        ),
    ] {
        assert_eq!(item_ids(&db, &filter), ids(expected), "{filter}");
    }
}

#[test]
fn a_pasted_list_is_one_value() {
    let (_dir, db) = catalog();
    let body = serde_json::json!({
        "version": 2, "entity": "item", "questions": [{"name": "codes"}],
        "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"where": {"field": "barcode", "is": {"one_of_answers": "codes"}}}
    });
    let mut codes = vec![
        Given::Text("B2".into()),
        Given::Text("'); DROP TABLE items; --".into()),
    ];
    assert_eq!(first(&db, &body, &[codes.clone()]), ids(&[4]));
    codes.extend((0..1000).map(|code| Given::Text(format!("X{code}"))));
    assert_eq!(first(&db, &body, &[codes]), ids(&[4]));
    assert_eq!(first(&db, &body, &[vec![]]), ids(&[]));
}

/// The lines of a report, each as its cells in SQL notation.
fn cell(value: Value) -> String {
    match value {
        Value::Null => "-".to_owned(),
        Value::Integer(number) => number.to_string(),
        Value::Real(number) => format!("{number:.2}"),
        Value::Text(text) => text,
        Value::Blob(_) => panic!("a report has no such cell"),
    }
}

fn lines(db: &Connection, body: &serde_json::Value) -> Vec<String> {
    let report = definition::open(&body.to_string()).unwrap();
    run(db, &compile(&report, &[]).unwrap())
        .into_iter()
        .map(|line| line.into_iter().map(cell).collect::<Vec<_>>().join(" "))
        .collect()
}

#[test]
fn rows_follow_the_order_asked_and_stop_at_the_limit() {
    let (_dir, db) = catalog();
    let mut body = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"rows": {
            "columns": [{"field": "id"}, {"field": "acquired_on"}, {"field": "home_branch.name"}],
            "order": [{"by": "home_branch.name", "descending": true}, {"by": "acquired_on"}]
        }}
    });
    // What is missing comes first, and last when the order is turned.
    assert_eq!(
        lines(&db, &body),
        [
            "3 - West",
            "4 2025-01-01 West",
            "2 2023 East",
            "1 2024-02-29 East"
        ]
    );
    body["limit"] = 3.into();
    body["show"]["rows"]["order"] = serde_json::json!([{"by": "acquired_on", "descending": true}]);
    assert_eq!(
        lines(&db, &body),
        ["4 2025-01-01 West", "1 2024-02-29 East", "2 2023 East"]
    );
    let report = definition::open(&body.to_string()).unwrap();
    let page = compile(&report, &[]).unwrap().lines(2, 2);
    assert_eq!(read(&db, &page).len(), 1);
}

#[test]
fn a_summary_measures_the_rows_of_each_group_once() {
    let (_dir, db) = catalog();
    let mut body = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "lost_status"}],
            "measures": [
                {"of": {"count": "id"}}, {"of": {"count": "barcode"}},
                {"of": {"distinct": "instance.work.id"}},
                {"of": {"sum": "price"}}, {"of": {"average": "price"}},
                {"of": {"least": "acquired_on"}}, {"of": {"greatest": "price"}}
            ]
        }}
    });
    // The Work of three contributors counts once. "2023" is not a day, so it is no least.
    assert_eq!(
        lines(&db, &body),
        [
            "- 2 1 1 1050 1050.00 2024-02-29 1050",
            "7 1 0 1 0 0.00 - 0",
            "Missing 1 1 1 990 990.00 2025-01-01 990"
        ]
    );
    // One line with all the rows, and still one when there is none.
    body["show"]["summary"]["groups"] = serde_json::json!([]);
    assert_eq!(lines(&db, &body), ["4 2 2 2040 680.00 2024-02-29 1050"]);
    body["filter"] = is("barcode", serde_json::json!({"equal": text("none")}));
    assert_eq!(lines(&db, &body), ["0 0 0 - - - -"]);
}

#[test]
fn a_ranking_has_every_group_or_the_first_ones_asked_for() {
    let (_dir, db) = catalog();
    // Subject n + 100 is of n % 13 of the Works made here, so many of them tie.
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 250)
         INSERT INTO subjects (id, kind, heading, uncontrolled)
            SELECT 100 + i, 1, printf('Subject %03d', i), 0 FROM n;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 12)
         INSERT INTO works (id, title) SELECT 1000 + i, 'Work ' || i FROM n;
         INSERT INTO work_subjects (work_id, position, subject_id)
            SELECT w.id, s.id, s.id FROM works w JOIN subjects s
            ON w.id > 1000 AND s.id > 100 AND w.id - 1000 <= (s.id - 100) % 13;",
    )
    .unwrap();
    let mut body = serde_json::json!({
        "version": 2, "entity": "work_subject",
        "show": {"summary": {
            "groups": [{"field": "subject.heading"}],
            "measures": [{"of": {"distinct": "work.id"}}],
            "order": [{"by": {"measure": {"distinct": "work.id"}}, "descending": true}]
        }}
    });
    let by_hand = |limit: &str| -> Vec<String> {
        let sql = format!(
            "SELECT s.heading || ' ' || count(DISTINCT l.work_id) FROM work_subjects l
             JOIN subjects s ON s.id = l.subject_id GROUP BY s.id
             ORDER BY count(DISTINCT l.work_id) DESC, s.heading {limit}"
        );
        let mut read = db.prepare(&sql).unwrap();
        let lines = read.query_map([], |row| row.get(0)).unwrap();
        lines.collect::<rusqlite::Result<_>>().unwrap()
    };
    let whole = lines(&db, &body);
    assert!(whole.len() > 200, "{}", whole.len());
    assert_eq!(whole, by_hand(""));
    body["limit"] = 10.into();
    assert_eq!(lines(&db, &body), by_hand("LIMIT 10"));
    // The group decides first when it is asked to, and then the other way round.
    body["show"]["summary"]["order"] =
        serde_json::json!([{"by": {"group": "subject.heading"}, "descending": true}]);
    assert_eq!(lines(&db, &body)[0], "Subject 250 3");
}

#[test]
fn a_summary_keeps_only_the_lines_whose_measures_pass() {
    let (_dir, db) = catalog();
    let kept = |keep: serde_json::Value, answers: &[Vec<Given>]| {
        let mut body = serde_json::json!({
            "version": 2, "entity": "item",
            "show": {"summary": {
                "groups": [{"field": "instance.id"}],
                "measures": [{"of": {"count": "id"}}, {"of": {"sum": "price"}}],
                "keep": keep
            }}
        });
        if !answers.is_empty() {
            body["questions"] = serde_json::json!([{"name": "least"}]);
        }
        let report = definition::open(&body.to_string()).unwrap();
        // `run` also compares the number of lines with the total.
        run(&db, &compile(&report, answers).unwrap())
            .into_iter()
            .map(|line| line.into_iter().next().unwrap())
            .collect::<Vec<_>>()
    };
    let test = |measure: &str, field: &str, is: serde_json::Value| serde_json::json!({"where": {"field": {measure: field}, "is": is}});
    // Instance 1 has two Items and one price, 1050; 2 has one, free; 3 has one, 990.
    let more = |number: i64| serde_json::json!({"more": {"number": number}});
    let cents = |cents: i64| serde_json::json!({"more": {"amount": cents}});
    assert_eq!(kept(test("count", "id", more(1)), &[]), ids(&[1]));
    assert_eq!(kept(test("sum", "price", cents(0)), &[]), ids(&[1, 3]));
    assert_eq!(kept(test("average", "price", cents(1049)), &[]), ids(&[1]));
    // What decides needs neither to be shown nor to be of the entity itself.
    assert_eq!(
        kept(
            test(
                "greatest",
                "acquired_on",
                serde_json::json!({"less": {"day": "2025-01-01"}})
            ),
            &[]
        ),
        ids(&[1])
    );
    let hub = test("count", "instance.work.hub.id", more(0));
    assert_eq!(kept(hub.clone(), &[]), ids(&[3]));
    assert_eq!(kept(not(hub), &[]), ids(&[1, 2]));
    // A measure of nothing passes no comparison, and its denial does.
    let late = test(
        "least",
        "acquired_on",
        serde_json::json!({"more": {"day": "1900-01-01"}}),
    );
    assert_eq!(kept(late.clone(), &[]), ids(&[1, 3]));
    assert_eq!(kept(not(late), &[]), ids(&[2]));
    assert_eq!(
        kept(test("least", "acquired_on", "missing".into()), &[]),
        ids(&[2])
    );
    let asked = test(
        "count",
        "id",
        serde_json::json!({"at_least": {"question": "least"}}),
    );
    assert_eq!(kept(asked.clone(), &[vec![Given::Number(2)]]), ids(&[1]));
    assert_eq!(kept(asked, &[vec![Given::Number(3)]]), ids(&[]));

    // With a limit, the first of the lines kept; without groups, the one line or none.
    let mut body = serde_json::json!({
        "version": 2, "entity": "item", "limit": 1,
        "show": {"summary": {
            "groups": [{"field": "instance.id"}],
            "measures": [{"of": {"count": "id"}}],
            "keep": test("count", "id", serde_json::json!({"less": {"number": 2}}))
        }}
    });
    assert_eq!(lines(&db, &body), ["2 1"]);
    body["show"]["summary"]["groups"] = serde_json::json!([]);
    assert!(lines(&db, &body).is_empty());
    body["show"]["summary"]["keep"] = test("count", "id", more(3));
    assert_eq!(lines(&db, &body), ["4"]);
}

/// The cells of the total line, as `lines` writes them.
fn totals(db: &Connection, body: &serde_json::Value) -> String {
    let report = definition::open(&body.to_string()).unwrap();
    let query = compile(&report, &[]).unwrap();
    assert!(query.totals());
    let line = read(db, query.total()).remove(0);
    line.into_iter().map(cell).collect::<Vec<_>>().join(" ")
}

#[test]
fn a_total_is_of_the_lines_shown_and_a_percentage_of_every_row() {
    let (_dir, db) = catalog();
    let mut body = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "instance.id"}],
            "measures": [
                {"of": {"count": "id"}}, {"of": {"count": "id"}, "share": true},
                {"of": {"sum": "price"}}, {"of": {"sum": "price"}, "share": true},
                {"of": {"average": "price"}}, {"of": {"distinct": "home_branch.id"}},
                {"of": {"least": "price"}}, {"of": {"greatest": "acquired_on"}}
            ],
            "totals": true
        }}
    });
    assert_eq!(
        lines(&db, &body),
        [
            "1 2 50.00 1050 51.47 1050.00 1 1050 2024-02-29",
            "2 1 25.00 0 0.00 0.00 1 0 -",
            "3 1 25.00 990 48.53 990.00 1 990 2025-01-01"
        ]
    );
    // The mean is of the three prices, not of the means. Two lines share a branch, so the
    // different ones have no total.
    assert_eq!(
        totals(&db, &body),
        "3 - 4 100.00 2040 100.00 680.00 - 0 2025-01-01"
    );

    // Lines left out by a measure or by the limit leave the total, and the percentages of
    // the others stay what they were.
    body["show"]["summary"]["keep"] =
        serde_json::json!({"where": {"field": {"sum": "price"}, "is": {"more": {"amount": 0}}}});
    assert_eq!(
        totals(&db, &body),
        "2 - 3 75.00 2040 100.00 1020.00 - 990 2025-01-01"
    );
    body["show"]["summary"]["order"] =
        serde_json::json!([{"by": {"measure": {"count": "id"}}, "descending": true}]);
    body["limit"] = 1.into();
    assert_eq!(
        lines(&db, &body),
        ["1 2 50.00 1050 51.47 1050.00 1 1050 2024-02-29"]
    );
    assert_eq!(
        totals(&db, &body),
        "1 - 2 50.00 1050 51.47 1050.00 - 1050 2024-02-29"
    );
    // The rows the filter leaves out are not of the whole.
    body.as_object_mut().unwrap().remove("limit");
    body["show"]["summary"]["keep"] = serde_json::Value::Null;
    body["filter"] = is(
        "home_branch.id",
        serde_json::json!({"equal": {"number": 2}}),
    );
    assert_eq!(
        lines(&db, &body),
        [
            "2 1 50.00 0 0.00 0.00 1 0 -",
            "3 1 50.00 990 100.00 990.00 1 990 2025-01-01"
        ]
    );
    // A whole of nothing has no parts, and one line without groups is its own total.
    body["filter"] = is("id", serde_json::json!({"equal": {"number": 2}}));
    assert_eq!(lines(&db, &body), ["1 1 100.00 - - - 1 - -"]);
    body["show"]["summary"]["groups"] = serde_json::json!([]);
    let report = definition::open(&body.to_string()).unwrap();
    assert!(!compile(&report, &[]).unwrap().totals());
}

#[test]
fn the_columns_of_rows_asked_for_are_added_up() {
    let (_dir, db) = catalog();
    let mut body = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"rows": {
            "columns": [{"field": "id"}, {"field": "price"}, {"field": "instance.title"}],
            "order": [{"by": "price", "descending": true}],
            "totals": [2]
        }}
    });
    assert_eq!(totals(&db, &body), "4 - 2040 -");
    // Of the first two only, in their order.
    body["limit"] = 2.into();
    assert_eq!(lines(&db, &body), ["1 1050 One", "4 990 Three"]);
    assert_eq!(totals(&db, &body), "2 - 2040 -");
    body["limit"] = 1.into();
    assert_eq!(totals(&db, &body), "1 - 1050 -");
    let works = serde_json::json!({
        "version": 2, "entity": "work",
        "show": {"rows": {
            "columns": [
                {"field": "id"},
                {"list": {"of": "contributions"}, "read": {"measure": {"count": "agent.id"}}}
            ],
            "totals": [2]
        }}
    });
    assert_eq!(totals(&db, &works), "4 - 4");
}

#[test]
fn a_work_of_three_contributors_counts_once() {
    let (_dir, db) = catalog();
    let mut body = serde_json::json!({
        "version": 2, "entity": "contribution",
        "show": {"summary": {
            "groups": [],
            "measures": [{"of": {"count": "work.id"}}, {"of": {"distinct": "work.id"}}]
        }}
    });
    // Work 5 has three contributions, two of them by Ada, and Work 7 one.
    assert_eq!(lines(&db, &body), ["4 2"]);
    body["show"]["summary"]["groups"] = serde_json::json!([{"field": "agent.heading"}]);
    body["show"]["summary"]["order"] =
        serde_json::json!([{"by": {"measure": {"distinct": "work.id"}}, "descending": true}]);
    assert_eq!(lines(&db, &body), ["Ada 3 2", "Press 1 1"]);
}

#[test]
fn a_list_is_joined_or_measured_in_one_column_and_multiplies_no_row() {
    let (_dir, db) = catalog();
    let works = |columns: serde_json::Value, order: serde_json::Value| {
        serde_json::json!({
            "version": 2, "entity": "work",
            "show": {"rows": {"columns": columns, "order": order}}
        })
    };
    // Ada is twice in Work 5 and once in the column, where she comes first.
    let authors = serde_json::json!({
        "list": {"of": "contributions"}, "read": {"joined": "agent.heading"}
    });
    let mains = serde_json::json!({
        "list": {"of": "contributions", "where": {"where": {"field": "is_primary", "is": "yes"}}},
        "read": {"joined": "agent.heading"}
    });
    let credits = serde_json::json!({
        "list": {"of": "contributions"}, "read": {"measure": {"count": "agent.id"}}
    });
    let columns = serde_json::json!([{"field": "id"}, authors, mains, credits]);
    assert_eq!(
        lines(&db, &works(columns.clone(), serde_json::json!([]))),
        [
            "5 Ada; Press Press; Ada 3",
            "7 Ada - 1",
            "9 - - 0",
            "11 - - 0"
        ]
    );
    // By the measure, the largest first, and then by the text, with no value first.
    let by_count = serde_json::json!([{"by": {"column": 4}, "descending": true}]);
    let first = |lines: Vec<String>| -> Vec<String> {
        (lines.iter())
            .map(|line| line.split(' ').next().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        first(lines(&db, &works(columns.clone(), by_count))),
        ["5", "7", "9", "11"]
    );
    let by_text = serde_json::json!([{"by": {"column": 2}, "descending": true}]);
    assert_eq!(
        first(lines(&db, &works(columns, by_text))),
        ["5", "7", "9", "11"]
    );

    // The list of a row that is not there is nothing, not zero: Works 5 and 9 have no Hub.
    let siblings = serde_json::json!([{"field": "id"}, {
        "list": {"of": "hub.works"}, "read": {"measure": {"count": "id"}}
    }]);
    assert_eq!(
        lines(&db, &works(siblings, serde_json::json!([]))),
        ["5 -", "7 2", "9 -", "11 2"]
    );
}

#[test]
fn has_some_and_has_none_part_every_row() {
    let (_dir, db) = catalog();
    let count = |sql: &str| -> i64 { db.query_row(sql, [], |row| row.get(0)).unwrap() };
    for (entity, list, by_hand) in [
        (
            "work",
            "subjects",
            "SELECT count(DISTINCT work_id) FROM work_subjects",
        ),
        (
            "instance",
            "items",
            "SELECT count(DISTINCT instance_id) FROM items",
        ),
    ] {
        let some = serde_json::json!({"some": {"of": list}});
        let mut body = serde_json::json!({
            "version": 2, "entity": entity, "filter": some,
            "show": {"rows": {"columns": [{"field": "id"}]}}
        });
        let with = i64::try_from(lines(&db, &body).len()).unwrap();
        body["filter"] = serde_json::json!({ "not": some });
        let without = i64::try_from(lines(&db, &body).len()).unwrap();
        assert_eq!(with, count(by_hand), "{entity}");
        assert!(with > 0 && without > 0, "{entity}");
        let all = count(&format!("SELECT count(*) FROM {entity}s"));
        assert_eq!(with + without, all, "{entity}");
    }
}

#[test]
fn whatever_the_model_allows_runs() {
    let (_dir, mut db) = catalog();
    // A report reads a column with personal data only when it says so.
    let says = Arc::new(AtomicBool::new(false));
    let allowed = Arc::clone(&says);
    db.authorizer(Some(move |context: rusqlite::hooks::AuthContext<'_>| {
        if let AuthAction::Read {
            table_name,
            column_name,
        } = context.action
            && (PERSONAL_TABLES.iter())
                .any(|table| table.table == table_name && table.personal.contains(&column_name))
            && !allowed.load(Ordering::Relaxed)
        {
            return Authorization::Deny;
        }
        Authorization::Allow
    }))
    .unwrap();
    let mut state = 1_u64;
    let mut choice = move || {
        // Knuth's linear congruential generator: the same reports on every run.
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u16::try_from(state >> 48).unwrap()
    };
    let mut with_lines = 0;
    let mut with_patrons = 0;
    let mut crossed = 0;
    for _ in 0..2000 {
        let choices: Vec<_> = (0..80).map(|_| choice()).collect();
        for other in [false, true] {
            let drawn = any_report::draw(&choices, other);
            let report = definition::open(&drawn.body.to_string()).unwrap();
            let query = compile(&report, &drawn.answers).unwrap();
            says.store(!query.personal().is_empty(), Ordering::Relaxed);
            with_patrons += usize::from(says.load(Ordering::Relaxed));
            let lines = run(&db, &query);
            with_lines += usize::from(!lines.is_empty());
            if let Some(wide) = wide(&db, &report, &drawn.answers) {
                crossed += usize::from(cells_add_up(&report, &lines, &run(&db, &wide)));
            }
        }
    }
    assert!(with_lines > 1000, "{with_lines}");
    assert!(with_patrons > 100, "{with_patrons}");
    assert!(crossed > 50, "{crossed}");
}

#[test]
fn a_count_opens_as_many_rows_as_it_says() {
    let (_dir, db) = catalog();
    let mut state = 7_u64;
    let mut choice = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u16::try_from(state >> 48).unwrap()
    };
    let mut found = Opened::default();
    for _ in 0..6000 {
        let choices: Vec<_> = (0..80).map(|_| choice()).collect();
        let drawn = any_report::draw(&choices, false);
        found.every_number(&db, &drawn.body.to_string(), &drawn.answers);
    }
    assert!(found.numbers > 1000, "{}", found.numbers);
    assert!(found.totals > 50, "{}", found.totals);
    assert!(found.asked > 10, "{}", found.asked);
}

/// The reports of the acceptance corpus, the odd ones, and those of every template, which the
/// block editor opens too.
#[test]
fn a_count_of_a_grouped_report_of_the_corpus_opens_its_rows() {
    let (_dir, db) = catalog();
    let samples = include_str!("../../../../e2e/report-definitions.json");
    let samples: Vec<serde_json::Value> = serde_json::from_str(samples).unwrap();
    // Those of phase R4, over loans and accounts.
    let loans = |name: &str, open: &str, groups: &[&str], limit: Option<u32>| {
        let groups: Vec<_> = (groups.iter())
            .map(|field| serde_json::json!({ "field": field }))
            .collect();
        let mut definition = serde_json::json!({
            "version": 2, "entity": "loan",
            "filter": {"where": {"field": "open", "is": open}},
            "show": {"summary": {
                "groups": groups, "measures": [{"of": {"count": "id"}}],
                "order": [{"by": {"measure": {"count": "id"}}, "descending": true}]
            }}
        });
        if let Some(limit) = limit {
            definition["limit"] = limit.into();
        }
        serde_json::json!({"name": name, "definition": definition})
    };
    let work = ["item.instance.work.id", "item.instance.work.title"];
    let author = [&work[..], &["item.instance.work.primary_agent.heading"]].concat();
    let desk = [
        loans("C-08", "no", &work, None),
        loans("C-12", "no", &["patron.id", "patron.name"], Some(10)),
        loans("C-19", "no", &["issued_on", "issued_on.weekday"], None),
        loans("C-20", "yes", &work, Some(20)),
        loans("C-26", "yes", &author, Some(50)),
        serde_json::json!({"name": "C-22", "definition": {
            "version": 2, "entity": "account_line", "limit": 50,
            "show": {"summary": {
                "groups": [{"field": "patron.name"}],
                "measures": [{"of": {"sum": "owed"}}, {"of": {"count": "id"}}],
                "keep": {"where": {"field": {"sum": "owed"}, "is": {"more": {"amount": 0}}}}
            }}
        }}),
    ];
    let mut corpus = Opened::default();
    let mut reports = 0;
    for sample in samples.into_iter().chain(desk) {
        let of_corpus = sample["name"].as_str().unwrap().starts_with("C-");
        let text = sample["definition"].to_string();
        let report = definition::open(&text).unwrap();
        let answers: Vec<_> = (report.questions())
            .map(|(_, asked)| {
                vec![match asked.answer {
                    definition::Answer::Text => Given::Text("1".into()),
                    definition::Answer::Number => Given::Number(1),
                    definition::Answer::Day => Given::Day(jiff::civil::date(2026, 3, 1)),
                    definition::Answer::Amount => Given::Amount(elzevir_domain::catalog::Money(1)),
                }]
            })
            .collect();
        // The other samples are drawn, so how many numbers they have changes with the model.
        let mut others = Opened::default();
        let found = if of_corpus { &mut corpus } else { &mut others };
        reports += usize::from(found.every_number(&db, &text, &answers) && of_corpus);
    }
    assert_eq!(reports, 8);
    assert!(corpus.numbers > 10, "{}", corpus.numbers);
}

/// How many numbers opened their rows, all as many as each said.
#[derive(Default)]
struct Opened {
    numbers: usize,
    totals: usize,
    /// Those whose rows ask for what tells a patron.
    asked: usize,
}

impl Opened {
    /// Opens every count of a summary, and says whether the report is one.
    fn every_number(&mut self, db: &Connection, text: &str, answers: &[Vec<Given>]) -> bool {
        let report = definition::open(text).unwrap();
        let definition::Show::Summary(summary) = &report.definition().show else {
            return false;
        };
        if !behind::opens(&report) {
            return false;
        }
        let (query, heads) = match heads_of(db, &report, answers) {
            Some(heads) => (wide_with(&report, answers, &heads), heads),
            None => (compile(&report, answers).unwrap(), Vec::new()),
        };
        let asked = Ran {
            text,
            report: &report,
            answers,
            heads: &heads,
        };
        let lines = read(db, &query.lines(0, u64::MAX));
        let keys: Vec<Vec<_>> = (lines.iter())
            .map(|line| query.keys().iter().map(|&at| bound(&line[at])).collect())
            .collect();
        for (line, key) in lines.iter().zip(&keys) {
            self.line(db, &asked, std::slice::from_ref(key), line);
        }
        if query.totals() {
            let says = read(db, query.total()).remove(0);
            self.totals += 1;
            self.line(db, &asked, &keys, &says[1..]);
            if report.definition().limit.is_none() && summary.keep.is_none() {
                self.line(db, &asked, &[], &says[1..]);
            }
        }
        true
    }

    fn line(&mut self, db: &Connection, ran: &Ran<'_>, key: &[behind::Key], says: &[Value]) {
        let definition::Show::Summary(summary) = &ran.report.definition().show else {
            panic!("only a summary has numbers");
        };
        let unders = std::iter::once(None).chain(ran.heads.iter().map(Some));
        for (under, across) in unders.enumerate() {
            for (measure, of) in summary.measures.iter().enumerate() {
                let counts = matches!(
                    of.of,
                    definition::Measurement::Count(_) | definition::Measurement::Distinct(_)
                );
                let sum = matches!(of.of, definition::Measurement::Sum(_));
                let at = summary.groups.len() + under * summary.measures.len() + measure;
                let (true, Value::Integer(says)) = ((counts || sum) && !of.share, &says[at]) else {
                    continue;
                };
                let number = behind::Number {
                    lines: key,
                    across,
                    measure,
                };
                let every = BTreeSet::from(Permission::ALL);
                let rows = behind::behind(ran.text, number, &every).unwrap().unwrap();
                let written = serde_json::to_string(&rows.definition).unwrap();
                let list = definition::Definition::read(&written).unwrap();
                let answers = ran.answers(&list, &rows);
                let query = compile(&list, &answers).unwrap();
                let rows_found = i64::try_from(run(db, &query).len()).unwrap();
                let found = if sum {
                    let totals = read(db, query.total()).remove(0);
                    let total = totals.into_iter().skip(1).find_map(|total| match total {
                        Value::Integer(total) => Some(total),
                        _ => None,
                    });
                    total.unwrap()
                } else {
                    rows_found
                };
                assert_eq!(found, *says, "{}\n{written}", ran.text);
                self.asked += usize::from(!rows.answers.is_empty());
                self.numbers += usize::from(*says > 0);
            }
        }
    }
}

/// A summary that ran.
struct Ran<'a> {
    text: &'a str,
    report: &'a Checked,
    answers: &'a [Vec<Given>],
    heads: &'a [Option<Bound>],
}

impl Ran<'_> {
    /// The answers to what the rows of a number ask: those of the summary, and their own.
    fn answers(&self, list: &Checked, rows: &behind::Behind) -> Vec<Vec<Given>> {
        let given = |name: &str| {
            if let Some((_, own)) = rows.answers.iter().find(|(own, _)| own == name) {
                return own.clone();
            }
            let at = self
                .report
                .questions()
                .position(|(one, _)| one.name == name);
            self.answers[at.unwrap()].clone()
        };
        (list.questions())
            .map(|(question, _)| given(&question.name))
            .collect()
    }
}

fn bound(value: &Value) -> Option<Bound> {
    match value {
        Value::Null => None,
        Value::Integer(number) => Some(Bound::Integer(*number)),
        Value::Text(text) => Some(Bound::Text(text.clone())),
        other => panic!("{other:?} is no value of a group"),
    }
}

/// The report with its values across, when it has a field there.
fn wide(db: &Connection, report: &Checked, answers: &[Vec<Given>]) -> Option<Query> {
    let heads = heads_of(db, report, answers)?;
    Some(wide_with(report, answers, &heads))
}

fn heads_of(
    db: &Connection,
    report: &Checked,
    answers: &[Vec<Given>],
) -> Option<Vec<Option<Bound>>> {
    let query = compile(report, answers).unwrap();
    let heads = super::run::heads(db, &query.across()?.heads).unwrap();
    Some(heads.into_iter().map(|(value, _)| value).collect())
}

fn wide_with(report: &Checked, answers: &[Vec<Given>], heads: &[Option<Bound>]) -> Query {
    let access = Access {
        branches: &[BranchId(1)],
        permissions: &BTreeSet::from(Permission::ALL),
        funds: &[],
    };
    let filled = Filled {
        report,
        answers,
        today: jiff::civil::date(2026, 3, 15),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    reports::compiler::compile_across(filled, access, heads).unwrap()
}

/// Checks that a line is the same with values across, and that the counts under them come to
/// the count of the line. Says whether there was one to check.
fn cells_add_up(report: &Checked, plain: &[Vec<Value>], wide: &[Vec<Value>]) -> bool {
    let definition::Show::Summary(summary) = &report.definition().show else {
        panic!("only a summary has values across");
    };
    assert_eq!(plain.len(), wide.len());
    let (groups, measures) = (summary.groups.len(), summary.measures.len());
    let mut checked = false;
    for (plain, wide) in plain.iter().zip(wide) {
        let (whole, across) = wide.split_at(plain.len());
        assert_eq!(whole, plain);
        for (at, measure) in summary.measures.iter().enumerate() {
            if measure.share || !matches!(measure.of, definition::Measurement::Count(_)) {
                continue;
            }
            let count = |value: &Value| match value {
                Value::Integer(count) => *count,
                other => panic!("{other:?} is no count"),
            };
            let parts = across.iter().skip(at).step_by(measures).map(count);
            if !across.is_empty() {
                assert_eq!(parts.sum::<i64>(), count(&whole[groups + at]));
                checked = true;
            }
        }
    }
    checked
}

/// Works and Items as a library writes them.
fn shelves(db: &Connection) {
    db.execute_batch(
        "UPDATE works SET title = 'Ética', classification = '170' WHERE id = 5;
         UPDATE works SET title = '[Dom Casmurro]' WHERE id = 7;
         UPDATE works SET title = 'esperança do mar' WHERE id = 9;
         UPDATE works SET title = 'ETICA e política' WHERE id = 11;
         UPDATE items SET call_number = '869.3 A848d' WHERE id = 1;
         UPDATE items SET call_number = '869.12' WHERE id = 2;
         UPDATE items SET call_number = '100 Z' WHERE id = 4;
         UPDATE instances SET date = 'c1998' WHERE id = 1;
         UPDATE instances SET date = '[2001?]' WHERE id = 2;
         UPDATE instances SET date = 's.d.' WHERE id = 3;",
    )
    .unwrap();
}

fn passing(db: &Connection, entity: &str, field: &str, is: &serde_json::Value) -> Vec<Value> {
    let body = serde_json::json!({
        "version": 2, "entity": entity, "show": {"rows": {"columns": [{"field": "id"}]}},
        "filter": {"where": {"field": field, "is": is}}
    });
    first(db, &body, &[])
}

#[test]
fn a_text_is_found_without_its_accents() {
    let (_dir, db) = catalog();
    shelves(&db);
    let works = |is: serde_json::Value| passing(&db, "work", "title", &is);
    let begins = |with: &str| works(serde_json::json!({ "starts_with": text(with) }));
    assert_eq!(begins("etica"), ids(&[5, 11]));
    assert_eq!(begins("  ÉTICA  E "), ids(&[11]));
    assert_eq!(begins("Dom"), ids(&[]));
    let holds = |what: &str| works(serde_json::json!({ "contains": text(what) }));
    assert_eq!(holds("dom casmurro"), ids(&[7]));
    assert_eq!(holds("ESPERANCA"), ids(&[9]));
    // What some searches take for "anything" is itself here.
    assert_eq!(holds("%"), ids(&[]));
    // Equal stays exact, so a barcode or a title is compared as it is written.
    assert_eq!(works(serde_json::json!({"equal": text("etica")})), ids(&[]));
    // Nothing is in a text that is not there.
    let barcodes = |is| passing(&db, "item", "barcode", &is);
    let without = serde_json::json!({"contains": text("9")});
    assert_eq!(barcodes(without), ids(&[]));
}

#[test]
fn texts_follow_the_alphabet_and_call_numbers_the_shelf() {
    let (_dir, db) = catalog();
    shelves(&db);
    let sorted = |entity: &str, by: &str, descending: bool| {
        let body = serde_json::json!({
            "version": 2, "entity": entity, "show": {"rows": {
                "columns": [{"field": "id"}], "order": [{"by": by, "descending": descending}]
            }}
        });
        first(&db, &body, &[])
    };
    assert_eq!(sorted("work", "title", false), ids(&[7, 9, 5, 11]));
    assert_eq!(sorted("work", "title", true), ids(&[11, 5, 9, 7]));
    // As the inventory lists a shelf: 869.12 stands before 869.3.
    assert_eq!(sorted("item", "call_number", false), ids(&[3, 4, 2, 1]));
    let items = |is| passing(&db, "item", "call_number", &is);
    let range = |from: &str, to: &str| {
        let filter = serde_json::json!({"all": [
            {"where": {"field": "call_number", "is": {"at_least": text(from)}}},
            {"where": {"field": "call_number", "is": {"at_most": text(to)}}}
        ]});
        item_ids(&db, &filter)
    };
    assert_eq!(range("869", "869.2"), ids(&[2]));
    assert_eq!(range("869.12", "869.3 a848D"), ids(&[1, 2]));
    let before = serde_json::json!({"less": text("869")});
    assert_eq!(items(before), ids(&[4]));
    let works = serde_json::json!({"more": text("etica")});
    assert_eq!(passing(&db, "work", "title", &works), ids(&[11]));
}

#[test]
fn a_year_is_read_from_the_date_of_a_publication() {
    let (_dir, db) = catalog();
    shelves(&db);
    let body = serde_json::json!({
        "version": 2, "entity": "instance", "show": {"rows": {
            "columns": [{"field": "id"}, {"field": "publication_year"}]
        }}
    });
    assert_eq!(lines(&db, &body), ["1 1998", "2 2001", "3 -", "4 -"]);
    let year = |is| passing(&db, "instance", "publication_year", &is);
    let until = serde_json::json!({"at_most": {"number": 1998}});
    assert_eq!(year(until), ids(&[1]));
    assert_eq!(year("missing".into()), ids(&[3, 4]));
}

#[test]
fn a_field_is_read_in_the_absence_of_another() {
    let (_dir, db) = catalog();
    shelves(&db);
    let shelf = "call_number|instance.work.classification";
    let body = serde_json::json!({
        "version": 2, "entity": "item", "show": {"rows": {
            "columns": [{"field": "id"}, {"field": shelf}], "order": [{"by": shelf}]
        }}
    });
    let shown = ["4 100 Z", "3 170", "2 869.12", "1 869.3 A848d"];
    assert_eq!(lines(&db, &body), shown);
    let items = |field: &str, is| passing(&db, "item", field, &is);
    let range = serde_json::json!({"at_most": text("200")});
    assert_eq!(items(shelf, range), ids(&[3, 4]));
    let of_work = serde_json::json!({"contains": text("17")});
    assert_eq!(items(shelf, of_work), ids(&[3]));
    // The Item with neither, once the Work of the third has no classification.
    db.execute("UPDATE works SET classification = NULL", ())
        .unwrap();
    assert_eq!(items(shelf, "missing".into()), ids(&[3]));
    assert_eq!(items(shelf, "present".into()), ids(&[1, 2, 4]));
    // What is written and is not a day is still what is read, so nothing stands in for it.
    db.execute("UPDATE items SET last_seen = '2020-05-05' WHERE id = 3", ())
        .unwrap();
    let day = "acquired_on|last_seen";
    let until = serde_json::json!({"at_most": {"day": "2024-12-31"}});
    assert_eq!(items(day, until), ids(&[1, 3]));
    assert_eq!(items(day, "missing".into()), ids(&[]));
    let measured = serde_json::json!({
        "version": 2, "entity": "item", "show": {"summary": {"measures": [
            {"of": {"count": day}}, {"of": {"least": day}}, {"of": {"greatest": day}}
        ]}}
    });
    assert_eq!(lines(&db, &measured), ["4 2020-05-05 2025-01-01"]);
}

#[test]
fn a_day_is_counted_from_the_day_of_the_run() {
    let (_dir, db) = catalog();
    let since = |operand: serde_json::Value| {
        let report = serde_json::json!({
            "version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "id"}]}},
            "filter": {"where": {"field": "acquired_on", "is": {"at_least": operand}}}
        });
        let report = definition::open(&report.to_string()).unwrap();
        // A leap day, which most years and months have no match for.
        let filled = Filled {
            report: &report,
            answers: &[],
            today: jiff::civil::date(2024, 2, 29),
            funds: elzevir_domain::acquisitions::totals::FundValues::default(),
        };
        let access = Access {
            branches: &[],
            permissions: &BTreeSet::new(),
            funds: &[],
        };
        let lines = reports::compiler::compile(filled, access)
            .unwrap()
            .lines(0, 50);
        let Some(Bound::Text(day)) = lines.values.first() else {
            panic!("{lines:?}")
        };
        (day.clone(), read(&db, &lines).len())
    };
    let day = |day: &str, found| (day.to_owned(), found);
    assert_eq!(since(serde_json::json!({"today": 0})), day("2024-02-29", 2));
    assert_eq!(since(serde_json::json!({"today": 1})), day("2024-03-01", 1));
    assert_eq!(
        since(serde_json::json!({"today": -60})),
        day("2023-12-31", 2)
    );
    assert_eq!(since(serde_json::json!({"month": 0})), day("2024-02-01", 2));
    assert_eq!(
        since(serde_json::json!({"month": -2})),
        day("2023-12-01", 2)
    );
    assert_eq!(
        since(serde_json::json!({"month": 11})),
        day("2025-01-01", 1)
    );
    assert_eq!(since(serde_json::json!({"year": 0})), day("2024-01-01", 2));
    assert_eq!(since(serde_json::json!({"year": 1})), day("2025-01-01", 1));
}

/// How many Items were last seen in each of these parts.
fn seen_by(db: &Connection, parts: &[&str], filter: &serde_json::Value) -> Vec<String> {
    let groups: Vec<_> = (parts.iter())
        .map(|part| serde_json::json!({"field": format!("last_seen.{part}")}))
        .collect();
    let body = serde_json::json!({
        "version": 2, "entity": "item", "filter": filter,
        "show": {"summary": {"groups": groups, "measures": [{"of": {"count": "id"}}]}}
    });
    lines(db, &body)
}

#[test]
fn a_day_falls_in_its_year_month_week_and_weekday() {
    let (_dir, db) = catalog();
    let see = |days: [Option<&str>; 4]| {
        for (id, day) in (1..).zip(days) {
            db.execute("UPDATE items SET last_seen = ?2 WHERE id = ?1", (id, day))
                .unwrap();
        }
    };
    let all = serde_json::Value::Null;
    // A Saturday and the Sunday after it, over the turn of a year, a text that is no day,
    // and nothing.
    see([Some("2022-12-31"), Some("2023-01-01"), Some("2023"), None]);
    for (part, expected) in [
        ("year", ["- 2", "2022 1", "2023 1"]),
        ("month", ["- 2", "2022-12-01 1", "2023-01-01 1"]),
        ("week", ["- 2", "2022-12-25 1", "2023-01-01 1"]),
        ("month_of_year", ["- 2", "1 1", "12 1"]),
        ("day_of_month", ["- 2", "1 1", "31 1"]),
        ("weekday", ["- 2", "0 1", "6 1"]),
    ] {
        assert_eq!(seen_by(&db, &[part], &all), expected, "{part}");
    }
    // Two groups of one field, one inside the other.
    see([
        Some("2025-03-10"),
        Some("2025-04-07"),
        Some("2024-03-01"),
        Some("2025-03-31"),
    ]);
    assert_eq!(
        seen_by(&db, &["year", "month_of_year"], &all),
        ["2024 3 1", "2025 3 2", "2025 4 1"]
    );
    // Any day of a month stands for it, whatever the test.
    let month = |test: serde_json::Value| {
        let filter = is("last_seen.month", test);
        item_ids(&db, &filter)
    };
    let of = |day: &str| serde_json::json!({ "day": day });
    assert_eq!(
        month(serde_json::json!({"equal": of("2025-03-15")})),
        ids(&[1, 4])
    );
    assert_eq!(
        month(serde_json::json!({"one_of": [of("2025-03-15"), of("2024-03-31")]})),
        ids(&[1, 3, 4])
    );
    assert_eq!(
        month(serde_json::json!({"more": of("2025-03-01")})),
        ids(&[2])
    );
    assert_eq!(
        month(serde_json::json!({"at_most": of("2025-03-01")})),
        ids(&[1, 3, 4])
    );
    // Weekdays only: the three Mondays, and the Friday.
    let workdays = serde_json::json!({"one_of": [
        {"number": 1}, {"number": 2}, {"number": 3}, {"number": 4}, {"number": 5}
    ]});
    assert_eq!(
        seen_by(&db, &["weekday"], &is("last_seen.weekday", workdays)),
        ["1 3", "5 1"]
    );
}

#[test]
fn a_weekday_is_that_of_the_library_across_a_change_of_its_clock() {
    // The clocks of New York go from 2 to 3 in the morning of Sunday, 8 March 2026, and back
    // on Sunday, 1 November. Each moment is written as the library's clock shows it: whole by
    // a loan, and its day by an inventory.
    let (_dir, db) = catalog();
    db.execute_batch(
        "DELETE FROM loans; DELETE FROM returned_loans; DELETE FROM holds;
         DELETE FROM account_lines; DELETE FROM transfers; DELETE FROM items;",
    )
    .unwrap();
    let zone = jiff::tz::TimeZone::get("America/New_York").unwrap();
    let moments = [
        // 23:30 of Saturday, at five hours from UTC.
        "2026-03-08T04:30:00Z",
        // 23:30 of Sunday, at four hours: at five it would still be 22:30 of Sunday.
        "2026-03-09T03:30:00Z",
        // 00:30 of Monday, at four hours: at five it would be Sunday.
        "2026-03-09T04:30:00Z",
        // 00:30 of Sunday, still at four hours: at five it would be Saturday.
        "2026-11-01T04:30:00Z",
        // 23:30 of Sunday, at five hours: at four it would be Monday.
        "2026-11-02T04:30:00Z",
    ];
    for (id, moment) in (1_i64..).zip(moments) {
        let moment: jiff::Timestamp = moment.parse().unwrap();
        let there = moment.to_zoned(zone.clone());
        let day = there.date().to_string();
        db.execute(
            "INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id, last_seen)
             VALUES (?1, 1, 1, 1, 1, ?2)",
            (id, day),
        )
        .unwrap();
        db.execute(
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             VALUES (?1, 1, 1, ?2, ?2, 0)",
            (id, there.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()),
        )
        .unwrap();
    }
    let all = serde_json::Value::Null;
    assert_eq!(seen_by(&db, &["weekday"], &all), ["0 3", "1 1", "6 1"]);
    let lent = |part: &str| {
        let body = serde_json::json!({"version": 2, "entity": "loan", "show": {"summary": {
            "groups": [{"field": format!("issued_on.{part}")}],
            "measures": [{"of": {"count": "id"}}]
        }}});
        lines(&db, &body)
    };
    assert_eq!(lent("weekday"), ["0 3", "1 1", "6 1"]);
    assert_eq!(lent("month"), ["2026-03-01 3", "2026-11-01 2"]);
    // The Sunday of the change begins a week, and the Saturday before it ends another.
    assert_eq!(
        seen_by(&db, &["week"], &all),
        ["2026-03-01 1", "2026-03-08 2", "2026-11-01 2"]
    );
}

/// The steps of a query, as the database plans them.
fn plan(db: &Connection, body: &serde_json::Value) -> Vec<String> {
    let report = definition::open(&body.to_string()).unwrap();
    steps(db, compile(&report, &[]).unwrap().lines(0, 50))
}

fn steps(db: &Connection, mut statement: Statement) -> Vec<String> {
    statement.sql.insert_str(0, "EXPLAIN QUERY PLAN ");
    read(db, &statement)
        .into_iter()
        .map(|step| match step.into_iter().next_back() {
            Some(Value::Text(step)) => step,
            step => panic!("{step:?}"),
        })
        .collect()
}

/// What keeps the books of the partner libraries out of a report of the collection: their few
/// rows, read once from an index.
const OURS: [&str; 3] = [
    "LIST SUBQUERY 1",
    "SEARCH interlibrary_arrivals USING COVERING INDEX interlibrary_arrivals_by_item (item_id>?)",
    "CREATE BLOOM FILTER",
];

#[test]
fn each_text_rule_reads_its_own_table_once() {
    let (_dir, db) = catalog();
    let of_items = |filter: serde_json::Value, by: &str| {
        serde_json::json!({
            "version": 2, "entity": "item", "filter": filter, "show": {"rows": {
                "columns": [{"field": "instance.work.title"}], "order": [{"by": by}]
            }}
        })
    };
    let joined = [
        &["SCAN t1"][..],
        &OURS,
        &[
            "SEARCH t2 USING INTEGER PRIMARY KEY (rowid=?)",
            "SEARCH t3 USING INTEGER PRIMARY KEY (rowid=?)",
            "USE TEMP B-TREE FOR ORDER BY",
        ],
    ]
    .concat();
    let found = is("call_number", serde_json::json!({"contains": text("869")}));
    assert_eq!(plan(&db, &of_items(found, "call_number")), joined);
    let range = is("call_number", serde_json::json!({"at_least": text("869")}));
    assert_eq!(plan(&db, &of_items(range, "instance.work.title")), joined);
    // Beside a test an index answers, only the rows it finds are read.
    let one = is("barcode", serde_json::json!({"equal": text("B1")}));
    let found = is("call_number", serde_json::json!({"contains": text("869")}));
    let steps = plan(
        &db,
        &of_items(serde_json::json!({"all": [found, one]}), "id"),
    );
    assert!(steps[0].starts_with("SEARCH t1 USING INDEX"), "{steps:?}");
    let begins = is("title", serde_json::json!({"starts_with": text("e")}));
    let years = is(
        "publication_year",
        serde_json::json!({"more": {"number": 1990}}),
    );
    for (entity, filter) in [("work", begins), ("instance", years)] {
        let body = serde_json::json!({
            "version": 2, "entity": entity, "filter": filter,
            "show": {"rows": {"columns": [{"field": "id"}]}}
        });
        // By the key of the table, so a page stops when it is full.
        let steps = plan(&db, &body);
        assert_eq!(steps[0], "SCAN t1");
        assert!(
            !steps
                .iter()
                .any(|step| step.contains("SCAN i") || step.contains("ORDER BY")),
            "{steps:?}"
        );
    }
}

#[test]
fn values_across_read_the_rows_once_whatever_their_number() {
    let (_dir, db) = catalog();
    let body = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.id"}], "across": "main_class",
            "measures": [{"of": {"count": "id"}, "share": true}]
        }}
    });
    let report = definition::open(&body.to_string()).unwrap();
    let plan = |classes: &[i64]| {
        let heads: Vec<_> = classes
            .iter()
            .map(|class| Some(Bound::Integer(*class)))
            .collect();
        steps(&db, wide_with(&report, &[], &heads).lines(0, 20))
    };
    // Once for the rows and once for what a percentage is of.
    for classes in [&[800][..], &[0, 100, 200, 300, 400, 500, 800]] {
        let steps = plan(classes);
        let scans = steps
            .iter()
            .filter(|step| step.starts_with("SCAN t"))
            .count();
        assert_eq!(scans, 2, "{steps:#?}");
    }
}

#[test]
fn a_percentage_reads_the_whole_once_and_a_total_sorts_nothing() {
    let (_dir, db) = catalog();
    let body = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "instance.id"}],
            "measures": [{"of": {"count": "id"}, "share": true}], "totals": true
        }}
    });
    let whole = |steps: &[String]| {
        // Not "CORRELATED SCALAR SUBQUERY", which would read it for each line.
        let apart = steps
            .iter()
            .filter(|step| step.starts_with("SCALAR SUBQUERY"));
        assert_eq!(apart.count(), 1, "{steps:?}");
        assert!(
            !steps.iter().any(|step| step.contains("CORRELATED")),
            "{steps:?}"
        );
    };
    whole(&plan(&db, &body));
    let report = definition::open(&body.to_string()).unwrap();
    let total = compile(&report, &[]).unwrap().total().clone();
    whole(&steps(&db, total));

    let rows = serde_json::json!({
        "version": 2, "entity": "item",
        "show": {"rows": {
            "columns": [{"field": "price"}], "order": [{"by": "price"}], "totals": [1]
        }}
    });
    let report = definition::open(&rows.to_string()).unwrap();
    let total = compile(&report, &[]).unwrap().total().clone();
    assert_eq!(steps(&db, total), [&["SCAN t1"][..], &OURS].concat());
}
