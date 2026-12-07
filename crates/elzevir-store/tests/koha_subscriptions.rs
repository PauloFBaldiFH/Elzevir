// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial subscriptions written by the switch (docs/specs/serials/subscriptions.md,
//! items 25 to 27), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroU16;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::serials::SerialCommand;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionLanguage, SubscriptionOutput, SubscriptionRefusal,
    Subscriptions, SwitchMissing,
};
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::serial::prediction::Length;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// A monthly frequency and a numbering pattern; subscription 1 receives record 501 at
/// branch `CTR`, shelved at `PER` in collection `REV`, where the counters stand at 7 after
/// three issues of 12; 2 names record 999, which did not come; 3 names branch `ZZZ`,
/// which the library does not have; 4 has no frequency.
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
  `branchcode` varchar(10), `location` varchar(80), `ccode` varchar(80),
  `serialsadditems` tinyint, `callnumber` mediumtext, `notes` longtext,
  `internalnotes` longtext, `periodicity` int, `numberpattern` int, `locale` varchar(80),
  `lastvalue1` int, `lastvalue2` int, `lastvalue3` int, `innerloop1` int,
  `innerloop2` int, `innerloop3` int, `countissuesperunit` int, `firstacquidate` date,
  `startdate` date, `numberlength` int, `weeklength` int, `monthlength` int,
  `enddate` date, `graceperiod` int, `irregularity` mediumtext, `skip_serialseq` tinyint,
  `closed` int);
INSERT INTO `subscription` VALUES
  (1,501,'CTR','PER','REV',1,'050 R454','Na hemeroteca.',NULL,7,1,'pt-BR',7,NULL,NULL,
   0,0,0,1,'2026-01-15','2026-01-15',12,0,0,'2027-01-15',5,'',0,0),
  (2,999,'CTR',NULL,NULL,0,NULL,NULL,NULL,7,1,'en',1,NULL,NULL,0,0,0,1,'2026-01-15',
   '2026-01-15',12,0,0,'2027-01-15',0,'',0,0),
  (3,501,'ZZZ',NULL,NULL,0,NULL,NULL,NULL,7,1,'en',1,NULL,NULL,0,0,0,1,'2026-01-15',
   '2026-01-15',12,0,0,'2027-01-15',0,'',0,0),
  (4,501,'CTR',NULL,NULL,0,NULL,NULL,NULL,NULL,1,'en',1,NULL,NULL,0,0,0,1,'2026-01-15',
   '2026-01-15',12,0,0,'2027-01-15',0,'',0,0);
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

/// A library with Koha's branches, frequencies and patterns, and the record of Koha's
/// 501.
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

/// Switches each subscription of the plan: what became of it, by Koha number.
fn switch(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Vec<(u64, Result<SubscriptionOutput, SubscriptionRefusal>)> {
    let (batch, _) = plan.subscriptions_batch();
    batch
        .into_iter()
        .map(|subscription| {
            let koha_id = subscription.koha_id;
            let command = WriteCommand::Subscriptions(SubscriptionCommand::MigrateKoha {
                subscription: Box::new(subscription),
            });
            let outcome = match store.submit(command).unwrap().wait() {
                Ok(WriteOutput::Subscriptions(output)) => Ok(output),
                Err(CommandFailed::Rejected(WriteRefusal::Subscriptions(why))) => Err(why),
                other => panic!("unexpected answer {other:?}"),
            };
            (koha_id, outcome)
        })
        .collect()
}

fn one(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_koha_subscription_comes_where_its_counters_stand() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    let outcomes = switch(&store, &plan);
    let [
        (1, Ok(SubscriptionOutput::Switched { id, again: false })),
        ..,
    ] = outcomes.as_slice()
    else {
        panic!("subscription 1 comes, got {outcomes:?}");
    };
    let subscription = store.subscription(*id).unwrap().unwrap();
    let draft = &subscription.draft;
    assert_eq!(draft.instance.0, 10);
    assert_eq!(
        draft.branch.0,
        one(
            &db,
            "SELECT local_id FROM koha_codes WHERE kind = 1 AND code = 'CTR'"
        )
    );
    let place = draft.sublocation.unwrap().0;
    assert_eq!(
        one(
            &db,
            &format!(
                "SELECT count(*) FROM koha_codes WHERE kind = 2 AND local_id = {place} AND code = 'PER'"
            )
        ),
        1,
        "the shelving place is the branch's with Koha's code"
    );
    assert!(draft.collection.is_some());
    assert!(draft.adds_items);
    assert_eq!(draft.language, Some(SubscriptionLanguage::Portuguese));
    assert_eq!(
        draft.frequency.0,
        one(
            &db,
            "SELECT local_id FROM koha_keys WHERE kind = 9 AND koha_key = '7'"
        )
    );
    assert_eq!(
        draft.pattern.0,
        one(
            &db,
            "SELECT local_id FROM koha_keys WHERE kind = 10 AND koha_key = '1'"
        )
    );
    assert_eq!(draft.terms.values, [7, 0, 0]);
    assert_eq!(
        draft.terms.length,
        Some(Length::Issues(NonZeroU16::new(12).unwrap()))
    );
    assert_eq!(draft.terms.call_number.as_deref(), Some("050 R454"));
    assert_eq!(draft.terms.grace_days, 5);
    assert_eq!(subscription.in_unit.get(), 1);
    assert_eq!(subscription.end_date, Some(date(2027, 1, 15)));
    assert!(!subscription.closed);
    assert_eq!(
        subscription.expected, None,
        "Koha's issues come with task 10.3"
    );
    assert_eq!(
        one(
            &db,
            "SELECT local_id FROM koha_keys WHERE kind = 12 AND koha_key = '1'"
        ),
        id.0
    );
    assert_eq!(
        one(
            &db,
            "SELECT count(*) FROM entity_classes c JOIN ontology_names n ON n.id = c.class
             WHERE c.subject_id = 1 AND n.name = 'Serial'"
        ),
        1,
        "the Work becomes a bf:Serial"
    );
    assert_eq!(
        one(
            &db,
            "SELECT count(*) FROM effect_outbox WHERE kind = 'serials.reindex_subscription'"
        ),
        1
    );
}

#[test]
fn a_subscription_whose_record_branch_or_frequency_did_not_come_is_left_out() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    let (batch, read) = plan.subscriptions_batch();
    assert_eq!(batch.len(), 3, "4 has no frequency and stops at reading");
    assert_eq!(read.refused.len(), 1);
    let refused: Vec<_> = switch(&store, &plan)
        .into_iter()
        .filter_map(|(koha_id, outcome)| outcome.err().map(|why| (koha_id, why)))
        .collect();
    assert_eq!(
        refused,
        [
            (2, SubscriptionRefusal::NotSwitched(SwitchMissing::Record)),
            (3, SubscriptionRefusal::NotSwitched(SwitchMissing::Branch)),
        ]
    );
    assert_eq!(one(&db, "SELECT count(*) FROM subscriptions"), 1);
    assert_eq!(
        one(&db, "SELECT count(*) FROM koha_keys WHERE kind = 12"),
        1
    );
    assert_eq!(
        one(
            &db,
            "SELECT count(*) FROM audit_log WHERE kind = 'subscriptions.migrate_koha'"
        ),
        1,
        "a refused subscription leaves no audit entry"
    );
}

#[test]
fn switching_again_leaves_the_subscription_as_it_is() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let before = one(&db, "SELECT row_version FROM subscriptions");
    let again = switch(&store, &plan);
    assert!(matches!(
        again.first(),
        Some((1, Ok(SubscriptionOutput::Switched { again: true, .. })))
    ));
    assert_eq!(one(&db, "SELECT count(*) FROM subscriptions"), 1);
    assert_eq!(one(&db, "SELECT row_version FROM subscriptions"), before);
}

#[test]
fn a_retired_frequency_still_serves_koha_subscriptions() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    db.execute_batch(
        "UPDATE serial_frequencies SET state = 'retired'
         WHERE id = (SELECT local_id FROM koha_keys WHERE kind = 9 AND koha_key = '7')",
    )
    .unwrap();
    let outcomes = switch(&store, &plan);
    assert!(matches!(
        outcomes.first(),
        Some((1, Ok(SubscriptionOutput::Switched { again: false, .. })))
    ));
}

#[test]
fn the_audit_entry_keeps_no_koha_number() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    switch(&store, &plan);
    let payload: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'subscriptions.migrate_koha'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!payload.contains("501"), "{payload}");
    assert!(!payload.contains("hemeroteca"), "{payload}");
}
