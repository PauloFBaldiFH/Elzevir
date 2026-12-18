// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's claims of order lines written by the switch
//! (docs/specs/acquisitions/late-orders.md, item 15), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaOrderClaims, KohaPlan, plan};
use elzevir_app::koha_verify::{Cause, Unexplained, order_claims};
use elzevir_app::late_orders::{ClaimsSwitched, LateOrderCommand, LateOrderOutput, LateOrders};
use elzevir_app::order_lines::LineId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// Lines 1 and 2, of a closed basket, brought by the lines' switch as Koha's 10 and 11;
/// line 2 already has a claim made here.
fn library() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (40, 'Livraria Fictícia', 1, '');
             INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
             INSERT INTO works (id, title) VALUES (1, 'Atlas fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Atlas fictício');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on)
                 VALUES (1, 40, 'Livros 2027', '2027-01-10', '2027-02-01');
             INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received,
                 rate, list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                 estimated, unit, retail_tax_included, retail_tax_excluded,
                 estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                 unit_tax_excluded, tax_value, status, created_on)
                 SELECT n, 1, 10, 1, 1, 0, 100000, 1, 10000000, 0, 0, 10000000, 10000000,
                     10000000, 10000000, 10000000, 10000000, 10000000, 10000000, 10000000,
                     10000000, 0, 'ordered', '2027-01-10'
                 FROM (SELECT 1 AS n UNION SELECT 2);
             INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (28, '10', 1), (28, '11', 2);
             INSERT INTO order_line_claims (line_id, claimed_on) VALUES (2, '2027-03-01');",
        )
        .unwrap();
    (dir, store)
}

fn switch(store: &ElzevirStore, lines: Vec<KohaOrderClaims>) -> ClaimsSwitched {
    let answer = store
        .submit(WriteCommand::LateOrders(LateOrderCommand::MigrateKoha(
            lines,
        )))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::LateOrders(LateOrderOutput::Switched(done)) = answer else {
        panic!("expected the claims' switch, got {answer:?}")
    };
    done
}

fn claims_of(store: &ElzevirStore, line: i64) -> Vec<Date> {
    store.claims_of(LineId(line)).unwrap()
}

/// What the dump gives: line 10 claimed twice, line 11 once, and line 99, which the
/// lines' switch did not bring, once.
fn koha_plan() -> KohaPlan {
    let dump = "
CREATE TABLE `aqorders_claims` (`id` int, `ordernumber` int, `claimed_on` timestamp);
INSERT INTO `aqorders_claims` VALUES (1,10,'2027-02-20 17:45:00'),(2,11,'2027-02-21 08:00:00'),
  (3,10,'2027-02-10 09:00:00'),(4,99,'2027-02-22 10:00:00');
";
    plan(
        format!("{PATRONS}\n{dump}").as_bytes(),
        date(2027, 5, 1),
        &TimeZone::UTC,
    )
    .unwrap()
}

fn koha_claims() -> Vec<KohaOrderClaims> {
    koha_plan().order_claims.lines
}

#[test]
fn claims_come_for_lines_without_claims_once() {
    let (_dir, store) = library();
    let claims = koha_claims();
    assert_eq!(claims.len(), 3);
    let done = switch(&store, claims.clone());
    assert_eq!(
        done,
        ClaimsSwitched {
            claims: 2,
            lines: 1,
            lines_again: 1,
            missing: vec![99],
        }
    );
    assert_eq!(claims_of(&store, 1), [date(2027, 2, 10), date(2027, 2, 20)]);
    // Line 2 keeps the claim made here; Koha's is not added beside it.
    assert_eq!(claims_of(&store, 2), [date(2027, 3, 1)]);

    let again = switch(&store, claims);
    assert_eq!(
        again,
        ClaimsSwitched {
            claims: 0,
            lines: 0,
            lines_again: 2,
            missing: vec![99],
        }
    );
    assert_eq!(claims_of(&store, 1).len(), 2);
}

#[test]
fn a_switched_line_s_claims_go_with_it() {
    let (dir, store) = library();
    switch(&store, koha_claims());
    let db = Connection::open(dir.path().join("library.db")).unwrap();
    db.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM order_lines WHERE id = 1;")
        .unwrap();
    let left: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM order_line_claims WHERE line_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn verify_koha_compares_each_line_s_claims() {
    let (_dir, store) = library();
    let plan = koha_plan();
    switch(&store, plan.order_claims.lines.clone());
    let found = store.koha_footprint().unwrap();
    assert_eq!(
        found.order_claims.get("10"),
        Some(&vec![date(2027, 2, 10), date(2027, 2, 20)])
    );
    let check = order_claims(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (3, 2));
    assert_eq!(
        check.explained.get(&Cause::OrderLineLeftOut),
        Some(&vec!["99".to_owned()])
    );
    // Line 11 kept the claim made here, a day Koha does not have.
    assert_eq!(
        check.unexplained,
        vec![("11".to_owned(), Unexplained::Field("claimed_on"))]
    );
}
