// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library buys in a report (docs/specs/operations/reports.md, "Acquisitions in a
//! report"), run as the Studio runs it, against what the budget pages add up.

use elzevir_app::reports::compiler::{CompileError, Filled, Given};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::run::{Asked, DEADLINE, ReportPage, RunError};
use elzevir_app::reports::sql;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::{Balance, FundValues, PriceRounding, Totals};
use elzevir_domain::catalog::Money;
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::civil::date;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::patron_tests::{DESK, EAST, library, lines, rows};
use super::run::page;
use crate::order_line_funds::own_totals;

/// Every way a library sums its funds.
const EVERY_WAY: [FundValues; 4] = [
    ways(true, PriceRounding::Exact),
    ways(false, PriceRounding::Exact),
    ways(true, PriceRounding::NearestCent),
    ways(false, PriceRounding::NearestCent),
];

const fn ways(include_tax: bool, rounding: PriceRounding) -> FundValues {
    FundValues {
        include_tax,
        rounding,
    }
}

/// The first account uses funds and works with orders; the second only works with orders. Of the
/// four funds, the third is of one other account, and the last is of another budget. The lines
/// have each status, prices of a fraction of a cent, and one cancelled after it was received.
fn purchases() -> (tempfile::TempDir, Connection) {
    let (dir, db) = library();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (9, 'owner', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (7, 'funds'), (7, 'orders'), (7, 'purchase_suggestions'), (8, 'orders');
         INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Harbour Books', 1, 'Slow');
         INSERT INTO budgets (id, description, first_day, last_day, total, active, locked) VALUES
            (1, 'Year 2024', '2024-01-01', '2024-12-31', 900000000, 1, 0),
            (2, 'Year 2023', '2023-01-01', '2023-12-31', NULL, 0, 1);
         INSERT INTO funds (id, budget_id, parent_id, code, code_key, name, allocated, owner_id,
                            access) VALUES
            (1, 1, NULL, 'BOOKS', 'books', 'Books', 500000000, NULL, 'anyone'),
            (2, 1, 1, 'ATLAS', 'atlas', 'Atlases', 100000000, NULL, 'anyone'),
            (3, 1, NULL, 'CLOSED', 'closed', 'Of the owner', 100000000, 9, 'owner'),
            (4, 2, NULL, 'BOOKS', 'books', 'Books of last year', 100000000, NULL, 'anyone');
         INSERT INTO baskets (id, vendor_id, name, billing_branch_id, created_on, closed_on)
            VALUES (1, 1, 'March', 1, '2024-03-01', '2024-03-02');
         INSERT INTO invoices (id, vendor_id, number, number_key, shipped_on, shipping,
                               shipping_fund_id, closed_on) VALUES
            (1, 1, 'N-1', 'n-1', '2024-03-08', 7005000, 1, NULL),
            (2, 1, 'N-2', 'n-2', NULL, 2000000, 1, '2024-03-12'),
            (3, 1, 'N-3', 'n-3', NULL, NULL, NULL, NULL);
         INSERT INTO invoice_adjustments (invoice_id, amount, fund_id, encumber_while_open)
            VALUES (1, 3000000, 1, 1), (1, 500000, 1, 0), (2, -1250000, 1, 1),
                   (2, 40000, 2, 0), (3, 90000, NULL, 1);",
    )
    .unwrap();
    // The status, the copies ordered and received, the prices of one copy ordered and received,
    // with the tax and without it, the fund, and the invoice.
    let of_lines = [
        ("new", 2, 0, [10_005_000, 9_004_999], [0, 0], 1, None),
        ("ordered", 3, 0, [1_234_567, 1_111_111], [0, 0], 1, None),
        ("partial", 4, 1, [5_000_000, 4_000_000], [0, 0], 1, Some(1)),
        (
            "complete",
            2,
            2,
            [8_000_000, 7_000_000],
            [8_125_001, 7_004_999],
            1,
            Some(2),
        ),
        (
            "cancelled",
            5,
            2,
            [6_000_000, 6_000_000],
            [6_000_000, 6_000_000],
            1,
            None,
        ),
        ("ordered", 1, 0, [150_000_000, 150_000_000], [0, 0], 2, None),
        ("ordered", 1, 0, [33_330_000, 33_330_000], [0, 0], 3, None),
        (
            "complete",
            1,
            1,
            [2_000_000, 2_000_000],
            [2_000_000, 2_000_000],
            4,
            Some(1),
        ),
    ];
    for (id, (status, quantity, received, ordered, spent, fund, invoice)) in (1_i64..).zip(of_lines)
    {
        db.execute(
            "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received,
                rate, list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                estimated, unit, retail_tax_included, retail_tax_excluded,
                estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                unit_tax_excluded, tax_value, status, created_on)
             VALUES (?1, 1, 1, ?2, ?3, ?4, 10000, 1, ?5, 0, 0, ?5, ?5, ?5, ?7, ?5, ?6, ?5, ?6,
                     ?7, ?8, 0, ?9, '2024-03-01')",
            rusqlite::params![
                id, fund, quantity, received, ordered[0], ordered[1], spent[0], spent[1], status
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO order_line_receipts (line_id, received_on, invoice_id)
             VALUES (?1, iif(?2 IS NULL, NULL, '2024-03-10'), ?2)",
            rusqlite::params![id, invoice],
        )
        .unwrap();
    }
    db.execute_batch(
        "INSERT INTO order_line_cancellations (line_id, cancelled_on, reason)
            VALUES (5, '2024-03-11', 'Out of print');
         INSERT INTO order_line_claims (line_id, claimed_on)
            VALUES (2, '2024-03-05'), (2, '2024-03-09');
         INSERT INTO suggestions (id, patron_id, title, note, branch_id, status, suggested_on)
            VALUES (1, 2, 'Reefs', 'Please', 1, 'ordered', '2024-02-01'),
                   (2, NULL, 'Dunes', NULL, NULL, 'pending', '2024-02-02');
         INSERT INTO suggestion_costs (suggestion_id, total) VALUES (1, NULL);
         INSERT INTO order_line_suggestions (line_id, suggestion_id) VALUES (2, 1);",
    )
    .unwrap();
    (dir, db)
}

fn ask_by(
    values: FundValues,
    dir: &tempfile::TempDir,
    operator: i64,
    body: &Value,
    answers: &[Vec<Given>],
) -> Result<ReportPage, RunError> {
    let report = open(&body.to_string()).unwrap();
    let mut reader = crate::schema::open_reader(&dir.path().join("elzevir.db")).unwrap();
    let filled = Filled {
        report: &report,
        answers,
        today: date(2024, 3, 15),
        funds: values,
    };
    let asked = Asked {
        filled,
        skip: 0,
        most: 200,
    };
    page(&mut reader, StaffId(operator), asked, DEADLINE)
}

fn ask(dir: &tempfile::TempDir, operator: i64, body: &Value) -> Result<ReportPage, RunError> {
    ask_by(FundValues::default(), dir, operator, body, &[])
}

/// The amounts of a fund are those of the budget page, however the library sums them, and so is
/// the sum of its lines with what its invoices charge it.
#[test]
fn the_ordered_and_the_spent_of_a_fund_are_those_of_the_budget_page() {
    let (dir, db) = purchases();
    let of_funds = rows(
        "fund",
        &["id", "ordered_amount", "spent_amount", "available_amount"],
    );
    let mut different = std::collections::BTreeSet::new();
    for values in EVERY_WAY {
        let on_the_page = [(1, 500_000_000), (2, 100_000_000), (4, 100_000_000)].map(
            |(fund, allocated): (i64, i128)| {
                let own = own_totals(&db, FundId(fund), values, None).unwrap();
                let [ordered, spent] = [own.ordered, own.spent].map(Balance::millionths);
                let available = allocated - ordered - spent;
                format!("{fund} | {ordered} | {spent} | {available}")
            },
        );
        let read = ask_by(values, &dir, EAST, &of_funds, &[]).unwrap();
        assert_eq!(lines(read), on_the_page, "{values:?}");
        different.insert(on_the_page[0].clone());

        let of_lines = json!({
            "version": 2, "entity": "order_line",
            "show": {"summary": {
                "groups": [{"field": "fund.id"}],
                "measures": [{"of": {"sum": "ordered_amount"}}, {"of": {"sum": "spent_amount"}}]
            }},
            "filter": {"where": {"field": "fund.id", "is": {"equal": {"number": 1}}}}
        });
        let own = own_totals(&db, FundId(1), values, None).unwrap();
        // The invoices charge it one adjustment, two shipping costs, and one credit.
        let of_invoices = [3_000_000, 7_005_000 + 2_000_000 - 1_250_000];
        let [ordered, spent] = [
            own.ordered.millionths() - of_invoices[0],
            own.spent.millionths() - of_invoices[1],
        ];
        assert_eq!(
            lines(ask_by(values, &dir, EAST, &of_lines, &[]).unwrap()),
            [format!("1 | {ordered} | {spent}")]
        );
    }
    assert_eq!(different.len(), EVERY_WAY.len(), "each way gives its own");
}

/// The line of totals adds the prices as they are kept, with their fractions of a cent.
#[test]
fn the_total_of_the_funds_is_the_sum_of_those_of_the_budget_page() {
    let (dir, db) = purchases();
    let mut of_funds = rows("fund", &["id", "ordered_amount", "spent_amount"]);
    of_funds["show"]["rows"]["totals"] = json!([2, 3]);
    for values in EVERY_WAY {
        let sum = |of: fn(&Totals) -> Balance| -> i128 {
            [1, 2, 4]
                .map(|fund| of(&own_totals(&db, FundId(fund), values, None).unwrap()).millionths())
                .iter()
                .sum()
        };
        let read = ask_by(values, &dir, EAST, &of_funds, &[]).unwrap();
        let totals: Vec<_> = (read.totals.unwrap().iter().flatten())
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            totals,
            [sum(|own| own.ordered), sum(|own| own.spent)].map(|total| total.to_string()),
            "{values:?}"
        );
    }
}

/// A statement in SQL reads the funds the blocks read, summed in the way of the library.
#[test]
fn a_fund_in_sql_is_what_it_is_in_the_blocks() {
    let (dir, db) = purchases();
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (7, 'report_sql')",
        [],
    )
    .unwrap();
    let fields = ["id", "ordered_amount", "spent_amount", "available_amount"];
    let statement = format!("SELECT {} FROM fund ORDER BY id", fields.join(", "));
    let query = sql::Query::plain(&statement);
    for funds in EVERY_WAY {
        let blocks = ask_by(funds, &dir, EAST, &rows("fund", &fields), &[]).unwrap();
        let filled = sql::Filled {
            query: &query,
            answers: &[],
            today: date(2024, 3, 15),
            funds,
        };
        let asked = sql::Asked {
            filled,
            skip: 0,
            most: 200,
        };
        let reader = crate::schema::open_reader(&dir.path().join("elzevir.db")).unwrap();
        let read = super::sql::page(reader, StaffId(EAST), asked, DEADLINE).unwrap();
        assert_eq!(read.lines, blocks.lines, "{funds:?}");
    }
}

#[test]
fn a_fund_of_someone_else_is_not_in_the_report() {
    let (dir, db) = purchases();
    let funds = rows("fund", &["code", "budget.description", "parent.code"]);
    let mine = [
        "BOOKS | Year 2024 | -",
        "ATLAS | Year 2024 | BOOKS",
        "BOOKS | Year 2023 | -",
    ];
    assert_eq!(lines(ask(&dir, EAST, &funds).unwrap()), mine);
    // Its line is there, as on the order pages, and does not say whose money it is.
    let of_lines = rows("order_line", &["id", "fund.code", "fund.allocated_amount"]);
    let read = lines(ask(&dir, EAST, &of_lines).unwrap());
    assert_eq!(read[6], "7 | - | -");
    assert_eq!(read[5], "6 | ATLAS | 100000000");

    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (7, 'all_funds')",
        [],
    )
    .unwrap();
    assert_eq!(lines(ask(&dir, EAST, &funds).unwrap()).len(), 4);

    // Without a permission of the budget pages there is no fund to read.
    for entity in ["fund", "budget"] {
        let refused = ask(&dir, DESK, &rows(entity, &["id"])).unwrap_err();
        let RunError::Refused(CompileError::Closed { permission, .. }) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(permission, Permission::Budgets);
    }
    let through_a_line = ask(&dir, DESK, &rows("order_line", &["fund.code"]));
    assert!(matches!(
        through_a_line,
        Err(RunError::Refused(CompileError::Closed { .. }))
    ));
}

/// An amount is compared as it is shown, to the cent, and added up as it is kept.
#[test]
fn an_amount_is_compared_to_the_cent() {
    let (dir, _db) = purchases();
    let line = |is: Value| {
        let mut body = rows("order_line", &["id"]);
        body["filter"] = json!({"where": {"field": "estimated_with_tax", "is": is}});
        lines(ask(&dir, EAST, &body).unwrap())
    };
    // 1.234567 is shown as 1.23, and 10.005 as 10.01.
    assert_eq!(line(json!({"equal": {"amount": 123}})), ["2"]);
    assert_eq!(line(json!({"equal": {"amount": 1_001}})), ["1"]);
    assert_eq!(
        line(json!({"at_most": {"amount": 200}})),
        ["2", "8"],
        "2.00 is no more than 2.00"
    );
    // Three copies of 1.234567 are 3.70, not three times 1.23.
    let mut summary = json!({
        "version": 2, "entity": "order_line",
        "show": {"summary": {
            "groups": [{"field": "id"}],
            "measures": [{"of": {"sum": "ordered_amount"}}],
            "keep": {"where": {"field": {"sum": "ordered_amount"},
                               "is": {"equal": {"amount": 370}}}}
        }}
    });
    assert_eq!(lines(ask(&dir, EAST, &summary).unwrap()), ["2 | 3703701"]);
    summary["show"]["summary"]["keep"]["where"]["is"] = json!({"equal": {"amount": 369}});
    assert!(ask(&dir, EAST, &summary).unwrap().lines.is_empty());
}

#[test]
fn a_saved_report_of_the_funds_of_a_budget_still_runs() {
    let (dir, _db) = purchases();
    let old = json!({
        "version": 103,
        "columns": ["fund_code", "allocated_amount", "ordered_amount"],
        "filter": {"less": "allocated_amount"}
    });
    let answers = [vec![Given::Number(1)], vec![Given::Amount(Money(50_000))]];
    let read = ask_by(FundValues::default(), &dir, EAST, &old, &answers).unwrap();
    assert_eq!(lines(read), ["ATLAS | 100000000 | 150000000"]);
}

#[test]
fn a_line_has_its_basket_its_invoice_and_what_became_of_it() {
    let (dir, _db) = purchases();
    let columns = [
        "id",
        "status",
        "basket.name",
        "basket.vendor.name",
        "instance.title",
        "invoice.number",
        "received_on",
        "claims",
        "claimed_on",
        "cancelled_on",
        "cancel_reason",
    ];
    let read = lines(ask(&dir, EAST, &rows("order_line", &columns)).unwrap());
    let of = |status: LineStatus| status.code();
    let start = |id: u8, status: LineStatus| {
        format!("{id} | {} | March | Harbour Books | Tides", of(status))
    };
    assert_eq!(
        read[..5],
        [
            start(1, LineStatus::New) + " | - | - | 0 | - | - | -",
            start(2, LineStatus::Ordered) + " | - | - | 2 | 2024-03-09 | - | -",
            start(3, LineStatus::PartlyReceived) + " | N-1 | 2024-03-10 | 0 | - | - | -",
            start(4, LineStatus::Complete) + " | N-2 | 2024-03-10 | 0 | - | - | -",
            start(5, LineStatus::Cancelled) + " | - | - | 0 | - | 2024-03-11 | Out of print",
        ]
    );
    let baskets = [
        "name",
        "closed",
        "vendor.name",
        "billing_branch.name",
        "delivery_branch.name",
    ];
    assert_eq!(
        lines(ask(&dir, EAST, &rows("basket", &baskets)).unwrap()),
        ["March | 1 | Harbour Books | East | -"]
    );
    let invoices = [
        "number",
        "closed",
        "shipping",
        "shipping_fund.code",
        "adjustments",
        "line_count",
    ];
    assert_eq!(
        lines(ask(&dir, EAST, &rows("invoice", &invoices)).unwrap()),
        [
            "N-1 | 0 | 7005000 | BOOKS | 3500000 | 2",
            "N-2 | 1 | 2000000 | BOOKS | -1210000 | 1",
            "N-3 | 0 | - | - | 90000 | 0",
        ]
    );
}

#[test]
fn a_suggestion_leads_to_its_line_and_to_who_asked() {
    let (dir, db) = purchases();
    let columns = ["id", "title", "status", "branch.name", "order_line.id"];
    let known = [
        format!(
            "1 | Reefs | {} | East | 2",
            SuggestionStatus::Ordered.code()
        ),
        format!("2 | Dunes | {} | - | -", SuggestionStatus::Pending.code()),
    ];
    assert_eq!(
        lines(ask(&dir, EAST, &rows("suggestion", &columns)).unwrap()),
        known
    );
    // The patron is of the other branch, and whoever decides on the suggestion sees who asked.
    let asked = ask(&dir, EAST, &rows("suggestion", &["patron.name"])).unwrap();
    assert_eq!(asked.personal, ["name"]);
    assert_eq!(lines(asked), ["Imaginary, Eva", "-"]);
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (8, 'purchase_suggestions')",
        [],
    )
    .unwrap();
    let refused = ask(&dir, DESK, &rows("suggestion", &["patron.name"]));
    assert!(matches!(
        refused,
        Err(RunError::Refused(CompileError::Forbidden {
            permission: Permission::SeePatrons,
            ..
        }))
    ));
}

/// The name of a vendor is on orders, invoices, and subscriptions; what the staff wrote about
/// it is only for whoever keeps vendors.
#[test]
fn the_notes_about_a_vendor_need_their_permission() {
    let (dir, db) = purchases();
    let named = rows("vendor", &["name", "active"]);
    assert_eq!(
        lines(ask(&dir, DESK, &named).unwrap()),
        ["Harbour Books | 1"]
    );
    let notes = rows("vendor", &["notes"]);
    assert!(matches!(
        ask(&dir, DESK, &notes),
        Err(RunError::Refused(CompileError::Forbidden {
            permission: Permission::Vendors,
            ..
        }))
    ));
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (8, 'vendors')",
        [],
    )
    .unwrap();
    assert_eq!(lines(ask(&dir, DESK, &notes).unwrap()), ["Slow"]);
}
