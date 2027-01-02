// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's order lines read from a dump (orders.md, item 27), with fictional lines, Items
//! and staff.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const DUMP: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `flags` int, `userid` varchar(75));
INSERT INTO `borrowers` VALUES (7,'X1','Fictícia','CTR','ADU',1,'compras'),
  (8,'X2','Leitora','CTR','ADU',NULL,'leitora');
CREATE TABLE `aqorders` (`ordernumber` int, `basketno` int, `biblionumber` int,
  `deleted_biblionumber` int, `entrydate` date, `created_by` int, `budget_id` int,
  `currency` varchar(10), `quantity` smallint, `quantityreceived` smallint,
  `orderstatus` varchar(16), `listprice` decimal(28,6), `discount` float(6,4),
  `tax_rate_on_ordering` decimal(6,4), `tax_value_on_ordering` decimal(28,6),
  `rrp` decimal(13,2), `rrp_tax_excluded` decimal(28,6), `rrp_tax_included` decimal(28,6),
  `replacementprice` decimal(28,6), `ecost` decimal(13,2),
  `ecost_tax_excluded` decimal(28,6), `ecost_tax_included` decimal(28,6),
  `unitprice` decimal(28,6), `unitprice_tax_excluded` decimal(28,6),
  `unitprice_tax_included` decimal(28,6), `uncertainprice` tinyint(1),
  `order_internalnote` longtext, `order_vendornote` longtext,
  `estimated_delivery_date` date, `datecancellationprinted` date,
  `cancellationreason` mediumtext, `subscriptionid` int, `sort1` varchar(80),
  `sort2` varchar(80), `suppliers_report` mediumtext);
INSERT INTO `aqorders` VALUES
  (10,1,100,NULL,'2027-01-10',7,4,'USD',3,1,'partial',20.000000,10.0000,0.0500,
   2.571429,54.00,51.428571,54.000000,60.000000,48.60,46.285714,48.600000,48.600000,
   46.285714,48.600000,1,'Para a sala infantil','Capa dura','2027-02-01',NULL,NULL,NULL,
   NULL,NULL,'Em estoque'),
  (11,1,101,NULL,NULL,8,4,NULL,2,0,'cancelled',10.000000,0.0000,0.0000,0.000000,10.00,
   10.000000,10.000000,NULL,10.00,10.000000,10.000000,NULL,10.000000,10.000000,0,NULL,
   NULL,NULL,'2027-01-20','Esgotado',9,'A',NULL,NULL),
  (12,2,102,NULL,'2027-01-11',NULL,4,NULL,1,0,'ordered',5,NULL,NULL,NULL,5,5,5,NULL,5,5,
   5,5,5,5,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),
  (13,NULL,103,NULL,'2027-01-11',NULL,4,NULL,1,0,'new',1,0,0,0,1,1,1,1,1,1,1,1,1,1,0,
   NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),
  (14,1,NULL,104,'2027-01-11',NULL,4,NULL,1,0,'cancelled',1,0,0,0,1,1,1,1,1,1,1,1,1,1,
   0,NULL,NULL,NULL,'2027-01-12',NULL,NULL,NULL,NULL,NULL),
  (15,1,105,NULL,'2027-01-11',NULL,NULL,NULL,1,0,'new',1,0,0,0,1,1,1,1,1,1,1,1,1,1,0,
   NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),
  (16,1,106,NULL,'2027-01-11',NULL,4,NULL,-1,0,'new',1,0,0,0,1,1,1,1,1,1,1,1,1,1,0,
   NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),
  (17,1,107,NULL,'2027-01-11',NULL,4,NULL,1,0,'lost',1,0,0,0,1,1,1,1,1,1,1,1,1,1,0,
   NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),
  (18,1,108,NULL,'2027-01-11',NULL,4,NULL,1,0,'new',-1,0,0,0,1,1,1,1,1,1,1,1,1,1,0,
   NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL);
CREATE TABLE `aqorders_items` (`ordernumber` int, `itemnumber` int, `timestamp` timestamp);
INSERT INTO `aqorders_items` VALUES (10,500,'2027-01-10 10:00:00'),
  (10,501,'2027-01-10 10:00:00'),(12,502,'2027-01-11 10:00:00');
CREATE TABLE `aqorders_transfers` (`ordernumber_from` int, `ordernumber_to` int,
  `timestamp` timestamp);
INSERT INTO `aqorders_transfers` VALUES (11,12,'2027-01-21 09:30:00'),
  (NULL,13,'2027-01-21 09:30:00');
";

fn read(dump: &str) -> (Vec<KohaOrderLine>, OrderLinesRead) {
    plan(
        dump.as_bytes(),
        date(2027, 5, 1),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .order_lines_batch()
}

fn amount(millionths: i64) -> Amount {
    Amount::from_millionths(millionths).unwrap()
}

#[test]
fn a_line_comes_with_its_prices_as_koha_stored_them() {
    let (lines, _) = read(DUMP);
    let first = &lines[0];
    assert_eq!(
        (first.koha_id, first.basket, first.biblionumber, first.fund),
        (10, 1, 100, 4)
    );
    assert_eq!(first.currency.as_deref(), Some("USD"));
    assert_eq!(first.creator.as_deref(), Some("compras"));
    assert_eq!(first.created_on, Some(date(2027, 1, 10)));
    assert_eq!(first.status, LineStatus::PartlyReceived);
    assert_eq!((first.quantity, first.received), (3, 1));
    let prices = &first.prices;
    assert_eq!(prices.list_price, amount(20_000_000));
    assert_eq!(
        prices.discount,
        Discount::from_ten_thousandths(100_000).unwrap()
    );
    assert_eq!(prices.tax_rate, TaxRate::from_ten_thousandths(500).unwrap());
    assert_eq!(prices.retail, amount(54_000_000));
    assert_eq!(prices.retail_tax_excluded, amount(51_428_571));
    assert_eq!(prices.estimated, amount(48_600_000));
    assert_eq!(prices.estimated_tax_excluded, amount(46_285_714));
    assert_eq!(prices.typed_replacement, Some(amount(60_000_000)));
    assert_eq!(prices.typed_unit, Some(amount(48_600_000)));
    assert_eq!(prices.unit_tax_excluded, amount(46_285_714));
    assert_eq!(prices.tax_value, amount(2_571_429));
    assert!(first.uncertain);
    assert_eq!(
        (first.note.as_str(), first.vendor_note.as_str()),
        ("Para a sala infantil", "Capa dura")
    );
    assert_eq!(first.vendor_said, "Em estoque");
    assert_eq!(first.delivery_on, Some(date(2027, 2, 1)));
    assert_eq!(first.items, [500, 501]);
    assert_eq!((first.cancelled.clone(), first.moved_from), (None, None));
}

#[test]
fn cancelled_and_moved_lines_keep_their_day_reason_and_first_line() {
    let (lines, read) = read(DUMP);
    let cancelled = &lines[1];
    assert_eq!(cancelled.status, LineStatus::Cancelled);
    assert_eq!(
        cancelled.cancelled,
        Some((Some(date(2027, 1, 20)), Some("Esgotado".to_owned())))
    );
    assert_eq!(cancelled.subscription, Some(9));
    // Who is not staff does not come as creator, and is counted.
    assert_eq!(cancelled.creator, None);
    assert_eq!(read.staff_missing, 1);
    // No unit price or replacement price: the unit is the estimated cost.
    assert_eq!(cancelled.prices.typed_unit, None);
    assert_eq!(cancelled.prices.unit, amount(10_000_000));
    assert_eq!(cancelled.prices.replacement, Amount::ZERO);
    let moved = &lines[2];
    assert_eq!(moved.koha_id, 12);
    assert_eq!(moved.moved_from, Some((11, date(2027, 1, 21))));
    assert_eq!(moved.items, [502]);
    // A discount and tax rate Koha left empty are none.
    assert_eq!(
        (moved.prices.discount, moved.prices.tax_rate),
        (Discount::ZERO, TaxRate::ZERO)
    );
    assert_eq!(read.sorted, 1);
}

#[test]
fn lines_koha_cannot_give_whole_are_listed_and_left_out() {
    let (lines, read) = read(DUMP);
    let ids: Vec<u64> = lines.iter().map(|line| line.koha_id).collect();
    assert_eq!(ids, [10, 11, 12]);
    assert_eq!(
        read.left,
        [
            (13, LineLeftOut::NoBasket),
            (14, LineLeftOut::RecordDeleted),
            (15, LineLeftOut::NoFund),
            (16, LineLeftOut::Quantity),
            (17, LineLeftOut::Status),
            (18, LineLeftOut::Price),
        ]
    );
}

#[test]
fn long_notes_and_reasons_are_cut() {
    let note = "n".repeat(MAX_LINE_NOTE + 5);
    let reason = "r".repeat(MAX_CANCEL_REASON + 1);
    let dump = DUMP
        .replace("'Para a sala infantil'", &format!("'{note}'"))
        .replace("'Esgotado'", &format!("'{reason}'"));
    let (lines, read) = read(&dump);
    assert_eq!(lines[0].note.chars().count(), MAX_LINE_NOTE);
    let (_, kept) = lines[1].cancelled.clone().unwrap();
    assert_eq!(kept.unwrap().chars().count(), MAX_CANCEL_REASON);
    assert_eq!(read.texts_cut, 2);
}

#[test]
fn what_the_vendor_calls_a_line_comes_when_it_says_what_the_number_is_of() {
    let called = |qualifier: &str, number: &str, product: &str| {
        let row: Row = vec![
            ("suppliers_reference_qualifier", Some(qualifier.into())),
            ("suppliers_reference_number", Some(number.into())),
            ("line_item_id", Some(product.into())),
        ];
        let found = vendor_ref(&row);
        (found.qualifier, found.number, found.product)
    };
    let text = |parts: [&str; 3]| {
        let [qualifier, number, product] = parts.map(str::to_owned);
        (qualifier, number, product)
    };
    assert_eq!(
        called("QLI", "Q-1", "9780000000019"),
        text(["QLI", "Q-1", "9780000000019"])
    );
    assert_eq!(called("XXX", "Q-1", ""), text(["", "", ""]));
    assert_eq!(called("SLI", "", "77"), text(["", "", "77"]));
}
