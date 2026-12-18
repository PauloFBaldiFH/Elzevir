// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's invoices and adjustments read from a dump (receiving.md, item 21), with
//! fictional invoices.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const TABLES: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200));
CREATE TABLE `aqinvoices` (`invoiceid` int, `invoicenumber` longtext, `booksellerid` int,
  `shipmentdate` date, `billingdate` date, `closedate` date, `shipmentcost` decimal(28,6),
  `shipmentcost_budgetid` int, `message_id` int);
CREATE TABLE `aqinvoice_adjustments` (`adjustment_id` int, `invoiceid` int,
  `adjustment` decimal(28,6), `reason` varchar(80), `note` mediumtext, `budget_id` int,
  `encumber_open` smallint(1));
";

const ROWS: &str = "
INSERT INTO `authorised_values` VALUES
  (1,'ADJ_REASON','DESC','Desconto posterior'),
  (2,'ADJ_REASON','TAXA',''),
  (3,'ADJ_REASON','DUP','desconto POSTERIOR'),
  (4,'VENDOR_TYPE','DESC','Outra lista');
INSERT INTO `aqinvoices` VALUES
  (3,'NF 3',2,'2027-01-05',NULL,'2027-01-20','-1.000000',NULL,NULL),
  (1,'NF-12',2,'2027-01-04','2027-01-06',NULL,'12.345000',7,9),
  (2,'',2,NULL,NULL,NULL,NULL,NULL,NULL),
  (4,'Sem fornecedor',NULL,NULL,NULL,NULL,'0.000000',NULL,NULL);
INSERT INTO `aqinvoice_adjustments` VALUES
  (11,1,'-5.500000','DESC','Desconto da editora',7,1),
  (12,1,'2.000000','TAXA',NULL,NULL,0),
  (13,1,'0.000000',NULL,NULL,NULL,1),
  (14,1,'1.000000','SUMIU',NULL,NULL,1),
  (15,4,'3.000000',NULL,NULL,NULL,1),
  (16,9,'3.000000',NULL,NULL,NULL,1),
  (17,3,'x',NULL,NULL,NULL,1);
";

/// An adjustment's Koha number, amount, reason, note, fund and flag.
type Kept<'a> = (u64, i64, Option<&'a str>, &'a str, Option<u64>, bool);

fn read(dump: &str) -> (KohaInvoicesBatch, InvoicesRead) {
    plan(
        dump.as_bytes(),
        date(2027, 2, 1),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .invoices_batch()
}

fn amount(text: &str) -> Amount {
    Amount::parse(
        text,
        elzevir_domain::acquisitions::amount::DecimalMark::Point,
    )
    .unwrap()
}

#[test]
fn invoices_come_with_their_adjustments_in_koha_order() {
    let (batch, read) = read(&format!("{TABLES}{ROWS}"));
    assert_eq!(
        batch.reasons,
        ["Desconto posterior", "TAXA"],
        "a value without a description is named by its code, a repeated name comes once"
    );
    let numbers: Vec<(u64, &str)> = batch
        .invoices
        .iter()
        .map(|invoice| (invoice.koha_id, invoice.invoice.number.as_str()))
        .collect();
    assert_eq!(numbers, [(1, "NF-12"), (2, "2"), (3, "NF 3")]);
    let first = &batch.invoices[0];
    assert_eq!(first.vendor, 2);
    assert_eq!(first.invoice.shipped_on, Some(date(2027, 1, 4)));
    assert_eq!(first.invoice.billed_on, Some(date(2027, 1, 6)));
    assert_eq!(first.invoice.shipping, Some(amount("12.345")));
    assert_eq!(first.shipping_fund, Some(7));
    assert_eq!(first.closed_on, None);
    assert_eq!(batch.invoices[2].closed_on, Some(date(2027, 1, 20)));
    assert_eq!(batch.invoices[2].invoice.shipping, None);
    let adjustments: Vec<Kept<'_>> = first
        .adjustments
        .iter()
        .map(|kept| {
            (
                kept.koha_id,
                kept.adjustment.amount,
                kept.adjustment.reason.as_deref(),
                kept.adjustment.note.as_str(),
                kept.fund,
                kept.adjustment.encumber_while_open,
            )
        })
        .collect();
    assert_eq!(
        adjustments,
        [
            (
                11,
                -5_500_000,
                Some("Desconto posterior"),
                "Desconto da editora",
                Some(7),
                true
            ),
            (12, 2_000_000, Some("TAXA"), "", None, false),
            (14, 1_000_000, Some("SUMIU"), "", None, true),
        ]
    );
    assert_eq!(read.invoices_left, [(4, InvoiceLeftOut::NoVendor)]);
    assert_eq!(
        read.adjustments_left,
        [
            (13, InvoiceLeftOut::Empty),
            (15, InvoiceLeftOut::NoInvoice),
            (16, InvoiceLeftOut::NoInvoice),
            (17, InvoiceLeftOut::BadAmount),
        ]
    );
    assert_eq!(read.numbers_given, 1);
    assert_eq!(read.shipping_dropped, 1);
    assert_eq!(read.messages, 1);
    assert_eq!(read.reasons_fitted, 1, "the code without a value");
}

#[test]
fn long_numbers_reasons_and_notes_are_cut() {
    let long = "N".repeat(120);
    let reason = "R".repeat(130);
    let note = "a".repeat(2_100);
    let dump = format!(
        "{TABLES}
INSERT INTO `authorised_values` VALUES (1,'ADJ_REASON','LONGO','{reason}');
INSERT INTO `aqinvoices` VALUES (1,'{long}',2,NULL,NULL,NULL,NULL,NULL,NULL);
INSERT INTO `aqinvoice_adjustments` VALUES (11,1,'1.000000','LONGO','{note}',NULL,1);
"
    );
    let (batch, read) = read(&dump);
    let invoice = &batch.invoices[0];
    assert_eq!(invoice.invoice.number.chars().count(), 100);
    let adjustment = &invoice.adjustments[0].adjustment;
    assert_eq!(adjustment.reason.as_deref().map(str::len), Some(100));
    assert_eq!(adjustment.note.len(), 2_000);
    assert_eq!(batch.reasons, ["R".repeat(100)]);
    assert_eq!(
        (read.numbers_cut, read.reasons_fitted, read.notes_cut),
        (1, 1, 1)
    );
}

#[test]
fn a_dump_without_invoices_brings_none() {
    let (batch, read) = read(TABLES);
    assert_eq!(batch, KohaInvoicesBatch::default());
    assert_eq!(read, InvoicesRead::default());
}

#[test]
fn the_receipt_columns_of_lines_come_fitted() {
    let dump = format!(
        "{TABLES}
CREATE TABLE `aqorders` (`ordernumber` int, `parent_ordernumber` int, `datereceived` date,
  `invoiceid` int, `tax_rate_on_receiving` decimal(6,4), `tax_value_on_receiving` decimal(28,6),
  `invoice_unitprice` decimal(28,6), `invoice_currency` varchar(10));
INSERT INTO `aqorders` VALUES
  (52,52,'2027-01-05',NULL,NULL,NULL,NULL,NULL),
  (50,50,NULL,NULL,NULL,NULL,NULL,NULL),
  (51,50,'2027-01-05',1,'0.1200','3.600000','12.500000','USD'),
  (53,50,NULL,NULL,'-0.1000','x',NULL,NULL);
"
    );
    let (receipts, read) = plan(
        dump.as_bytes(),
        date(2027, 2, 1),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .receipts_batch();
    let child = KohaReceipt {
        line: 51,
        parent: Some(50),
        received_on: Some(date(2027, 1, 5)),
        invoice: Some(1),
        tax_rate: Some(
            elzevir_domain::acquisitions::rate::TaxRate::from_ten_thousandths(1_200).unwrap(),
        ),
        tax_value: Some(amount("3.6")),
        invoice_price: Some(amount("12.5")),
        invoice_currency: Some("USD".to_owned()),
    };
    let bare = |line, parent| KohaReceipt {
        line,
        parent,
        received_on: None,
        invoice: None,
        tax_rate: None,
        tax_value: None,
        invoice_price: None,
        invoice_currency: None,
    };
    // Line 50 names only itself, so it has no receipt; 52 has a day without an invoice.
    assert_eq!(receipts, [child, bare(52, None), bare(53, Some(50))]);
    assert_eq!(
        read,
        ReceiptsRead {
            without_invoice: vec![52],
            values_dropped: 2,
        }
    );
}
