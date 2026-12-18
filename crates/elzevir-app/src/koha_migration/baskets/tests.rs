// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's baskets and basket groups read from a dump (orders.md, item 27), with fictional
//! baskets, groups and staff.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const DUMP: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `flags` int, `userid` varchar(75));
INSERT INTO `borrowers` VALUES (7,'X1','Fictícia','CTR','ADU',1,'compras'),
  (8,'X2','Leitora','CTR','ADU',NULL,'leitora');
CREATE TABLE `aqbasket` (`basketno` int, `basketname` varchar(50), `note` longtext,
  `booksellernote` longtext, `contractnumber` int, `creationdate` date, `closedate` date,
  `booksellerid` int, `authorisedby` varchar(10), `booksellerinvoicenumber` longtext,
  `basketgroupid` int, `deliveryplace` varchar(10), `billingplace` varchar(10),
  `branch` varchar(10), `is_standing` tinyint(1), `create_items` varchar(20));
INSERT INTO `aqbasket` VALUES
  (1,'Livros 2027','Para a sala infantil','Entregar de manhã',3,'2027-01-10','2027-02-01',
   5,'7',NULL,2,'CTR','SUL','CTR',0,'ordering'),
  (2,NULL,NULL,NULL,NULL,'2027-03-01',NULL,5,'8',NULL,NULL,NULL,NULL,NULL,1,NULL),
  (3,'Sem fornecedor',NULL,NULL,NULL,'2027-03-01',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL),
  (4,'Sem dia',NULL,NULL,NULL,NULL,NULL,5,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL),
  (5,'Só fechada',NULL,NULL,NULL,NULL,'2027-04-02',5,NULL,NULL,NULL,NULL,NULL,NULL,0,'later');
CREATE TABLE `aqbasketusers` (`basketno` int, `borrowernumber` int);
INSERT INTO `aqbasketusers` VALUES (1,7),(1,8),(2,7);
CREATE TABLE `aqbasketgroups` (`id` int, `name` varchar(50), `closed` tinyint(1),
  `booksellerid` int, `deliveryplace` varchar(10), `freedeliveryplace` mediumtext,
  `deliverycomment` varchar(255), `billingplace` varchar(10));
INSERT INTO `aqbasketgroups` VALUES
  (2,'Remessa de fevereiro',1,5,'CTR','Rua Fictícia, 10','Portão lateral','SUL'),
  (3,NULL,0,5,NULL,'Rua Fictícia, 20',NULL,NULL),
  (4,'Sem fornecedor',0,NULL,NULL,NULL,NULL,NULL);
";

fn read(dump: &str) -> (KohaBasketsBatch, BasketsRead) {
    plan(
        dump.as_bytes(),
        date(2027, 5, 1),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .baskets_batch()
}

#[test]
fn baskets_come_with_their_days_places_and_staff() {
    let (batch, read) = read(DUMP);
    let ids: Vec<u64> = batch.baskets.iter().map(|basket| basket.koha_id).collect();
    assert_eq!(ids, [1, 2, 5]);
    let first = &batch.baskets[0];
    assert_eq!(first.basket.name, "Livros 2027");
    assert_eq!(first.basket.note, "Para a sala infantil");
    assert_eq!(first.basket.vendor_note, "Entregar de manhã");
    assert_eq!(first.basket.items_made, Some(ItemsMade::Ordering));
    assert!(!first.basket.standing);
    assert_eq!(
        (first.vendor, first.contract, first.group),
        (5, Some(3), Some(2))
    );
    assert_eq!(
        (
            first.billing.as_deref(),
            first.delivery.as_deref(),
            first.managing.as_deref()
        ),
        (Some("SUL"), Some("CTR"), Some("CTR"))
    );
    assert_eq!(
        (first.created_on, first.closed_on),
        (date(2027, 1, 10), Some(date(2027, 2, 1)))
    );
    // Only the staff account comes: the reader is not staff.
    assert_eq!(first.creator.as_deref(), Some("compras"));
    assert_eq!(
        first.users.iter().map(String::as_str).collect::<Vec<_>>(),
        ["compras"]
    );
    let second = &batch.baskets[1];
    assert_eq!(second.basket.name, "Basket 2");
    assert!(second.basket.standing);
    assert_eq!((second.creator.as_deref(), second.closed_on), (None, None));
    // Without a creation day, the closing day stands in.
    assert_eq!(batch.baskets[2].created_on, date(2027, 4, 2));
    assert_eq!(batch.baskets[2].basket.items_made, None);
    assert_eq!(
        read.baskets_left,
        [(3, BasketLeftOut::NoVendor), (4, BasketLeftOut::NoDay)]
    );
    assert_eq!(
        (
            read.created_on_closing,
            read.moments_unknown,
            read.staff_missing
        ),
        (1, 1, 2)
    );
}

#[test]
fn groups_come_with_their_delivery() {
    let (batch, read) = read(DUMP);
    let ids: Vec<u64> = batch.groups.iter().map(|group| group.koha_id).collect();
    assert_eq!(ids, [2, 3]);
    let first = &batch.groups[0];
    assert_eq!(first.group.name, "Remessa de fevereiro");
    assert_eq!(first.group.delivery_comment, "Portão lateral");
    // A branch wins over a place typed out; the writer finds the branch.
    assert_eq!(first.group.delivery, Delivery::Unsaid);
    assert_eq!(
        (first.delivery.as_deref(), first.billing.as_deref()),
        (Some("CTR"), Some("SUL"))
    );
    assert!(first.closed);
    let second = &batch.groups[1];
    assert_eq!(second.group.name, "Group 3");
    assert_eq!(
        second.group.delivery,
        Delivery::Place("Rua Fictícia, 20".to_owned())
    );
    assert!(!second.closed);
    assert_eq!(read.groups_left, [4]);
    // Basket 2 and group 3 are named by number.
    assert_eq!(read.named_by_number, 2);
}

#[test]
fn long_names_and_notes_are_cut() {
    let long = "N".repeat(60);
    let note = "x".repeat(2_100);
    let dump = DUMP
        .replace("'Livros 2027'", &format!("'{long}'"))
        .replace("'Para a sala infantil'", &format!("'{note}'"));
    let (batch, read) = read(&dump);
    let first = &batch.baskets[0];
    assert_eq!(first.basket.name.chars().count(), MAX_BASKET_NAME);
    assert_eq!(first.basket.note.chars().count(), MAX_BASKET_NOTE);
    assert_eq!(read.texts_cut, 2);
}
