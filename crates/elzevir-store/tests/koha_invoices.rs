// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's invoices and adjustments written by the switch
//! (docs/specs/acquisitions/receiving.md, item 21), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::invoices::{InvoiceCommand, InvoiceOutput, InvoiceSwitched, ReceiptsSwitched};
use elzevir_app::koha_migration::{KohaInvoicesBatch, plan};
use elzevir_app::koha_verify::{self, Cause, Unexplained};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

/// Vendor 2 and fund 7 came in earlier steps; vendor 5 and fund 8 did not. Invoice 1 is
/// open with two adjustments, invoice 3 closed with its shipping on the missing fund,
/// invoice 4 of the missing vendor.
const DUMP: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200));
INSERT INTO `authorised_values` VALUES
  (1,'ADJ_REASON','DESC','Desconto posterior'),
  (2,'ADJ_REASON','TAXA','Taxa bancária');
CREATE TABLE `aqinvoices` (`invoiceid` int, `invoicenumber` longtext, `booksellerid` int,
  `shipmentdate` date, `billingdate` date, `closedate` date, `shipmentcost` decimal(28,6),
  `shipmentcost_budgetid` int, `message_id` int);
INSERT INTO `aqinvoices` VALUES
  (1,'NF-12',2,'2027-01-04','2027-01-06',NULL,'12.345000',7,NULL),
  (3,'NF 3',2,'2027-01-05',NULL,'2027-01-20','4.000000',8,NULL),
  (4,'NF 4',5,NULL,NULL,NULL,NULL,NULL,NULL);
CREATE TABLE `aqinvoice_adjustments` (`adjustment_id` int, `invoiceid` int,
  `adjustment` decimal(28,6), `reason` varchar(80), `note` mediumtext, `budget_id` int,
  `encumber_open` smallint(1));
INSERT INTO `aqinvoice_adjustments` VALUES
  (11,1,'-5.500000','DESC','Desconto da editora',7,1),
  (12,1,'2.000000','TAXA',NULL,8,0),
  (13,4,'1.000000',NULL,NULL,NULL,1);
";

fn batch(dump: &str) -> KohaInvoicesBatch {
    plan(dump.as_bytes(), date(2027, 2, 1), &TimeZone::UTC)
        .unwrap()
        .invoices_batch()
        .0
}

fn library() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (40, 'Livraria Beta', 1, '');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (70, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');
             INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (15, '2', 40), (14, '7', 70);",
        )
        .unwrap();
    (dir, store)
}

fn switch(store: &ElzevirStore, batch: &KohaInvoicesBatch) -> (usize, Vec<InvoiceSwitched>) {
    let submit = |command| match store
        .submit(WriteCommand::Invoices(command))
        .unwrap()
        .wait()
    {
        Ok(WriteOutput::Invoices(output)) => output,
        other => panic!("expected an invoice output, got {other:?}"),
    };
    let InvoiceOutput::ReasonsSwitched(reasons) =
        submit(InvoiceCommand::MigrateKohaReasons(batch.reasons.clone()))
    else {
        panic!("expected the reasons")
    };
    let switched = batch
        .invoices
        .iter()
        .map(
            |invoice| match submit(InvoiceCommand::MigrateKoha(Box::new(invoice.clone()))) {
                InvoiceOutput::Switched(switched) => switched,
                other => panic!("expected a switched invoice, got {other:?}"),
            },
        )
        .collect();
    (reasons, switched)
}

fn rows(dir: &tempfile::TempDir, sql: &str) -> Vec<String> {
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut statement = connection.prepare(sql).unwrap();
    let columns = statement.column_count();
    statement
        .query_map([], |row| {
            Ok((0..columns)
                .map(|at| {
                    row.get::<_, rusqlite::types::Value>(at)
                        .map(|value| format!("{value:?}"))
                })
                .collect::<Result<Vec<_>, _>>()?
                .join("|"))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn invoices_and_adjustments_come_once_with_their_vendor_and_funds() {
    let (dir, store) = library();
    let (reasons, switched) = switch(&store, &batch(DUMP));
    assert_eq!(reasons, 2);
    assert_eq!(
        switched,
        [
            InvoiceSwitched {
                adjustments_added: 2,
                adjustment_funds_missing: 1,
                ..InvoiceSwitched::default()
            },
            InvoiceSwitched {
                shipping_fund_missing: true,
                ..InvoiceSwitched::default()
            },
            InvoiceSwitched {
                vendor_missing: true,
                ..InvoiceSwitched::default()
            },
        ]
    );
    assert_eq!(
        rows(
            &dir,
            "SELECT i.vendor_id, i.number, i.shipped_on, i.billed_on, i.shipping,
                 i.shipping_fund_id, i.closed_on, k.koha_key
             FROM invoices i JOIN koha_keys k ON k.kind = 29 AND k.local_id = i.id
             ORDER BY i.id"
        ),
        [
            "Integer(40)|Text(\"NF-12\")|Text(\"2027-01-04\")|Text(\"2027-01-06\")|Integer(12345000)|Integer(70)|Null|Text(\"1\")",
            "Integer(40)|Text(\"NF 3\")|Text(\"2027-01-05\")|Null|Integer(4000000)|Null|Text(\"2027-01-20\")|Text(\"3\")",
        ]
    );
    assert_eq!(
        rows(
            &dir,
            "SELECT a.amount, a.reason, a.note, a.fund_id, a.encumber_while_open, k.koha_key
             FROM invoice_adjustments a JOIN koha_keys k ON k.kind = 30 AND k.local_id = a.id
             ORDER BY a.id"
        ),
        [
            "Integer(-5500000)|Text(\"Desconto posterior\")|Text(\"Desconto da editora\")|Integer(70)|Integer(1)|Text(\"11\")",
            "Integer(2000000)|Text(\"Taxa bancária\")|Text(\"\")|Null|Integer(0)|Text(\"12\")",
        ]
    );
    assert_eq!(
        rows(
            &dir,
            "SELECT name FROM adjustment_reasons ORDER BY name_key"
        ),
        ["Text(\"Desconto posterior\")", "Text(\"Taxa bancária\")"]
    );

    // Switching again adds nothing, and only an adjustment Koha added since comes.
    let later = DUMP.replace(
        "(13,4,'1.000000',NULL,NULL,NULL,1);",
        "(13,4,'1.000000',NULL,NULL,NULL,1),\n  (14,3,'0.500000',NULL,NULL,NULL,1);",
    );
    let (reasons, switched) = switch(&store, &batch(&later));
    assert_eq!(reasons, 0);
    let again = InvoiceSwitched {
        again: true,
        ..InvoiceSwitched::default()
    };
    assert_eq!(
        switched,
        [
            again,
            InvoiceSwitched {
                adjustments_added: 1,
                ..again
            },
            InvoiceSwitched {
                vendor_missing: true,
                ..InvoiceSwitched::default()
            },
        ]
    );
    assert_eq!(rows(&dir, "SELECT count(*) FROM invoices"), ["Integer(2)"]);
    assert_eq!(
        rows(&dir, "SELECT count(*) FROM invoice_adjustments"),
        ["Integer(3)"]
    );
}

#[test]
fn verify_koha_finds_the_invoices_and_adjustments_and_their_differences() {
    let (dir, store) = library();
    let plan = plan(DUMP.as_bytes(), date(2027, 2, 1), &TimeZone::UTC).unwrap();
    switch(&store, &plan.invoices_batch().0);
    let checks = |store: &ElzevirStore| {
        let found = store.koha_footprint().unwrap();
        (
            koha_verify::invoices(&plan, &found),
            koha_verify::adjustments(&plan, &found),
        )
    };
    let (invoices, adjustments) = checks(&store);
    assert_eq!((invoices.in_dump, invoices.arrived), (3, 2));
    assert_eq!(
        invoices.explained,
        BTreeMap::from([(Cause::VendorLeftOut, vec!["4".to_owned()])])
    );
    assert!(
        invoices.unexplained.is_empty(),
        "{:?}",
        invoices.unexplained
    );
    assert_eq!((adjustments.in_dump, adjustments.arrived), (3, 2));
    assert_eq!(
        adjustments.explained,
        BTreeMap::from([(Cause::VendorLeftOut, vec!["13".to_owned()])])
    );
    assert!(
        adjustments.unexplained.is_empty(),
        "{:?}",
        adjustments.unexplained
    );

    // A number and an amount changed after the switch are differences without a cause.
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE invoices SET number = 'NF-13' WHERE number = 'NF-12';
             UPDATE invoice_adjustments SET amount = 1 WHERE note = 'Desconto da editora';",
        )
        .unwrap();
    let (invoices, adjustments) = checks(&store);
    assert_eq!(
        invoices.unexplained,
        [("1".to_owned(), Unexplained::Field("invoicenumber"))]
    );
    assert_eq!(
        adjustments.unexplained,
        [("11".to_owned(), Unexplained::Field("adjustment"))]
    );
}

/// Order lines the lines switch brought: Koha's 50 (split), 51 (its child, received on
/// invoice 1), 52 (received on invoice 4, whose vendor did not come); 53 did not come.
fn lines(dir: &tempfile::TempDir) {
    let line = |id: i64, status: &str, received: i64| {
        format!(
            "INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received,
                 rate, list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                 estimated, unit, retail_tax_included, retail_tax_excluded,
                 estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                 unit_tax_excluded, tax_value, status, created_on)
             VALUES ({id}, 1, 10, 70, 2, {received}, 100000, 0, 10000000, 0, 0, 10000000,
                 10000000, 10000000, 10000000, 10000000, 10000000, 10000000, 10000000,
                 10000000, 10000000, 0, '{status}', '2027-01-02');"
        )
    };
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO currencies VALUES ('USD', 'US$', 1, 0, 512345, 'offered');
             INSERT INTO koha_currencies (koha_name, code) VALUES ('Dólar', 'USD');
             INSERT INTO works (id, title) VALUES (1, 'Romance fictício');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Romance fictício');
             INSERT INTO baskets (id, vendor_id, name, created_on, closed_on, standing)
                 VALUES (1, 40, 'Cesta 1', '2027-01-02', '2027-01-03', 0);
             {} {} {}
             INSERT INTO koha_keys (kind, koha_key, local_id)
                 VALUES (28, '50', 100), (28, '51', 101), (28, '52', 102);",
            line(100, "partial", 0),
            line(101, "complete", 2),
            line(102, "complete", 2),
        ))
        .unwrap();
}

const RECEIPTS: &str = "
CREATE TABLE `aqorders` (`ordernumber` int, `parent_ordernumber` int, `datereceived` date,
  `invoiceid` int, `tax_rate_on_receiving` decimal(6,4), `tax_value_on_receiving` decimal(28,6),
  `invoice_unitprice` decimal(28,6), `invoice_currency` varchar(10));
INSERT INTO `aqorders` VALUES
  (50,50,NULL,NULL,NULL,NULL,NULL,NULL),
  (51,50,'2027-01-05',1,'0.1200','3.600000','12.500000','Dólar'),
  (52,52,'2027-01-06',4,'0.0000','0.000000','10.000000','Real'),
  (53,53,'2027-01-06',1,NULL,NULL,NULL,NULL);
";

#[test]
fn the_lines_receipts_come_once_with_their_parent_and_invoice() {
    let (dir, store) = library();
    lines(&dir);
    let plan = plan(
        format!("{DUMP}{RECEIPTS}").as_bytes(),
        date(2027, 2, 1),
        &TimeZone::UTC,
    )
    .unwrap();
    switch(&store, &plan.invoices_batch().0);
    let receipts = plan.receipts_batch().0;
    let submit = |receipts: &[_]| match store
        .submit(WriteCommand::Invoices(InvoiceCommand::MigrateKohaReceipts(
            receipts.to_vec(),
        )))
        .unwrap()
        .wait()
    {
        Ok(WriteOutput::Invoices(InvoiceOutput::ReceiptsSwitched(switched))) => switched,
        other => panic!("expected switched receipts, got {other:?}"),
    };
    assert_eq!(
        submit(&receipts),
        ReceiptsSwitched {
            added: 2,
            line_missing: 1,
            invoice_missing: 1,
            currency_missing: 1,
            ..ReceiptsSwitched::default()
        }
    );
    assert_eq!(
        rows(
            &dir,
            "SELECT r.line_id, r.parent_id, r.received_on, i.number, r.tax_rate, r.tax_value,
                 r.invoice_price, r.invoice_currency
             FROM order_line_receipts r LEFT JOIN invoices i ON i.id = r.invoice_id
             ORDER BY r.line_id"
        ),
        [
            "Integer(101)|Integer(100)|Text(\"2027-01-05\")|Text(\"NF-12\")|Integer(1200)|Integer(3600000)|Integer(12500000)|Text(\"USD\")",
            "Integer(102)|Null|Null|Null|Integer(0)|Integer(0)|Integer(10000000)|Null",
        ]
    );
    // Switching again writes nothing more.
    assert_eq!(
        submit(&receipts),
        ReceiptsSwitched {
            again: 2,
            line_missing: 1,
            ..ReceiptsSwitched::default()
        }
    );
    verified(&dir, &store, &plan);
}

/// `verify-koha` finds the receipts as written, the missing line with its cause, and a
/// day changed afterwards as a difference.
fn verified(
    dir: &tempfile::TempDir,
    store: &ElzevirStore,
    plan: &elzevir_app::koha_migration::KohaPlan,
) {
    let check = || koha_verify::receipts(plan, &store.koha_footprint().unwrap());
    let checked = check();
    assert_eq!((checked.in_dump, checked.arrived), (3, 2));
    assert_eq!(
        checked.explained,
        BTreeMap::from([(Cause::LineLeftOut, vec!["53".to_owned()])])
    );
    assert!(checked.unexplained.is_empty(), "{:?}", checked.unexplained);
    Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE order_line_receipts SET received_on = '2027-01-07' WHERE line_id = 101",
            [],
        )
        .unwrap();
    assert_eq!(
        check().unexplained,
        [("51".to_owned(), Unexplained::Field("datereceived"))]
    );
}
