// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's order lines written by the switch (docs/specs/acquisitions/orders.md, item 27),
//! with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::baskets::BasketCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::koha_verify::{Cause, OrderCause, OrderPart, baskets, order_lines};
use elzevir_app::order_lines::{LineCommand, LineMissing, LineOutput, LinesSwitched};
use elzevir_app::patrons::PatronCommand;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// Vendor 5 (switched) and 6 (not switched); basket 1 of vendor 5, closed; basket 2 of
/// vendor 5, open; basket 3 of vendor 6.
const BASKETS: &str = "
CREATE TABLE `aqbasket` (`basketno` int, `basketname` varchar(50), `note` longtext,
  `booksellernote` longtext, `contractnumber` int, `creationdate` date, `closedate` date,
  `booksellerid` int, `authorisedby` varchar(10), `booksellerinvoicenumber` longtext,
  `basketgroupid` int, `deliveryplace` varchar(10), `billingplace` varchar(10),
  `branch` varchar(10), `is_standing` tinyint(1), `create_items` varchar(20));
INSERT INTO `aqbasket` VALUES
  (1,'Livros 2027',NULL,NULL,NULL,'2027-01-10','2027-02-01',5,NULL,NULL,NULL,NULL,NULL,
   NULL,0,'ordering'),
  (2,'Aberta',NULL,NULL,NULL,'2027-03-01',NULL,5,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL),
  (3,'Outro fornecedor',NULL,NULL,NULL,'2027-03-01',NULL,6,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL);
";

/// Line 10 (staff `escola`, US dollars, Items 801 and 802) ordered for record 501; line 11
/// for record 502, cancelled, then moved as line 12 to the open basket, paying for
/// subscription 9; line 13 of a basket that did not come; 14 of a record, 15 of a fund
/// and 16 of a currency the library lacks; line 17 naming Item 803, which did not come.
const LINES: &str = "
CREATE TABLE `aqorders` (`ordernumber` int, `basketno` int, `biblionumber` int,
  `entrydate` date, `created_by` int, `budget_id` int, `currency` varchar(10),
  `quantity` smallint, `quantityreceived` smallint, `orderstatus` varchar(16),
  `listprice` decimal(28,6), `discount` float(6,4), `tax_rate_on_ordering` decimal(6,4),
  `tax_value_on_ordering` decimal(28,6), `rrp` decimal(13,2),
  `rrp_tax_excluded` decimal(28,6), `rrp_tax_included` decimal(28,6),
  `replacementprice` decimal(28,6), `ecost` decimal(13,2),
  `ecost_tax_excluded` decimal(28,6), `ecost_tax_included` decimal(28,6),
  `unitprice` decimal(28,6), `unitprice_tax_excluded` decimal(28,6),
  `unitprice_tax_included` decimal(28,6), `order_internalnote` longtext,
  `datecancellationprinted` date, `cancellationreason` mediumtext, `subscriptionid` int);
INSERT INTO `aqorders` VALUES
  (10,1,501,'2027-01-10',2,4,'USD',2,0,'ordered',20,10,0.05,2.571429,54,51.428571,54,60,
   48.6,46.285714,48.6,48.6,46.285714,48.6,'Sala infantil',NULL,NULL,NULL),
  (11,1,502,NULL,NULL,4,NULL,1,0,'cancelled',10,0,0,0,10,10,10,NULL,10,10,10,10,10,10,
   NULL,'2027-01-20','Esgotado',NULL),
  (12,2,502,'2027-01-21',NULL,4,NULL,1,0,'new',10,0,0,0,10,10,10,NULL,10,10,10,10,10,10,
   NULL,NULL,NULL,9),
  (13,3,501,'2027-01-21',NULL,4,NULL,1,0,'new',1,0,0,0,1,1,1,1,1,1,1,1,1,1,NULL,NULL,NULL,NULL),
  (14,1,999,'2027-01-21',NULL,4,NULL,1,0,'new',1,0,0,0,1,1,1,1,1,1,1,1,1,1,NULL,NULL,NULL,NULL),
  (15,1,501,'2027-01-21',NULL,99,NULL,1,0,'new',1,0,0,0,1,1,1,1,1,1,1,1,1,1,NULL,NULL,NULL,NULL),
  (16,1,501,'2027-01-21',NULL,4,'XYZ',1,0,'new',1,0,0,0,1,1,1,1,1,1,1,1,1,1,NULL,NULL,NULL,NULL),
  (17,1,501,'2027-01-21',NULL,4,NULL,1,1,'complete',1,0,0,0,1,1,1,1,1,1,1,1,1,1,NULL,NULL,
   NULL,NULL);
CREATE TABLE `aqorders_items` (`ordernumber` int, `itemnumber` int);
INSERT INTO `aqorders_items` VALUES (10,801),(10,802),(17,803);
CREATE TABLE `aqorders_transfers` (`ordernumber_from` int, `ordernumber_to` int,
  `timestamp` timestamp);
INSERT INTO `aqorders_transfers` VALUES (11,12,'2027-01-21 09:30:00');
";

fn the_plan() -> KohaPlan {
    plan(
        format!("{PATRONS}\n{BASKETS}\n{LINES}").as_bytes(),
        date(2027, 5, 1),
        &TimeZone::UTC,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// What the earlier steps of the switch leave: Koha's staff, vendor 5, its baskets,
/// records 501 and 502, Items 801 and 802, fund 4, the currency USD, subscription 9 of
/// record 502 and suggestion 77, ordered, of record 501.
fn institution(plan: &KohaPlan) -> (tempfile::TempDir, ElzevirStore, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    for batch in plan.batches() {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        );
    }
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::MigrateKoha(Box::new(
            plan.staff_accounts.clone(),
        ))),
    );
    let db = Connection::open(path).unwrap();
    seed(&db);
    let (baskets, _) = plan.baskets_batch();
    submit(
        &store,
        WriteCommand::Baskets(BasketCommand::MigrateKoha(Box::new(baskets))),
    );
    (dir, store, db)
}

fn seed(db: &Connection) {
    db.execute_batch(
        "INSERT INTO vendors (id, name, active, notes) VALUES (40, 'Livraria Fictícia', 1, '');
         INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (15, '5', 40);
         INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active'),
             ('USD', 'US$', 1, 0, 512345, 'offered');
         INSERT INTO koha_currencies (koha_name, code) VALUES ('USD', 'USD');
         INSERT INTO budgets (id, description, first_day, last_day, active, locked)
             VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
         INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
             VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone', NULL);
         INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (14, '4', 1);
         INSERT INTO works (id, title) VALUES (1, 'Atlas fictício'), (2, 'Revista fictícia');
         INSERT INTO instances (id, work_id, title)
             VALUES (10, 1, 'Atlas fictício'), (20, 2, 'Revista fictícia');
         INSERT INTO circulation_policies (id, name) VALUES (30, 'Empréstimo');
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
             SELECT n, 10, b.id, b.id, 30 FROM (SELECT 1 AS n UNION SELECT 2),
                 (SELECT id FROM branches ORDER BY id LIMIT 1) AS b;
         INSERT INTO item_origins (origin, system, external_id, item_id)
             VALUES ('dump', 'koha.itemnumber', '801', 1), ('dump', 'koha.itemnumber', '802', 2);
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             SELECT 3, 20, id, 7, 1, 1, 0, 0, 0, 0, 0, '2027-01-15', '2027-01-15'
             FROM branches ORDER BY id LIMIT 1;
         INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (12, '9', 3);
         INSERT INTO suggestions (id, title, instance_id, status, suggested_on)
             VALUES (5, 'Atlas fictício', 10, 'ordered', '2027-01-02');
         INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (11, '77', 5);",
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO import_identities (origin, entity, system, external_id, instance_id)
             VALUES ('dump', 'instance', 'koha.biblionumber', '501', 10),
                    ('dump', 'instance', 'koha.biblionumber', '502', 20);",
    )
    .unwrap();
}

fn switch(store: &ElzevirStore, plan: &KohaPlan) -> LinesSwitched {
    let (lines, _) = plan.order_lines_batch();
    match submit(
        store,
        WriteCommand::OrderLines(LineCommand::MigrateKoha(lines)),
    ) {
        WriteOutput::OrderLines(LineOutput::Switched(done)) => *done,
        other => panic!("expected the switched lines, got {other:?}"),
    }
}

/// The local id of Koha's line `koha`.
fn line(db: &Connection, koha: u64) -> i64 {
    db.query_row(
        "SELECT local_id FROM koha_keys WHERE kind = 28 AND koha_key = ?1",
        [koha.to_string()],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn lines_come_with_what_they_name_and_leave_out_what_did_not_come() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    let done = switch(&store, &plan);
    assert_eq!(done.lines, 4);
    assert_eq!(
        done.left,
        [
            (13, LineMissing::Basket),
            (14, LineMissing::Record),
            (15, LineMissing::Fund),
            (16, LineMissing::Currency),
        ]
    );
    assert_eq!((done.items, done.items_missing), (2, 1));
    assert_eq!((done.subscriptions, done.subscriptions_missing), (1, 0));
    assert_eq!((done.transfers, done.transfers_missing), (1, 0));
    assert_eq!((done.suggestions, done.staff_missing), (1, 0));
    let first: (
        String,
        i64,
        String,
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
        String,
        String,
    ) = db
        .query_row(
            "SELECT l.currency, l.rate, l.status, l.quantity, l.list_price, l.discount,
                    l.tax_rate, l.estimated_tax_excluded, l.tax_value, l.note, s.login
             FROM order_lines l JOIN staff_accounts s ON s.id = l.creator_id WHERE l.id = ?1",
            [line(&db, 10)],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        first,
        (
            "USD".to_owned(),
            512_345,
            "ordered".to_owned(),
            2,
            20_000_000,
            100_000,
            500,
            46_285_714,
            2_571_429,
            "Sala infantil".to_owned(),
            "escola".to_owned()
        )
    );
    let count = |sql: &str| -> i64 { db.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(
        count("SELECT count(*) FROM order_line_items"),
        2,
        "Items 801 and 802 are on line 10"
    );
    assert_eq!(
        count("SELECT line_id FROM order_line_suggestions WHERE suggestion_id = 5"),
        line(&db, 10)
    );
    assert_eq!(
        count("SELECT line_id FROM order_line_subscriptions WHERE subscription_id = 3"),
        line(&db, 12)
    );
    assert_eq!(
        count("SELECT received FROM order_lines WHERE status = 'complete'"),
        1
    );
}

#[test]
fn a_cancelled_line_keeps_its_day_and_reason_and_the_line_it_became() {
    let mut plan = the_plan();
    let row = plan.order_lines.iter_mut().find(|row| row.id == 11);
    row.unwrap().vendor_said = Some("Out of print Available: 20270301".to_owned());
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let cancelled: (String, String, String, Option<i64>) = db
        .query_row(
            "SELECT c.cancelled_on, c.reason, l.created_on, l.currency
             FROM order_line_cancellations c JOIN order_lines l ON l.id = c.line_id
             WHERE c.line_id = ?1",
            [line(&db, 11)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    // No creation day: the basket's.
    assert_eq!(
        cancelled,
        (
            "2027-01-20".to_owned(),
            "Esgotado".to_owned(),
            "2027-01-10".to_owned(),
            None
        )
    );
    // What the vendor had said stays in the words of Koha.
    let said: (String, String) = db
        .query_row(
            "SELECT action, said FROM order_line_vendor_says WHERE line_id = ?1",
            [line(&db, 11)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(said.0, "");
    assert_eq!(said.1, "Out of print Available: 20270301");
    let moved: (i64, String) = db
        .query_row(
            "SELECT to_line_id, transferred_on FROM order_line_transfers WHERE from_line_id = ?1",
            [line(&db, 11)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(moved, (line(&db, 12), "2027-01-21".to_owned()));
}

#[test]
fn switching_again_adds_nothing() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let again = switch(&store, &plan);
    assert_eq!((again.lines, again.lines_again), (0, 4));
    let count: i64 = db
        .query_row("SELECT count(*) FROM order_lines", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 4);
}

#[test]
fn verify_koha_finds_each_basket_and_line_or_says_why_not() {
    let plan = the_plan();
    let (_dir, store, _db) = institution(&plan);
    switch(&store, &plan);
    let found = store.koha_footprint().unwrap();
    let missing = |part| Cause::Order(OrderCause::Missing(part));
    let check = baskets(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (3, 2));
    assert_eq!(check.unexplained, []);
    assert_eq!(
        check.explained.get(&missing(OrderPart::Vendor)).unwrap(),
        &["3"]
    );
    let check = order_lines(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (8, 4));
    assert_eq!(check.unexplained, []);
    for (part, number) in [
        (OrderPart::Basket, "13"),
        (OrderPart::Record, "14"),
        (OrderPart::Fund, "15"),
        (OrderPart::Currency, "16"),
    ] {
        assert_eq!(check.explained.get(&missing(part)).unwrap(), &[number]);
    }
}

#[test]
fn verify_koha_names_a_column_changed_after_the_switch() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    db.execute(
        "UPDATE order_lines SET quantity = 5, unit = 1 WHERE id = ?1",
        [line(&db, 10)],
    )
    .unwrap();
    db.execute("DELETE FROM order_line_items WHERE item_id = 2", [])
        .unwrap();
    let check = order_lines(&plan, &store.koha_footprint().unwrap());
    let columns: Vec<String> = check
        .unexplained
        .iter()
        .map(|(number, what)| format!("{number} {what:?}"))
        .collect();
    assert_eq!(
        columns,
        [
            "10 Field(\"quantity\")",
            "10 Field(\"unitprice\")",
            "10 Field(\"aqorders_items\")"
        ]
    );
}
