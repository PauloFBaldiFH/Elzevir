// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's new-issue alert requests and letters written by the switch
//! (docs/specs/serials/history-and-alerts.md, item 30), with fictional rows.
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

/// A monthly frequency and a numbering pattern; subscriptions 1 (letter `SERIAL_ALERT`)
/// and 2 (no letter) receive record 501 at branch `CTR`. Patrons 1 and 2 asked for the
/// issues of 1, twice for patron 1, and patron 99, who did not come, too.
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
CREATE TABLE `alert` (`alertid` int, `borrowernumber` int, `type` varchar(10),
  `externalid` varchar(20));
INSERT INTO `alert` VALUES (11,2,'issue','1'),(12,1,'issue','1'),(13,99,'issue','1'),
  (14,1,'issue','1');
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

/// What the switch said of each subscription: whether it came before, the requests
/// written and the `alertid`s left out.
fn switch(store: &ElzevirStore, plan: &KohaPlan, at: Timestamp) -> Vec<(bool, usize, Vec<u64>)> {
    let (batch, _) = plan.subscriptions_batch();
    batch
        .into_iter()
        .map(|subscription| {
            let command = WriteCommand::Subscriptions(SubscriptionCommand::MigrateKoha {
                subscription: Box::new(subscription),
                at,
            });
            match submit(store, command) {
                WriteOutput::Subscriptions(SubscriptionOutput::Switched {
                    again,
                    alerts,
                    alerts_left,
                    ..
                }) => (again, alerts, alerts_left),
                other => panic!("unexpected answer {other:?}"),
            }
        })
        .collect()
}

/// The requests by Koha's numbers of subscription and patron, with when they were made.
fn requests(db: &Connection) -> Vec<(String, String, i64)> {
    let mut statement = db
        .prepare(
            "SELECT s.koha_key, p.koha_key, a.asked_at FROM serial_alerts a
             JOIN koha_keys s ON s.kind = 12 AND s.local_id = a.subscription_id
             JOIN koha_keys p ON p.kind = 2 AND p.local_id = a.patron_id
             ORDER BY 1, 2",
        )
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn offers(db: &Connection) -> Vec<bool> {
    let mut statement = db
        .prepare("SELECT offers_alerts FROM subscriptions ORDER BY id")
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn the_requests_come_with_their_subscription_at_the_switch_moment() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    let at = Timestamp::from_second(1_765_000_000).unwrap();
    assert_eq!(
        switch(&store, &plan, at),
        [(false, 2, vec![13]), (false, 0, vec![])]
    );
    assert_eq!(
        requests(&db),
        [
            ("1".to_owned(), "1".to_owned(), 1_765_000_000),
            ("1".to_owned(), "2".to_owned(), 1_765_000_000),
        ]
    );
    // The letter turned the box of alerts on; no letter leaves it off.
    assert_eq!(offers(&db), [true, false]);
    // A second switch leaves the subscriptions and their requests as they are.
    let later = Timestamp::from_second(1_766_000_000).unwrap();
    assert_eq!(
        switch(&store, &plan, later),
        [(true, 0, vec![]), (true, 0, vec![])]
    );
    assert_eq!(requests(&db).len(), 2);
}

#[test]
fn an_anonymized_patron_has_no_request() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    db.execute(
        "UPDATE patrons SET anonymized_at = 1 WHERE id =
             (SELECT local_id FROM koha_keys WHERE kind = 2 AND koha_key = '2')",
        [],
    )
    .unwrap();
    assert_eq!(
        switch(&store, &plan, Timestamp::UNIX_EPOCH),
        [(false, 1, vec![11, 13]), (false, 0, vec![])]
    );
    assert_eq!(requests(&db), [("1".to_owned(), "1".to_owned(), 0)]);
}

#[test]
fn the_verifier_finds_the_requests_the_switch_brought() {
    use elzevir_app::koha_verify::{Cause, SerialCause, SerialPart, Unexplained, alerts};

    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan, Timestamp::UNIX_EPOCH);
    let check = alerts(&plan, &store.koha_footprint().unwrap());
    assert_eq!((check.in_dump, check.arrived), (4, 2));
    assert!(check.unexplained.is_empty(), "{check:?}");
    let cause = |why| check.explained.get(&Cause::Serial(why)).cloned();
    assert_eq!(
        cause(SerialCause::Missing(SerialPart::Patron)),
        Some(vec!["13".to_owned()])
    );
    assert_eq!(
        cause(SerialCause::RepeatedAlert),
        Some(vec!["14".to_owned()])
    );

    // Anonymizing patron 2 removes the request, which the verifier explains; a request
    // the dump does not make is a difference named by its subscription.
    db.execute_batch(
        "UPDATE patrons SET anonymized_at = 1 WHERE id =
             (SELECT local_id FROM koha_keys WHERE kind = 2 AND koha_key = '2');
         DELETE FROM serial_alerts WHERE patron_id =
             (SELECT local_id FROM koha_keys WHERE kind = 2 AND koha_key = '2');
         INSERT INTO serial_alerts (patron_id, subscription_id, asked_at)
             SELECT p.local_id, s.local_id, 0 FROM koha_keys p, koha_keys s
             WHERE p.kind = 2 AND p.koha_key = '1' AND s.kind = 12 AND s.koha_key = '2';",
    )
    .unwrap();
    let check = alerts(&plan, &store.koha_footprint().unwrap());
    assert_eq!(
        check
            .explained
            .get(&Cause::Serial(SerialCause::PatronAnonymized)),
        Some(&vec!["11".to_owned()])
    );
    assert_eq!(
        check.unexplained,
        [("2".to_owned(), Unexplained::ExtraBy("subscriptionid"))]
    );
}
