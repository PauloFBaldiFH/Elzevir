// SPDX-License-Identifier: GPL-3.0-or-later
//! Statements over the relations of the report model (docs/specs/operations/reports.md,
//! "Relations for SQL"), run as the Studio runs them.

use std::ops::ControlFlow;
use std::time::Duration;

use elzevir_app::reports::compiler::{CompileError, Filled, Given, columns};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::model::{EntityId, Exposure};
use elzevir_app::reports::run::{self as app_run, DEADLINE, Piece};
use elzevir_app::reports::sql::{
    Asked, Filled as Answered, MAX_VALUE, Query, Question, SqlError, SqlPage, Takes, Wrong,
};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_data::personal_data::PERSONAL_TABLES;
use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::catalog::Money;
use jiff::civil::date;
use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use serde_json::json;

use super::sql::{accepts, page, visit};

/// Sees patrons, operates the desk and its holds, with the first branch granted.
const EAST: i64 = 7;
/// Operates the desk and its holds and does not see patrons, with the first branch granted.
const DESK: i64 = 8;
/// Writes SQL and has no branch, no desk, and no patron.
const CATALOG: i64 = 9;

/// The library of the tests of patrons, with an author, and three accounts that write SQL.
fn library() -> tempfile::TempDir {
    let (dir, db) = super::patron_tests::library();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (9, 'catalog', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (9, 'staff_interface'), (9, 'report_studio'), (9, 'report_sql'), (9, 'report_export'),
            (7, 'report_sql'), (7, 'cataloguing'), (7, 'holds'), (7, 'circulation_back_office'), (7, 'receive_issues'),
            (7, 'vendors'), (7, 'all_funds'), (7, 'all_orders'), (7, 'purchase_suggestions'), (7, 'course_reserves'), (7, 'interlibrary_view'), (7, 'article_copies'),
            (7, 'staff_accounts'),
            (8, 'report_sql'), (8, 'holds'), (8, 'circulation_back_office'), (8, 'receive_issues'),
            (8, 'all_funds'), (8, 'all_orders'), (8, 'purchase_suggestions'), (8, 'course_reserves'), (8, 'interlibrary_view'), (8, 'article_copies');
         INSERT INTO works (id, title) VALUES (2, 'Álgebra'), (3, 'Zebras');
         INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Fictional, Author'), (2, 2, 'Some Press');
         INSERT INTO contributions (work_id, position, agent_id, is_primary) VALUES
            (1, 0, 1, 1), (1, 1, 2, 0), (2, 0, 1, 1);
         INSERT INTO instances (id, work_id, title) VALUES (2, 2, 'Álgebra');
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id, withdrawn)
            VALUES (4, 2, 2, 1, 1, 1);",
    )
    .unwrap();
    dir
}

fn reader(dir: &tempfile::TempDir) -> Connection {
    crate::schema::open_reader(&dir.path().join("elzevir.db")).unwrap()
}

fn filled<'a>(query: &'a Query, answers: &'a [Vec<Given>]) -> Answered<'a> {
    Answered {
        query,
        answers,
        today: date(2024, 3, 15),
        funds: FundValues::default(),
    }
}

fn asked(query: &Query) -> Asked<'_> {
    Asked {
        filled: filled(query, &[]),
        skip: 0,
        most: 200,
    }
}

/// Runs it as a page and, where the account may export, as a file, which must say the same.
fn run(dir: &tempfile::TempDir, operator: i64, statement: &str) -> Result<SqlPage, SqlError> {
    answer(dir, operator, filled(&Query::plain(statement), &[]))
}

fn answer(
    dir: &tempfile::TempDir,
    operator: i64,
    filled: Answered<'_>,
) -> Result<SqlPage, SqlError> {
    let asked = Asked {
        filled,
        skip: 0,
        most: 200,
    };
    let read = page(reader(dir), StaffId(operator), asked, DEADLINE);
    let mut lines = Vec::new();
    let file = visit(
        reader(dir),
        StaffId(operator),
        filled,
        DEADLINE,
        &mut |piece| {
            match piece {
                Piece::Line(line) => lines.push(line),
                Piece::Heads(heads) => lines.push(heads),
            }
            ControlFlow::Continue(())
        },
    );
    match (&read, file) {
        (Ok(page), Ok(whole)) => {
            let mut same = vec![
                (page.headings.iter())
                    .map(|heading| Some(Cell::Text(heading.clone())))
                    .collect(),
            ];
            same.extend(page.lines.iter().cloned());
            assert_eq!((same, &page.personal), (lines, &whole.personal));
        }
        (Err(read), Err(file)) => assert_eq!(*read, file),
        (read, file) => panic!("{read:?}, {file:?}"),
    }
    read
}

/// Each line as its cells, `-` for one with no value.
fn lines(dir: &tempfile::TempDir, operator: i64, statement: &str) -> Vec<String> {
    let page = run(dir, operator, statement).unwrap_or_else(|error| panic!("{statement}: {error}"));
    cells(page)
}

fn cells(page: SqlPage) -> Vec<String> {
    assert_eq!(page.total, page.lines.len() as u64);
    (page.lines.into_iter())
        .map(|line| {
            (line.into_iter())
                .map(|cell| cell.map_or_else(|| "-".to_owned(), |cell| cell.to_string()))
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .collect()
}

fn wrong(dir: &tempfile::TempDir, statement: &str) -> Wrong {
    match run(dir, EAST, statement) {
        Err(SqlError::Wrong(flaw)) => flaw.what,
        other => panic!("{statement}: {other:?}"),
    }
}

#[test]
fn relations_of_the_catalog_join() {
    let dir = library();
    assert_eq!(
        lines(
            &dir,
            CATALOG,
            "SELECT i.barcode, w.title, a.heading, a.kind, b.name AS home
             FROM item i JOIN instance n ON n.id = i.instance JOIN work w ON w.id = n.work
             LEFT JOIN agent a ON a.id = w.primary_agent JOIN branch b ON b.id = i.home_branch
             WHERE i.withdrawn = 0 ORDER BY i.id DESC"
        ),
        [
            "A3 | Tides | Fictional, Author | Person | East",
            "A2 | Tides | Fictional, Author | Person | East",
            "A1 | Tides | Fictional, Author | Person | East",
        ]
    );
    // An Item with no barcode has none, and an Instance with no Item is still there.
    assert_eq!(
        lines(
            &dir,
            CATALOG,
            "SELECT w.title, count(i.id), count(i.barcode), sum(i.withdrawn)
             FROM work w LEFT JOIN instance n ON n.work = w.id LEFT JOIN item i ON i.instance = n.id
             GROUP BY w.id ORDER BY filed(w.title)"
        ),
        [
            "Álgebra | 1 | 0 | 1",
            "Tides | 3 | 3 | 0",
            "Zebras | 0 | 0 | -"
        ]
    );
}

#[test]
fn entries_of_a_list_have_their_record_and_their_place() {
    let dir = library();
    assert_eq!(
        lines(
            &dir,
            CATALOG,
            "WITH credited AS (SELECT work, count(*) AS many FROM contribution GROUP BY work)
             SELECT w.title, c.many, k.position, a.kind
             FROM credited c JOIN work w ON w.id = c.work JOIN contribution k ON k.work = w.id
             JOIN agent a ON a.id = k.agent WHERE c.many > 1 ORDER BY k.position"
        ),
        ["Tides | 2 | 0 | Person", "Tides | 2 | 1 | Organization"]
    );
}

#[test]
fn every_relation_of_the_model_can_be_read_whole() {
    let dir = library();
    // The list of sensitive data asks for a permission of its own.
    let db = Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (?1, 'sensitive_patron_data')",
        [EAST],
    )
    .unwrap();
    for entity in EntityId::ALL {
        let name = entity.entity().name;
        // An answer has fewer columns than some relations.
        for some in columns(entity).collect::<Vec<_>>().chunks(20) {
            let page = run(
                &dir,
                EAST,
                &format!("SELECT {} FROM {name}", some.join(", ")),
            )
            .unwrap();
            assert_eq!(page.headings, some, "{name}");
        }
        assert!(accepts(&format!("SELECT count(*) FROM {name}")), "{name}");
    }
}

#[test]
fn a_statement_reads_what_blocks_read() {
    let dir = library();
    for (entity, fields) in [
        ("item", ["id", "policy", "loan_count", "on_loan"].as_slice()),
        ("instance", &["id", "title", "item_count", "has_items"]),
        ("loan", &["id", "issued_on", "issued_at", "category"]),
        ("patron", &["id", "name", "enrolled_on", "open_loan_count"]),
        ("agent", &["id", "heading", "has_contributions"]),
    ] {
        let shown: Vec<_> = fields
            .iter()
            .map(|field| json!({ "field": field }))
            .collect();
        let body = json!({"version": 2, "entity": entity, "show": {"rows": {"columns": shown}}});
        let report = open(&body.to_string()).unwrap();
        let filled = Filled {
            report: &report,
            answers: &[],
            today: date(2024, 3, 15),
            funds: FundValues::default(),
        };
        let blocks = super::run::page(
            &mut reader(&dir),
            StaffId(EAST),
            app_run::Asked {
                filled,
                skip: 0,
                most: 200,
            },
            DEADLINE,
        )
        .unwrap();
        let statement = format!("SELECT {} FROM {entity} ORDER BY id", fields.join(", "));
        let sql = run(&dir, EAST, &statement).unwrap();
        assert!(sql.total > 0, "{entity}");
        assert_eq!(
            (sql.lines, sql.total),
            (blocks.lines, blocks.total),
            "{entity}"
        );
        assert_eq!(
            (sql.branches, sql.personal),
            (blocks.branches, blocks.personal)
        );
    }
}

#[test]
fn a_loan_is_of_the_granted_branches() {
    let dir = library();
    // The second branch lent one, which nobody here may count.
    assert_eq!(lines(&dir, EAST, "SELECT count(*) FROM loan"), ["3"]);
    let page = run(&dir, EAST, "SELECT count(*) FROM loan").unwrap();
    assert_eq!(page.branches, Some(vec!["East".to_owned()]));
    let page = run(&dir, EAST, "SELECT count(*) FROM item").unwrap();
    assert_eq!(page.branches, None);
    // No permission to work at the desk, no relation of loans.
    for statement in [
        "SELECT count(*) FROM loan",
        "SELECT i.id FROM item i LEFT JOIN loan l ON l.item = i.id",
        "SELECT (SELECT max(issued_on) FROM loan) FROM item",
    ] {
        assert_eq!(
            run(&dir, CATALOG, statement),
            Err(SqlError::Refused(CompileError::Closed {
                entity: "studio-entity-loan",
                permission: Permission::OperateDesk,
            })),
            "{statement}"
        );
    }
}

/// A movement has no key of its own, so no line is lost for being equal to another.
#[test]
fn every_movement_is_counted() {
    let dir = library();
    let checkouts = "SELECT count(*) FROM movement WHERE kind = 'checkout'";
    assert_eq!(
        lines(&dir, EAST, checkouts),
        lines(&dir, EAST, "SELECT count(*) FROM loan")
    );
    let listed = lines(&dir, EAST, "SELECT kind FROM movement");
    let counted = lines(&dir, EAST, "SELECT count(*) FROM movement");
    assert_eq!(counted, [listed.len().to_string()]);
}

#[test]
fn a_patron_comes_with_the_loan_only_when_it_is_asked_for() {
    let dir = library();
    // Eva is registered at the second branch.
    assert_eq!(
        lines(&dir, EAST, "SELECT id FROM patron ORDER BY id"),
        ["1", "3", "4"]
    );
    assert_eq!(
        lines(
            &dir,
            EAST,
            "SELECT l.id, p.name FROM loan l JOIN patron p ON p.id = l.patron ORDER BY l.id"
        ),
        ["20 | Fictional, Ada", "21 | Imaginary, Eva"]
    );
    assert_eq!(
        lines(
            &dir,
            EAST,
            "SELECT count(*) FROM patron, (SELECT count(*) FROM loan)"
        ),
        ["3"]
    );
}

#[test]
fn an_anonymized_patron_has_no_personal_value() {
    let dir = library();
    assert_eq!(
        lines(
            &dir,
            EAST,
            "SELECT id, name, surname, phone, card_number, anonymized FROM patron WHERE id = 4"
        ),
        ["4 | - | - | - | - | 1"]
    );
    assert_eq!(
        lines(
            &dir,
            EAST,
            "SELECT count(*) FROM patron WHERE surname = 'Leftover'"
        ),
        ["0"]
    );
}

#[test]
fn without_the_permission_a_patron_has_no_personal_column() {
    let dir = library();
    // What is not personal can still be counted, and joined to the loan.
    assert_eq!(
        lines(
            &dir,
            DESK,
            "SELECT category, count(*) FROM patron GROUP BY category"
        ),
        ["Adult | 2", "Child | 1"]
    );
    assert_eq!(
        lines(
            &dir,
            DESK,
            "SELECT l.id, p.category FROM loan l JOIN patron p ON p.id = l.patron ORDER BY l.id"
        ),
        ["20 | Adult", "21 | Child"]
    );
    let page = run(&dir, DESK, "SELECT * FROM patron ORDER BY id").unwrap();
    assert_eq!(page.personal, Vec::<&str>::new());
    assert!(
        !page
            .headings
            .iter()
            .any(|name| name == "name" || name == "phone")
    );

    for statement in [
        "SELECT phone FROM patron",
        "SELECT id FROM patron WHERE phone IS NOT NULL",
        "SELECT id FROM patron ORDER BY phone",
        "SELECT count(*) FROM patron GROUP BY phone",
        "SELECT p.id FROM loan l JOIN patron p ON p.id = l.patron AND p.phone > ''",
        "SELECT id FROM (SELECT id, phone FROM patron)",
        "WITH people AS (SELECT phone AS category FROM patron) SELECT count(*) FROM people",
        "SELECT (SELECT max(phone) FROM patron) FROM item",
        "SELECT id FROM item WHERE EXISTS (SELECT 1 FROM patron WHERE phone = barcode)",
        "SELECT category FROM patron UNION SELECT phone FROM patron",
        "SELECT \"phone\" FROM patron",
        "SELECT [phone] FROM patron",
    ] {
        assert_eq!(
            run(&dir, DESK, statement),
            Err(SqlError::Refused(CompileError::Forbidden {
                field: "patron-phone",
                permission: Permission::SeePatrons,
            })),
            "{statement}"
        );
    }
}

#[test]
fn every_personal_column_read_is_named() {
    let dir = library();
    for (statement, personal) in [
        ("SELECT id FROM patron", vec![]),
        ("SELECT name FROM patron", vec!["name"]),
        ("SELECT id FROM patron WHERE phone IS NULL", vec!["phone"]),
        (
            "SELECT count(*) FROM (SELECT surname, email FROM patron)",
            vec!["surname", "email"],
        ),
        (
            "WITH p AS (SELECT * FROM (SELECT id, address AS place FROM patron)) SELECT id FROM p",
            vec!["address"],
        ),
    ] {
        assert_eq!(
            run(&dir, EAST, statement).unwrap().personal,
            personal,
            "{statement}"
        );
    }
}

#[test]
fn the_day_is_that_of_the_library() {
    let dir = library();
    assert_eq!(
        lines(
            &dir,
            EAST,
            "SELECT :today, date(:today, '-1 month'), strftime('%Y', :today)"
        ),
        ["2024-03-15 | 2024-02-15 | 2024"]
    );
    assert_eq!(
        lines(
            &dir,
            EAST,
            "SELECT count(*) FROM loan WHERE open = 1 AND due_on > :today"
        ),
        ["2"]
    );
    // What a relation counts from the day counts from the same one.
    let late = "SELECT count(*), sum(overdue), count(nullif(days_overdue, 0)),
                       sum(days_overdue = julianday(:today) - julianday(due_on))
                FROM loan WHERE open = 1";
    let late = Query::plain(late);
    let filled = Answered {
        today: date(2031, 1, 1),
        ..filled(&late, &[])
    };
    let page = answer(&dir, EAST, filled).unwrap();
    assert_eq!(page.lines, [vec![Some(Cell::Integer(2)); 4]]);
    for clock in [
        "SELECT date('now')",
        "SELECT strftime('%Y', 'NOW')",
        "SELECT date()",
        "SELECT CURRENT_DATE",
        "SELECT current_timestamp",
        "SELECT julianday()",
        "SELECT strftime('%Y') FROM item",
    ] {
        assert_eq!(wrong(&dir, clock), Wrong::Clock, "{clock}");
    }
}

#[test]
fn only_one_statement_that_reads_the_relations_runs() {
    let dir = library();
    for statement in [
        "",
        "-- nothing",
        "DELETE FROM item",
        "INSERT INTO item (id) VALUES (9)",
        "UPDATE item SET barcode = 'x'",
        "CREATE TABLE t (a)",
        "CREATE TEMP TABLE t AS SELECT 1",
        "DROP TABLE item",
        "PRAGMA table_info(item)",
        "ATTACH 'x.db' AS x",
        "VACUUM INTO 'x.db'",
        "BEGIN",
        "EXPLAIN SELECT id FROM item",
        "EXPLAIN QUERY PLAN SELECT id FROM item",
        "SELECT 1; SELECT 2",
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i FROM n",
    ] {
        assert_eq!(wrong(&dir, statement), Wrong::NotOneRead, "{statement}");
        assert!(!accepts(statement), "{statement}");
    }
    for (statement, relation) in [
        ("SELECT * FROM items", "items"),
        ("SELECT * FROM patrons", "patrons"),
        ("SELECT * FROM sqlite_master", "sqlite_master"),
        ("SELECT * FROM sqlite_temp_schema", "sqlite_temp_master"),
        ("SELECT * FROM staff_accounts", "staff_accounts"),
        ("SELECT * FROM json_each('[1]')", "json_each"),
        (
            "SELECT * FROM pragma_table_info('item')",
            "pragma_table_info",
        ),
    ] {
        assert_eq!(
            wrong(&dir, statement),
            Wrong::Relation(relation.to_owned()),
            "{statement}"
        );
    }
    for (statement, function) in [
        ("SELECT load_extension('x')", "load_extension"),
        ("SELECT random() FROM item", "random"),
        ("SELECT randomblob(9)", "randomblob"),
        ("SELECT sqlite_version()", "sqlite_version"),
        ("SELECT readfile('/etc/passwd')", "readfile"),
        ("SELECT printf('%d', 1)", "printf"),
    ] {
        assert_eq!(
            wrong(&dir, statement),
            Wrong::Function(function.to_owned()),
            "{statement}"
        );
    }
}

#[test]
fn a_mistake_is_named_with_its_place() {
    let dir = library();
    for (statement, what, at) in [
        (
            "SELECT id\nFROM elsewhere",
            Wrong::Relation("elsewhere".to_owned()),
            Some(15),
        ),
        (
            "SELECT nowhere FROM item",
            Wrong::Column("nowhere".to_owned()),
            Some(7),
        ),
        // Between double quotes is a name, never a text.
        (
            "SELECT id FROM item WHERE barcode = \"A1\"",
            Wrong::Column("A1".to_owned()),
            Some(36),
        ),
        (
            "SELECT id FROM item, work",
            Wrong::Ambiguous("id".to_owned()),
            Some(7),
        ),
        (
            "SELECT id FORM item",
            Wrong::Syntax(Some("item".to_owned())),
            Some(15),
        ),
        ("SELECT id FROM", Wrong::Syntax(None), None),
        (
            "SELECT id FROM item WHERE id = :value",
            Wrong::Parameter(":value".to_owned()),
            None,
        ),
        (
            "SELECT id FROM item WHERE id = ?",
            Wrong::Parameter("?".to_owned()),
            None,
        ),
    ] {
        let Err(SqlError::Wrong(flaw)) = run(&dir, EAST, statement) else {
            panic!("{statement}")
        };
        assert_eq!((flaw.what, flaw.at), (what, at), "{statement}");
    }
    let long = format!("SELECT id FROM item WHERE barcode = '{}'", "x".repeat(4096));
    assert_eq!(wrong(&dir, &long), Wrong::Long);
    let deep = format!("SELECT {}1{}", "(1 + ".repeat(40), ")".repeat(40));
    assert_eq!(wrong(&dir, &deep), Wrong::Complex);
    assert_eq!(
        wrong(&dir, "SELECT a.*, b.* FROM item a, item b"),
        Wrong::Complex
    );
    assert_eq!(wrong(&dir, "SELECT CAST('a' AS BLOB)"), Wrong::Unshowable);
}

#[test]
fn a_run_over_a_limit_stops_and_says_which() {
    let dir = library();
    let endless = "SELECT count(*) FROM item a, item b, item c, item d, item e, item f, item g,
        item h, item i, item j, item k, item l, item m, item n, item o, item p, item q, item r";
    let limit = Duration::from_millis(200);
    assert_eq!(
        page(
            reader(&dir),
            StaffId(EAST),
            asked(&Query::plain(endless)),
            limit
        ),
        Err(SqlError::TooSlow {
            limit,
            copying: Vec::new(),
        })
    );
    // Each replacement makes the text many times longer.
    let heavy = format!(
        "SELECT {}'aaaaaaaaaa'{}",
        "replace(".repeat(6),
        ", 'a', 'aaaaaaaaaa')".repeat(6)
    );
    assert!(10_usize.pow(7) > MAX_VALUE as usize);
    assert_eq!(wrong(&dir, &heavy), Wrong::Heavy);
}

#[test]
fn an_account_without_the_grant_runs_nothing() {
    let dir = library();
    let db = Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute(
        "DELETE FROM staff_permissions WHERE staff_id = 9 AND permission = 'report_sql'",
        [],
    )
    .unwrap();
    assert_eq!(
        run(&dir, CATALOG, "SELECT id FROM item"),
        Err(SqlError::NotAllowed)
    );
    // The page is allowed and the file is not.
    db.execute(
        "DELETE FROM staff_permissions WHERE staff_id = 7 AND permission = 'report_export'",
        [],
    )
    .unwrap();
    assert!(
        page(
            reader(&dir),
            StaffId(EAST),
            asked(&Query::plain("SELECT id FROM item")),
            DEADLINE
        )
        .is_ok()
    );
    assert_eq!(
        visit(
            reader(&dir),
            StaffId(EAST),
            filled(&Query::plain("SELECT id FROM item"), &[]),
            DEADLINE,
            &mut |_| ControlFlow::Continue(())
        ),
        Err(SqlError::NotAllowed)
    );
}

#[test]
fn a_page_is_part_of_the_whole_answer() {
    let dir = library();
    let query = Query::plain("SELECT id FROM item ORDER BY id");
    let read = |skip, most| {
        let asked = Asked {
            skip,
            most,
            ..asked(&query)
        };
        let page = page(reader(&dir), StaffId(EAST), asked, DEADLINE).unwrap();
        (page.lines.len(), page.total)
    };
    assert_eq!(
        [read(0, 3), read(3, 3), read(9, 3)],
        [(3, 4), (1, 4), (0, 4)]
    );
}

/// A connection to the library that cannot read a personal column of a patron.
fn no_personal_column(dir: &tempfile::TempDir) -> Connection {
    let mut db = reader(dir);
    db.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Read {
            table_name,
            column_name,
        } if (PERSONAL_TABLES.iter())
            .any(|table| table.table == table_name && table.personal.contains(&column_name)) =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }))
    .unwrap();
    db
}

#[test]
fn a_personal_column_is_not_even_copied_unless_the_statement_reads_it() {
    let dir = library();
    let run = |operator, statement: &str| {
        let library = no_personal_column(&dir);
        page(
            library,
            StaffId(operator),
            asked(&Query::plain(statement)),
            DEADLINE,
        )
    };
    // What is sensitive is closed to both (patron-attributes.md, item 30).
    let sensitive = EntityId::PatronSensitiveValue;
    for operator in [EAST, DESK] {
        assert!(run(operator, "SELECT id FROM patron_sensitive_value").is_err());
    }
    // Everything else an account that does not see patrons can read.
    for entity in (EntityId::ALL.into_iter()).filter(|entity| *entity != sensitive) {
        let open = |column: &&str| {
            (entity.entity().field(column)).is_none_or(|field| field.exposure == Exposure::Open)
        };
        for some in (columns(entity).filter(open).collect::<Vec<_>>()).chunks(20) {
            let statement = format!("SELECT {} FROM {}", some.join(", "), entity.entity().name);
            for operator in [EAST, DESK] {
                run(operator, &statement).unwrap_or_else(|error| panic!("{statement}: {error}"));
            }
        }
    }
    let together =
        "SELECT p.id, p.category, count(l.id) FROM patron p LEFT JOIN loan l ON l.patron = p.id
        GROUP BY p.id";
    assert!(run(DESK, together).is_ok());
    // The connection of this test does refuse one that is read.
    assert!(matches!(
        run(EAST, "SELECT phone FROM patron"),
        Err(SqlError::Unavailable(_))
    ));
}

/// A query that asks these: name, what it takes, and whether it takes several.
fn asking(statement: &str, questions: &[(&str, Takes, bool)]) -> Query {
    let query = Query {
        statement: statement.into(),
        questions: (questions.iter().cloned())
            .map(|(name, answer, several)| Question {
                name: name.into(),
                title: None,
                answer,
                several,
            })
            .collect(),
    };
    query.check().unwrap();
    query
}

#[test]
fn an_answer_is_what_the_statement_compares_with() {
    let dir = library();
    let read = |query: &Query, answers: &[Vec<Given>]| {
        assert!(accepts(&query.write().unwrap()), "{}", query.statement);
        cells(answer(&dir, EAST, filled(query, answers)).unwrap())
    };
    let text = |text: &str| Given::Text(text.into());
    let one = asking(
        "SELECT id FROM item WHERE barcode = :code",
        &[("code", Takes::Text, false)],
    );
    assert_eq!(read(&one, &[vec![text("A2")]]), ["2"]);
    // It is a value and never a part of the statement.
    for hostile in [
        "A2' OR '1'='1",
        "A2'; DROP TABLE item; --",
        "x\" OR 1=1",
        ":today",
    ] {
        assert!(read(&one, &[vec![text(hostile)]]).is_empty(), "{hostile}");
    }
    let since = asking(
        "SELECT id, :least FROM loan WHERE issued_on >= :since AND :since <= :today ORDER BY id",
        &[
            ("least", Takes::Amount, false),
            ("since", Takes::Day, false),
        ],
    );
    let march = |day| {
        vec![
            vec![Given::Amount(Money(150))],
            vec![Given::Day(date(2024, 3, day))],
        ]
    };
    assert_eq!(read(&since, &march(1)), ["20 | 150", "21 | 150"]);
    assert!(read(&since, &march(11)).is_empty());
    let branch = asking(
        "SELECT count(*) FROM item WHERE home_branch = :branch",
        &[("branch", Takes::Choice("branch.id".into()), false)],
    );
    assert_eq!(read(&branch, &[vec![Given::Number(2)]]), ["1"]);
}

#[test]
fn several_answers_are_a_relation_of_the_statement() {
    let dir = library();
    let text = |text: &str| Given::Text(text.into());
    let read = |statement: &str, given: &[Given]| {
        let query = asking(statement, &[("codes", Takes::Text, true)]);
        assert!(accepts(&query.write().unwrap()), "{statement}");
        cells(answer(&dir, CATALOG, filled(&query, &[given.to_vec()])).unwrap())
    };
    let within = "SELECT id FROM item WHERE barcode IN codes ORDER BY id";
    assert_eq!(
        read(within, &[text("A3"), text("A1"), text("none")]),
        ["1", "3"]
    );
    assert!(read(within, &[text("A1') OR ('1'='1")]).is_empty());
    // The ones the library does not have are found the same way.
    assert_eq!(
        read(
            "SELECT c.value FROM codes c LEFT JOIN item i ON i.barcode = c.value
             WHERE i.id IS NULL",
            &[text("A1"), text("lost, 1")],
        ),
        ["lost, 1"]
    );
    assert_eq!(
        read("SELECT count(*) FROM codes", &[text("a"), text("a")]),
        ["2"]
    );
    // A name the language keeps for itself goes between double quotes.
    let order = asking(
        "SELECT id FROM item WHERE id IN \"order\"",
        &[("order", Takes::Number, true)],
    );
    let given = [vec![Given::Number(2)]];
    assert_eq!(
        cells(answer(&dir, CATALOG, filled(&order, &given)).unwrap()),
        ["2"]
    );
    let longest: Vec<_> = (0..10_000).map(|n| text(&format!("A{n}"))).collect();
    assert_eq!(read(within, &longest), ["1", "2", "3"]);
}

#[test]
fn a_question_and_the_statement_must_agree() {
    let dir = library();
    let refused = |statement: &str, several| {
        let query = asking(statement, &[("codes", Takes::Text, several)]);
        assert!(!accepts(&query.write().unwrap()), "{statement}");
        let given = [vec![Given::Text("A1".into())]];
        match answer(&dir, EAST, filled(&query, &given)) {
            Err(SqlError::Wrong(flaw)) => flaw.what,
            other => panic!("{statement}: {other:?}"),
        }
    };
    let unused = || Wrong::Unused("codes".into());
    assert_eq!(refused("SELECT id FROM item", false), unused());
    assert_eq!(refused("SELECT id AS codes FROM item", true), unused());
    // One is not read as several, nor the other way round.
    let relation = Wrong::Relation("codes".into());
    assert_eq!(
        refused("SELECT id FROM item WHERE barcode IN codes", false),
        relation
    );
    let parameter = Wrong::Parameter(":codes".into());
    assert_eq!(
        refused("SELECT id FROM item WHERE barcode = :codes", true),
        parameter
    );
    assert_eq!(
        refused("SELECT id FROM item WHERE barcode = $codes", false),
        Wrong::Parameter("$codes".into())
    );
    assert_eq!(
        refused("SELECT rowid FROM codes", true),
        Wrong::Relation("codes".into())
    );

    let query = asking(
        "SELECT id FROM item WHERE id = :one",
        &[("one", Takes::Number, false)],
    );
    for given in [vec![], vec![vec![]], vec![vec![Given::Text("1".into())]]] {
        assert!(matches!(
            answer(&dir, EAST, filled(&query, &given)),
            Err(SqlError::Refused(_))
        ));
    }
}
