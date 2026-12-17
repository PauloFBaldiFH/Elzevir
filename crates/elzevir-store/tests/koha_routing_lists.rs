// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's routing lists and their notes written by the switch
//! (docs/specs/serials/routing-lists.md, item 20), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::serials::SerialCommand;
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionOutput};
use elzevir_domain::catalog::MatchRule;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// A monthly frequency and a numbering pattern; subscriptions 1 and 2 receive record 501
/// at branch `CTR`. The list of 1 names patrons 2, 99 (who did not come) and 1, and its
/// issue carries the note; 2 has no list.
const SERIALS: &str = "
CREATE TABLE `subscription_frequencies` (`id` int, `description` mediumtext,
  `displayorder` int, `unit` enum('day','week','month','year'), `unitsperissue` int,
  `issuesperunit` int);
INSERT INTO `subscription_frequencies` VALUES (7,'1/month',7,'month',1,1);
CREATE TABLE `subscription_numberpatterns` (`id` int, `label` varchar(255),
  `displayorder` int, `description` mediumtext, `numberingmethod` varchar(255),
  `label1` varchar(255), `add1` int, `every1` int, `whenmorethan1` int, `setto1` int,
  `numbering1` varchar(255), `label2` varchar(255), `add2` int, `every2` int,
  `whenmorethan2` int, `setto2` int, `numbering2` varchar(255), `label3` varchar(255),
  `add3` int, `every3` int, `whenmorethan3` int, `setto3` int, `numbering3` varchar(255));
INSERT INTO `subscription_numberpatterns` VALUES (1,'Number',1,'','No. {X}','Number',1,1,
  99999,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL);
CREATE TABLE `subscription` (`subscriptionid` int, `biblionumber` int,
  `branchcode` varchar(10), `periodicity` int, `numberpattern` int, `lastvalue1` int,
  `countissuesperunit` int, `firstacquidate` date, `startdate` date, `numberlength` int,
  `letter` varchar(20));
INSERT INTO `subscription` VALUES
  (1,501,'CTR',7,1,1,1,'2026-01-15','2026-01-15',12,'SERIAL_ALERT'),
  (2,501,'CTR',7,1,1,1,'2026-01-15','2026-01-15',12,NULL);
CREATE TABLE `subscriptionroutinglist` (`routingid` int, `borrowernumber` int,
  `ranking` int, `subscriptionid` int);
INSERT INTO `subscriptionroutinglist` VALUES (21,1,3,1),(22,2,1,1),(23,99,2,1);
CREATE TABLE `serial` (`serialid` int, `subscriptionid` int, `status` int,
  `planneddate` date, `publisheddate` date, `routingnotes` text);
INSERT INTO `serial` VALUES (1,1,1,'2026-01-15','2026-01-15','Pass it on within a week');
";

fn the_plan() -> KohaPlan {
    plan(
        format!("{PATRONS}\n{SERIALS}").as_bytes(),
        date(2026, 12, 7),
        &TimeZone::UTC,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with Koha's patrons, frequencies and patterns, and the record of Koha's 501.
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
    let (serials, _) = plan.serials_batch();
    submit(
        &store,
        WriteCommand::Serials(SerialCommand::MigrateKoha {
            batch: Box::new(serials),
        }),
    );
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO works (id, title) VALUES (1, 'Revista do vale');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Revista do vale');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, '501', 10)",
        [MatchRule::KohaBiblionumber.code()],
    )
    .unwrap();
    (dir, store, db)
}

/// What the switch said of each subscription: whether it came before, the places
/// written and the `routingid`s left out.
fn switch(store: &ElzevirStore, plan: &KohaPlan) -> Vec<(bool, usize, Vec<u64>)> {
    let (batch, _) = plan.subscriptions_batch();
    batch
        .into_iter()
        .map(|subscription| {
            let command = WriteCommand::Subscriptions(SubscriptionCommand::MigrateKoha {
                subscription: Box::new(subscription),
                at: Timestamp::UNIX_EPOCH,
            });
            match submit(store, command) {
                WriteOutput::Subscriptions(SubscriptionOutput::Switched {
                    again,
                    routing,
                    routing_left,
                    ..
                }) => (again, routing, routing_left),
                other => panic!("unexpected answer {other:?}"),
            }
        })
        .collect()
}

/// Each list by Koha's subscription number: Koha's patron numbers in order, the note and
/// the version.
fn lists(db: &Connection) -> Vec<(String, Vec<String>, Option<String>, i64)> {
    let mut statement = db
        .prepare(
            "SELECT s.koha_key, l.note, l.row_version, l.subscription_id FROM routing_lists l
             JOIN koha_keys s ON s.kind = 12 AND s.local_id = l.subscription_id
             ORDER BY 1",
        )
        .unwrap();
    let heads: Vec<(String, Option<String>, i64, i64)> = statement
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    heads
        .into_iter()
        .map(|(koha, note, version, subscription)| {
            let mut patrons = db
                .prepare(
                    "SELECT k.koha_key FROM routing_list_patrons r
                     JOIN koha_keys k ON k.kind = 2 AND k.local_id = r.patron_id
                     WHERE r.subscription_id = ?1 ORDER BY r.position",
                )
                .unwrap();
            let patrons = patrons
                .query_map([subscription], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            (koha, patrons, note, version)
        })
        .collect()
}

#[test]
fn a_routing_list_comes_in_koha_s_order_with_its_note() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    assert_eq!(
        switch(&store, &plan),
        [(false, 2, vec![23]), (false, 0, vec![])]
    );
    let journal = (
        "1".to_owned(),
        vec!["2".to_owned(), "1".to_owned()],
        Some("Pass it on within a week".to_owned()),
        1,
    );
    assert_eq!(lists(&db), std::slice::from_ref(&journal));
    // A second switch leaves the subscriptions and their lists as they are.
    assert_eq!(
        switch(&store, &plan),
        [(true, 0, vec![]), (true, 0, vec![])]
    );
    assert_eq!(lists(&db), [journal]);
}

#[test]
fn an_anonymized_patron_is_left_out_of_the_list() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    db.execute(
        "UPDATE patrons SET anonymized_at = 1 WHERE id =
             (SELECT local_id FROM koha_keys WHERE kind = 2 AND koha_key = '2')",
        [],
    )
    .unwrap();
    assert_eq!(
        switch(&store, &plan),
        [(false, 1, vec![22, 23]), (false, 0, vec![])]
    );
    assert_eq!(lists(&db)[0].1, ["1"]);
}

#[test]
fn the_verifier_finds_the_places_the_switch_brought() {
    use elzevir_app::koha_verify::{Cause, SerialCause, SerialPart, Unexplained, routing_lists};

    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let check = routing_lists(&plan, &store.koha_footprint().unwrap());
    assert_eq!((check.in_dump, check.arrived), (3, 2));
    assert!(check.unexplained.is_empty(), "{check:?}");
    assert_eq!(
        check
            .explained
            .get(&Cause::Serial(SerialCause::Missing(SerialPart::Patron))),
        Some(&vec!["23".to_owned()])
    );

    // Anonymizing patron 2 removes the place, which the verifier explains; patron 1 then
    // stands first, where Koha's order puts it among the places that came.
    db.execute_batch(
        "UPDATE patrons SET anonymized_at = 1 WHERE id =
             (SELECT local_id FROM koha_keys WHERE kind = 2 AND koha_key = '2');
         DELETE FROM routing_list_patrons WHERE patron_id =
             (SELECT local_id FROM koha_keys WHERE kind = 2 AND koha_key = '2');
         UPDATE routing_list_patrons SET position = 1;",
    )
    .unwrap();
    let check = routing_lists(&plan, &store.koha_footprint().unwrap());
    assert_eq!(
        check
            .explained
            .get(&Cause::Serial(SerialCause::PatronAnonymized)),
        Some(&vec!["22".to_owned()])
    );
    assert!(check.unexplained.is_empty(), "{check:?}");

    // A patron no row names is a difference by subscription; a moved one, by ranking.
    db.execute_batch(
        "UPDATE routing_list_patrons SET position = 2;
         INSERT INTO routing_list_patrons (subscription_id, patron_id, position)
             SELECT s.local_id, p.local_id, 1 FROM koha_keys p, koha_keys s
             WHERE p.kind = 2 AND p.koha_key = '6' AND s.kind = 12 AND s.koha_key = '1';",
    )
    .unwrap();
    let check = routing_lists(&plan, &store.koha_footprint().unwrap());
    assert_eq!(
        check.unexplained,
        [
            ("1".to_owned(), Unexplained::ExtraBy("subscriptionid")),
            ("21".to_owned(), Unexplained::Field("ranking")),
        ]
    );
}
