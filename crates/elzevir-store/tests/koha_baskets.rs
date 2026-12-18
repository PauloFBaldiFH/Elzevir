// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's basket groups and baskets written by the switch
//! (docs/specs/acquisitions/orders.md, item 27), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::baskets::{BasketCommand, BasketOutput, BasketsSwitched};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::koha_verify::{Cause, OrderCause, OrderPart, basket_groups, baskets};
use elzevir_app::patrons::PatronCommand;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// Vendor 5 (switched) and 6 (not switched). Basket 1 of vendor 5, closed, in group 2,
/// with contract 3, branches `CTR`, `NRT` and `ZZZ` (which the library lacks), created by
/// staff `escola` (borrower 2) and used by `escola` and the reader `ana` (borrower 1);
/// basket 2 of vendor 5, open, naming group 2; basket 3 of vendor 6; group 2 of vendor 5
/// delivered to `CTR`; group 4 of vendor 6.
const BASKETS: &str = "
CREATE TABLE `aqbasket` (`basketno` int, `basketname` varchar(50), `note` longtext,
  `booksellernote` longtext, `contractnumber` int, `creationdate` date, `closedate` date,
  `booksellerid` int, `authorisedby` varchar(10), `booksellerinvoicenumber` longtext,
  `basketgroupid` int, `deliveryplace` varchar(10), `billingplace` varchar(10),
  `branch` varchar(10), `is_standing` tinyint(1), `create_items` varchar(20));
INSERT INTO `aqbasket` VALUES
  (1,'Livros 2027','Sala infantil','',3,'2027-01-10','2027-02-01',5,'2',NULL,2,'CTR','NRT',
   'ZZZ',0,'receiving'),
  (2,'Aberta',NULL,NULL,NULL,'2027-03-01',NULL,5,NULL,NULL,2,NULL,NULL,NULL,1,NULL),
  (3,'Outro fornecedor',NULL,NULL,NULL,'2027-03-01',NULL,6,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL);
CREATE TABLE `aqbasketusers` (`basketno` int, `borrowernumber` int);
INSERT INTO `aqbasketusers` VALUES (1,2),(1,1);
CREATE TABLE `aqbasketgroups` (`id` int, `name` varchar(50), `closed` tinyint(1),
  `booksellerid` int, `deliveryplace` varchar(10), `freedeliveryplace` mediumtext,
  `deliverycomment` varchar(255), `billingplace` varchar(10));
INSERT INTO `aqbasketgroups` VALUES
  (2,'Remessa de fevereiro',1,5,'CTR',NULL,'Portão lateral','NRT'),
  (4,'Outro fornecedor',0,6,NULL,'Rua Fictícia, 20',NULL,NULL);
";

fn the_plan() -> KohaPlan {
    plan(
        format!("{PATRONS}\n{BASKETS}").as_bytes(),
        date(2027, 5, 1),
        &TimeZone::UTC,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with Koha's branches, staff accounts, vendor 5 and its contract 3, as the
/// earlier steps of the switch leave them.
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
    db.execute_batch(
        "INSERT INTO vendors (id, name, active, notes) VALUES (40, 'Livraria Fictícia', 1, '');
         INSERT INTO vendor_contracts (id, vendor_id, name, start_day, end_day)
             VALUES (41, 40, 'Contrato 2027', '2027-01-01', '2027-12-31');
         INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (15, '5', 40), (25, '3', 41);",
    )
    .unwrap();
    (dir, store, db)
}

fn switch(store: &ElzevirStore, plan: &KohaPlan) -> BasketsSwitched {
    let (batch, _) = plan.baskets_batch();
    match submit(
        store,
        WriteCommand::Baskets(BasketCommand::MigrateKoha(Box::new(batch))),
    ) {
        WriteOutput::Baskets(BasketOutput::Switched(done)) => *done,
        other => panic!("expected the switched baskets, got {other:?}"),
    }
}

#[test]
fn baskets_and_groups_come_once_with_their_vendor_places_and_staff() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    let done = switch(&store, &plan);
    assert_eq!((done.groups, done.baskets), (1, 2));
    assert_eq!(done.groups_left, [4]);
    assert_eq!(done.baskets_left, [3]);
    // `ZZZ` is not a branch here; basket 2 is open. The reader `ana`, who has no staff
    // account, was left off by the plan.
    assert_eq!(plan.baskets_batch().1.staff_missing, 1);
    assert_eq!(
        (
            done.branches_missing,
            done.staff_missing,
            done.contracts_missing,
            done.groups_not_kept
        ),
        (1, 0, 0, 1)
    );
    let basket: (
        String,
        String,
        String,
        Option<String>,
        String,
        i64,
        bool,
        String,
    ) = db
        .query_row(
            "SELECT b.name, b.note, b.created_on, b.closed_on, coalesce(b.items_made, ''),
                    b.contract_id, b.managing_branch_id IS NULL, s.login
             FROM koha_keys k JOIN baskets b ON b.id = k.local_id
             JOIN staff_accounts s ON s.id = b.creator_id
             WHERE k.kind = 26 AND k.koha_key = '1'",
            [],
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
                ))
            },
        )
        .unwrap();
    assert_eq!(
        basket,
        (
            "Livros 2027".to_owned(),
            "Sala infantil".to_owned(),
            "2027-01-10".to_owned(),
            Some("2027-02-01".to_owned()),
            "receiving".to_owned(),
            41,
            true,
            "escola".to_owned()
        )
    );
    let in_group: Vec<String> = db
        .prepare(
            "SELECT b.name FROM basket_group_baskets gb JOIN baskets b ON b.id = gb.basket_id
             JOIN koha_keys k ON k.kind = 27 AND k.local_id = gb.group_id
             WHERE k.koha_key = '2'",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(in_group, ["Livros 2027"]);
    let (comment, closed, place): (String, bool, Option<String>) = db
        .query_row(
            "SELECT delivery_comment, closed, delivery_place FROM basket_groups",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (comment.as_str(), closed, place),
        ("Portão lateral", true, None)
    );
    let users: i64 = db
        .query_row("SELECT count(*) FROM basket_users", [], |row| row.get(0))
        .unwrap();
    assert_eq!(users, 1);
}

#[test]
fn switching_again_adds_nothing() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let again = switch(&store, &plan);
    assert_eq!(
        (
            again.groups,
            again.baskets,
            again.groups_again,
            again.baskets_again
        ),
        (0, 0, 1, 2)
    );
    let count: i64 = db
        .query_row("SELECT count(*) FROM baskets", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn verify_koha_finds_each_group_and_basket_or_says_why_not() {
    let plan = the_plan();
    let (_dir, store, _db) = institution(&plan);
    switch(&store, &plan);
    let found = store.koha_footprint().unwrap();
    let vendor = Cause::Order(OrderCause::Missing(OrderPart::Vendor));
    let groups = basket_groups(&plan, &found);
    assert_eq!((groups.in_dump, groups.arrived), (2, 1));
    assert_eq!(groups.unexplained, []);
    assert_eq!(groups.explained.get(&vendor).unwrap(), &["4"]);
    // Basket 2 is open, so it stays out of group 2 without a difference.
    let check = baskets(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (3, 2));
    assert_eq!(check.unexplained, []);
    assert_eq!(check.explained.get(&vendor).unwrap(), &["3"]);
}
