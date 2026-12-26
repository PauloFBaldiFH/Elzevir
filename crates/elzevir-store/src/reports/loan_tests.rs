// SPDX-License-Identifier: GPL-3.0-or-later
//! Loans as rows of a report (docs/specs/operations/reports.md, "Loans in a report"), run as
//! the Studio runs them, against the tables that hold them.

use elzevir_app::reports::compiler::{CompileError, Filled, Given};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::run::{Asked, DEADLINE, ReportPage, RunError};
use elzevir_app::staff::{Permission, StaffId};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::run::page;

/// Lends and receives at the two branches granted to it.
pub(super) const BOTH: i64 = 7;
/// Has only the second branch.
pub(super) const WEST: i64 = 8;
/// Opens the Studio and not the desk.
pub(super) const CATALOGER: i64 = 9;

pub(super) struct Desk {
    dir: tempfile::TempDir,
    pub(super) db: Connection,
}

/// Item 1 is on loan and was lent before, item 2 came back at the other branch, item 3 went
/// out from the branch nobody is granted, item 4 was never lent, and the Item of the last
/// returned loan is gone. The clock went forward on 10 March: 23:30 was still the day before.
pub(super) fn desk() -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West'), (3, 'North');
         INSERT INTO staff_accounts (id, login, password_hash) VALUES
            (7, 'both', 'x'), (8, 'west', 'x'), (9, 'cataloger', 'x');
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, permission FROM staff_accounts,
                (SELECT 'staff_interface' AS permission UNION SELECT 'report_studio');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (7, 'operate_desk'), (8, 'operate_desk'), (9, 'cataloguing');
         INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (7, 1), (7, 2), (8, 2);
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adult', 12),
            (2, 'Child', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
            VALUES (1, 'P1', 'Fictional', 1, 2, '2024-01-01', '2030-01-01');
         INSERT INTO works (id, title) VALUES (1, 'Tides');
         INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Tides');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
            VALUES (1, 1, 'A1', 1, 1, 1), (2, 1, 'A2', 1, 2, 1), (3, 1, 'A3', 3, 3, 1),
                   (4, 1, 'A4', 1, 1, 1);
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site, renewals,
                            renewed_at, auto_renew) VALUES
            (20, 1, 1, 1, '2024-03-10T09:05:07-04:00[America/New_York]',
             '2024-03-24T23:59:00-04:00[America/New_York]', 0, 2,
             '2024-03-12T08:00:00-04:00[America/New_York]', 1),
            (21, 3, 1, 3, '2024-03-10T10:00:00-04:00[America/New_York]',
             '2024-03-10T18:00:00-04:00[America/New_York]', 1, 0, NULL, 0);
         INSERT INTO returned_loans (id, item_id, patron_id, branch_id, issued_at, due, on_site,
                returned_at, return_branch_id, renewals, category_id, loan_id, renewed_at) VALUES
            (1, 1, NULL, 1, '2024-03-09T23:30:00-05:00[America/New_York]',
             '2024-03-23T23:59:00-04:00[America/New_York]', 0,
             '2024-03-10T08:15:00-04:00[America/New_York]', 1, 0, 1, 12, NULL),
            (2, 2, 1, 1, '2024-02-01T14:00:00-05:00[America/New_York]',
             '2024-02-15T23:59:00-05:00[America/New_York]', 0,
             '2024-03-01T14:20:00-05:00[America/New_York]', 2, 1, 1, 13, NULL),
            (3, 99, NULL, 3, '2024-01-05T10:00:00-05:00[America/New_York]',
             '2024-01-19T23:59:00-05:00[America/New_York]', 0,
             '2024-01-06T10:00:00-05:00[America/New_York]', 2, 0, NULL, NULL, NULL);
         INSERT INTO loan_renewals (id, loan_id, item_id, branch_id, renewed_at, channel) VALUES
            (1, 20, 1, 1, '2024-03-11T08:00:00-04:00[America/New_York]', 4),
            (2, 20, 1, 2, '2024-03-12T08:00:00-04:00[America/New_York]', 1),
            (3, 13, 2, 1, '2024-02-10T14:00:00-05:00[America/New_York]', NULL),
            (4, 21, 3, 3, '2024-03-10T12:00:00-04:00[America/New_York]', 2);
         UPDATE loan_renewals SET counted_id = branch_id WHERE id <> 3;
         INSERT INTO local_uses (item_id, branch_id, used_at) VALUES
            (4, 2, '2024-03-10T23:30:00-04:00[America/New_York]'),
            (4, 3, '2024-03-10T09:00:00-04:00[America/New_York]');",
    )
    .unwrap();
    Desk { dir, db }
}

impl Desk {
    fn page(&self, operator: i64, body: &Value) -> Result<ReportPage, RunError> {
        self.answered(operator, &body.to_string(), &[])
    }

    pub(super) fn answered(
        &self,
        operator: i64,
        body: &str,
        answers: &[Vec<Given>],
    ) -> Result<ReportPage, RunError> {
        let report = open(body).unwrap();
        let mut reader = crate::schema::open_reader(&self.dir.path().join("elzevir.db")).unwrap();
        let filled = Filled {
            report: &report,
            answers,
            today: jiff::civil::date(2024, 3, 15),
            funds: elzevir_domain::acquisitions::totals::FundValues::default(),
        };
        let asked = Asked {
            filled,
            skip: 0,
            most: 200,
        };
        page(&mut reader, StaffId(operator), asked, DEADLINE)
    }

    /// Each line as its cells, `-` for one with no value.
    pub(super) fn lines(&self, operator: i64, body: &Value) -> Vec<String> {
        let page = self.page(operator, body).unwrap();
        assert_eq!(page.total, page.lines.len() as u64);
        page.lines
            .into_iter()
            .map(|line| {
                let cells = line
                    .into_iter()
                    .map(|cell| cell.map_or_else(|| "-".to_owned(), |cell| cell.to_string()));
                cells.collect::<Vec<_>>().join(" ")
            })
            .collect()
    }

    fn count(&self, sql: &str) -> String {
        let count: i64 = self.db.query_row(sql, [], |row| row.get(0)).unwrap();
        count.to_string()
    }
}

pub(super) fn rows(entity: &str, columns: &[&str], filter: Value) -> Value {
    let columns: Vec<_> = (columns.iter())
        .map(|field| json!({ "field": field }))
        .collect();
    let mut body = json!({"version": 2, "entity": entity, "show": {"rows": {"columns": columns}}});
    if !filter.is_null() {
        body["filter"] = filter;
    }
    body
}

fn is(field: &str, is: impl Into<Value>) -> Value {
    let is = is.into();
    json!({"where": {"field": field, "is": is}})
}

fn how_many(filter: Value) -> Value {
    let mut body = json!({
        "version": 2, "entity": "loan",
        "show": {"summary": {"measures": [{"of": {"count": "id"}}, {"of": {"distinct": "id"}}]}}
    });
    if !filter.is_null() {
        body["filter"] = filter;
    }
    body
}

#[test]
fn a_loan_is_one_row_open_or_returned() {
    let desk = desk();
    let columns = [
        "id",
        "open",
        "item.barcode",
        "issued_at",
        "due_on",
        "returned_at",
        "renewals",
        "auto_renew",
        "category",
        "branch.name",
        "return_branch.name",
    ];
    assert_eq!(
        desk.lines(BOTH, &rows("loan", &columns, Value::Null)),
        [
            // Brought from another system: it has no number, and its Item is gone.
            "-3 0 - 2024-01-05T10:00:00 2024-01-19 2024-01-06T10:00:00 0 - - North West",
            "12 0 A1 2024-03-09T23:30:00 2024-03-23 2024-03-10T08:15:00 0 - Adult East East",
            "13 0 A2 2024-02-01T14:00:00 2024-02-15 2024-03-01T14:20:00 1 - Adult East West",
            // The category of an open loan is the one the patron has now.
            "20 1 A1 2024-03-10T09:05:07 2024-03-24 - 2 1 Child East -",
        ]
    );
    // Coming back moves the loan to the other table, and the report still has it once.
    let before = desk.lines(BOTH, &how_many(Value::Null));
    let returned = "2024-03-14T10:00:00-04:00[America/New_York]"
        .parse()
        .unwrap();
    let end = crate::returns::LoanEnd {
        returned: &returned,
        now: &returned,
        branch: elzevir_domain::catalog::BranchId(2),
        policy: &elzevir_domain::policy::CirculationPolicy::koha_defaults(),
    };
    crate::returns::close_loan(&desk.db, 20, &end).unwrap();
    assert_eq!(desk.lines(BOTH, &how_many(Value::Null)), before);
    let back = rows(
        "loan",
        &["id", "open"],
        is("id", json!({"equal": {"number": 20}})),
    );
    assert_eq!(desk.lines(BOTH, &back), ["20 0"]);
}

#[test]
fn the_loans_of_a_period_are_those_of_the_tables() {
    let desk = desk();
    let period = |field: &str| {
        json!({"all": [
            is(field, json!({"at_least": {"day": "2024-03-01"}})),
            is(field, json!({"at_most": {"day": "2024-03-10"}}))
        ]})
    };
    let issued = desk.count(
        "SELECT (SELECT count(*) FROM loans WHERE branch_id IN (1, 2)
                 AND issued_at BETWEEN '2024-03-01' AND '2024-03-11')
              + (SELECT count(*) FROM returned_loans WHERE (branch_id IN (1, 2)
                 OR return_branch_id IN (1, 2)) AND issued_at BETWEEN '2024-03-01' AND '2024-03-11')",
    );
    assert_eq!(issued, "2");
    // The day and the moment are compared alike: a moment is compared by its day.
    for field in ["issued_on", "issued_at"] {
        let counted = desk.lines(BOTH, &how_many(period(field)));
        assert_eq!(counted, [format!("{issued} {issued}")], "{field}");
    }
    let returned = desk.lines(BOTH, &how_many(period("returned_at")));
    assert_eq!(returned, ["2 2"]);
    let day = is("returned_at", json!({"equal": {"day": "2024-03-10"}}));
    assert_eq!(desk.lines(BOTH, &rows("loan", &["id"], day)), ["12"]);
    let out = is("returned_on", "missing");
    assert_eq!(desk.lines(BOTH, &rows("loan", &["id"], out)), ["20"]);
}

#[test]
fn a_loan_has_the_day_and_the_hour_of_the_librarys_clock() {
    let desk = desk();
    let body = json!({
        "version": 2, "entity": "loan",
        "show": {"summary": {
            "groups": [{"field": "issued_on"}, {"field": "issued_hour"}],
            "measures": [{"of": {"count": "id"}}, {"of": {"greatest": "returned_at"}}]
        }},
        "filter": is("issued_on", json!({"at_least": {"month": 0}}))
    });
    assert_eq!(
        desk.lines(BOTH, &body),
        ["2024-03-09 23 1 2024-03-10T08:15:00", "2024-03-10 9 1 -"]
    );
}

#[test]
fn a_loan_is_of_the_branch_that_lent_it_and_of_the_one_that_received_it() {
    let desk = desk();
    let body = rows("loan", &["id"], Value::Null);
    let west = desk.page(WEST, &body).unwrap();
    assert_eq!(west.branches, Some(vec!["West".to_owned()]));
    assert_eq!(desk.lines(WEST, &body), ["-3", "13"]);
    // The loan of the third branch is in no report of theirs.
    let north = is("branch.name", json!({"equal": {"text": "North"}}));
    assert_eq!(desk.lines(BOTH, &rows("loan", &["id"], north)), ["-3"]);
    // Taken away, a branch counts from the next run.
    desk.db
        .execute("DELETE FROM report_branch_grants WHERE staff_id = 8", [])
        .unwrap();
    let none = desk.page(WEST, &body).unwrap();
    assert_eq!((none.total, none.branches), (0, Some(Vec::new())));
}

#[test]
fn without_the_desk_there_are_items_and_no_loans() {
    let desk = desk();
    // Whether each Item is on loan and how often it was lent, whatever the branch.
    let items = rows("item", &["barcode", "on_loan", "loan_count"], Value::Null);
    let shown = ["A1 1 2", "A2 0 1", "A3 1 1", "A4 0 0"];
    let page = desk.page(CATALOGER, &items).unwrap();
    assert_eq!(page.branches, None);
    assert_eq!(desk.lines(CATALOGER, &items), shown);
    assert_eq!(desk.lines(WEST, &items), shown);
    let never = json!({"not": {"some": {"of": "loans"}}});
    let since = |day: &str| {
        let since = is("issued_on", json!({"at_least": {"day": day}}));
        json!({"some": {"of": "loans", "where": since}})
    };
    for filter in [Value::Null, never.clone()] {
        let entity = if filter.is_null() { "loan" } else { "item" };
        assert_eq!(
            desk.page(CATALOGER, &rows(entity, &["id"], filter)),
            Err(RunError::Refused(CompileError::Closed {
                entity: "studio-entity-loan",
                permission: Permission::OperateDesk
            }))
        );
    }
    let barcodes = |filter| desk.lines(BOTH, &rows("item", &["barcode"], filter));
    // The list has the loans of the branches granted: the third Item was lent elsewhere.
    assert_eq!(barcodes(never), ["A3", "A4"]);
    assert_eq!(
        barcodes(is("loan_count", json!({"equal": {"number": 0}}))),
        ["A4"]
    );
    assert_eq!(barcodes(since("2024-03-01")), ["A1"]);
}

/// A column over the loans of each Item, which the database reads by Item in each table.
fn lent(of: &Value) -> Value {
    json!({"version": 2, "entity": "item", "show": {"rows": {"columns": [
        {"field": "barcode"},
        {"list": {"of": "loans"}, "read": {"measure": {"count": "id"}}},
        {"list": {"of": "loans"}, "read": of}
    ]}}})
}

#[test]
fn a_column_over_the_loans_of_an_item_reads_those_of_the_branches() {
    let desk = desk();
    let last = lent(&json!({"measure": {"greatest": "issued_on"}}));
    let shown = ["A1 2 2024-03-10", "A2 1 2024-02-01", "A3 0 -", "A4 0 -"];
    assert_eq!(desk.lines(BOTH, &last), shown);
    let refused = desk.page(CATALOGER, &last).unwrap_err();
    assert!(
        matches!(refused, RunError::Refused(CompileError::Closed { .. })),
        "{refused:?}"
    );
}

/// The steps of a report over the loans, as the database plans them.
fn plan(desk: &Desk, body: &Value) -> Vec<String> {
    use elzevir_app::reports::compiler::{Access, Bound, compile};

    super::run::lend(&desk.db).unwrap();
    let report = open(&body.to_string()).unwrap();
    let filled = Filled {
        report: &report,
        answers: &[],
        today: jiff::civil::date(2024, 3, 15),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    let access = Access {
        branches: &[elzevir_domain::catalog::BranchId(1)],
        permissions: &std::collections::BTreeSet::from([Permission::OperateDesk]),
        funds: &[],
    };
    let page = compile(filled, access).unwrap().lines(0, 50);
    let values = page.values.into_iter().map(|value| match value {
        Bound::Integer(number) => rusqlite::types::Value::Integer(number),
        Bound::Text(text) => rusqlite::types::Value::Text(text),
    });
    let mut steps = desk
        .db
        .prepare(&format!("EXPLAIN QUERY PLAN {}", page.sql))
        .unwrap();
    steps
        .query_map(rusqlite::params_from_iter(values), |row| row.get(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The days a loan is late take the day of the library: the lines sort by them, and what the
/// columns come to has no order.
#[test]
fn what_columns_come_to_does_not_ask_what_only_the_order_reads() {
    let desk = desk();
    let mut body = rows("loan", &["renewals"], Value::Null);
    body["show"]["rows"]["totals"] = json!([1]);
    let without = desk.page(BOTH, &body).unwrap();
    assert!(without.totals.is_some());
    body["show"]["rows"]["order"] = json!([{"by": "days_overdue", "descending": true}]);
    let page = desk.page(BOTH, &body).unwrap();
    assert_eq!((page.total, page.totals), (without.total, without.totals));
}

#[test]
fn each_table_of_loans_is_read_once_and_from_its_index() {
    let desk = desk();
    let reads = |body: &Value| {
        let steps = plan(&desk, body);
        // An index built for one run would read every loan again.
        assert!(
            !steps.iter().any(|step| step.contains("AUTOMATIC")),
            "{steps:?}"
        );
        let tables = ["loans", "returned_loans"];
        steps
            .into_iter()
            .filter(|step| step.split(' ').any(|word| tables.contains(&word)))
            .collect::<Vec<_>>()
    };
    let columns = [
        "item.instance.work.title",
        "branch.name",
        "return_branch.name",
    ];
    let everything = rows("loan", &columns, Value::Null);
    assert_eq!(reads(&everything), ["SCAN loans", "SCAN returned_loans"]);
    let of_item = [
        "SEARCH loans USING INDEX sqlite_autoindex_loans_1 (item_id=?)",
        "SEARCH returned_loans USING INDEX returned_loans_by_item (item_id=?)",
    ];
    let since = is("issued_on", json!({"at_least": {"day": "2024-03-01"}}));
    let period = rows("loan", &columns, since.clone());
    let of_day = [
        "SEARCH loans USING INDEX loans_by_issue_day (<expr>>?)",
        "SEARCH returned_loans USING INDEX returned_loans_by_issue_day (<expr>>?)",
    ];
    assert_eq!(reads(&period), of_day);
    // A moment is compared by its day, so it is found the same way.
    let at = is("issued_at", json!({"at_least": {"day": "2024-03-01"}}));
    assert_eq!(reads(&rows("loan", &columns, at.clone())), of_day);
    assert_eq!(reads(&how_many(at)), of_day);
    let some = json!({"some": {"of": "loans", "where": since}});
    assert_eq!(reads(&rows("item", &["id"], some)), of_item);
    let joined = lent(&json!({"joined": "branch.name"}));
    assert_eq!(reads(&joined), [of_item, of_item].concat());
}

fn movements(filter: Value) -> Value {
    let columns = [
        "happened_at",
        "kind",
        "branch.name",
        "item.barcode",
        "category",
        "on_site",
        "renewed_by",
    ];
    let mut body = rows("movement", &columns, filter);
    body["show"]["rows"]["order"] = json!([{"by": "happened_at"}]);
    body
}

#[test]
fn a_loan_is_a_movement_when_it_is_made_renewed_and_returned() {
    let desk = desk();
    assert_eq!(
        desk.lines(BOTH, &movements(Value::Null)),
        [
            // Lent by the branch nobody is granted, and received here.
            "2024-01-06T10:00:00 2 West - - 0 -",
            "2024-02-01T14:00:00 1 East A2 Adult 0 -",
            // Counted for no branch, and read where the Item was lent.
            "2024-02-10T14:00:00 3 - A2 Adult - -",
            "2024-03-01T14:20:00 2 West A2 Adult 0 -",
            "2024-03-09T23:30:00 1 East A1 Adult 0 -",
            "2024-03-10T08:15:00 2 East A1 Adult 0 -",
            "2024-03-10T09:05:07 1 East A1 Child 0 -",
            "2024-03-10T23:30:00 4 West A4 - - -",
            "2024-03-11T08:00:00 3 East A1 Child - 4",
            "2024-03-12T08:00:00 3 West A1 Child - 1",
        ]
    );
    // The other branch sees what happened there, whoever lent the Item.
    assert_eq!(desk.lines(WEST, &movements(Value::Null)).len(), 4);
    let refused = desk.page(CATALOGER, &movements(Value::Null));
    assert!(matches!(
        refused,
        Err(RunError::Refused(CompileError::Closed {
            permission: Permission::OperateDesk,
            ..
        }))
    ));
}

#[test]
fn the_movements_of_a_period_are_the_circulation_totals() {
    let desk = desk();
    let mut totals = desk.db.prepare(super::CIRCULATION).unwrap();
    let period = ("2024-03-01", "2024-03-10", None::<i64>, BOTH);
    let of_kind = |kind: usize, count: i64| (count > 0).then_some((kind, count));
    let mut expected = Vec::new();
    let mut lines = totals.query(period).unwrap();
    while let Some(line) = lines.next().unwrap() {
        let branch: String = line.get(1).unwrap();
        for (kind, column) in [(1, 3), (2, 4), (4, 5)] {
            let counted = of_kind(kind, line.get(column).unwrap());
            expected.extend(counted.map(|(kind, count)| format!("{branch} {kind} {count}")));
        }
    }
    let body = json!({
        "version": 2, "entity": "movement",
        "show": {"summary": {
            "groups": [{"field": "branch.name"}, {"field": "kind"}],
            "measures": [{"of": {"count": "kind"}}]
        }},
        "filter": {"all": [
            is("happened_on", json!({"at_least": {"day": "2024-03-01"}})),
            is("happened_on", json!({"at_most": {"day": "2024-03-10"}}))
        ]}
    });
    assert_eq!(expected, ["East 1 2", "East 2 1", "West 2 1", "West 4 1"]);
    assert_eq!(desk.lines(BOTH, &body), expected);
}

#[test]
fn the_movements_of_a_period_are_found_by_its_days() {
    let desk = desk();
    let since = is("happened_on", json!({"at_least": {"day": "2024-03-01"}}));
    let steps = plan(&desk, &movements(since));
    let through = |index: &str| steps.iter().any(|step| step.contains(index));
    for index in [
        "loans_by_issue_day",
        "returned_loans_by_issue_day",
        "returned_loans_by_local_day",
        "loan_renewals_by_day",
        "local_uses_by_local_day",
    ] {
        assert!(through(index), "{index}\n{steps:#?}");
    }
    assert!(!through("AUTOMATIC"), "{steps:#?}");
}
