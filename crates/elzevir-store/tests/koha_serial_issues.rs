// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial issues, their Items and lists written by the switch
//! (docs/specs/serials/receiving.md, item 24), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::serial_issues::{
    IssueCommand, IssueOutput, IssueRefusal, IssuesSwitched, SerialIssues,
};
use elzevir_app::serials::SerialCommand;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::catalog::MatchRule;
use elzevir_domain::serial::receiving::{IssueState, Missing};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// A monthly subscription 1 of record 501 whose counters stand at 4, with issues 1 to 3
/// arrived, missing (damaged) and claimed twice, and 4 expected; Koha's Items 801 and 802
/// belong to issue 1 and 803, which the switch did not bring, to issue 2. Subscription 2
/// names record 999, which did not come, and has an issue of its own.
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
  `branchcode` varchar(10), `periodicity` int, `numberpattern` int, `locale` varchar(80),
  `lastvalue1` int, `innerloop1` int, `countissuesperunit` int, `firstacquidate` date,
  `startdate` date, `numberlength` int, `weeklength` int, `monthlength` int,
  `enddate` date, `graceperiod` int, `irregularity` mediumtext, `skip_serialseq` tinyint,
  `closed` int);
INSERT INTO `subscription` VALUES
  (1,501,'CTR',7,1,'pt-BR',4,0,1,'2026-01-15','2026-01-15',12,0,0,'2027-01-15',5,'',0,0),
  (2,999,'CTR',7,1,'pt-BR',1,0,1,'2026-01-15','2026-01-15',12,0,0,'2027-01-15',5,'',0,0);
CREATE TABLE `serial` (`serialid` int, `biblionumber` int, `subscriptionid` int,
  `serialseq` varchar(100), `serialseq_x` varchar(100), `serialseq_y` varchar(100),
  `serialseq_z` varchar(100), `status` tinyint, `planneddate` date, `publisheddate` date,
  `publisheddatetext` varchar(100), `notes` mediumtext, `claimdate` date,
  `claims_count` int, `routingnotes` mediumtext);
INSERT INTO `serial` VALUES
  (11,501,1,'No. 1','1',NULL,NULL,2,'2026-01-15','2026-01-10','janeiro',NULL,NULL,0,NULL),
  (12,501,1,'No. 2','2',NULL,NULL,43,'2026-02-15','2026-02-15',NULL,'Capa rasgada.',NULL,0,NULL),
  (13,501,1,'No. 3','3',NULL,NULL,7,'2026-03-15','2026-03-15',NULL,NULL,'2026-04-20',2,NULL),
  (14,501,1,'No. 4','4',NULL,NULL,1,'2026-04-15','2026-04-15',NULL,NULL,NULL,0,NULL),
  (21,999,2,'No. 1','1',NULL,NULL,2,'2026-01-15','2026-01-15',NULL,NULL,NULL,0,NULL);
CREATE TABLE `serialitems` (`itemnumber` int, `serialid` int);
INSERT INTO `serialitems` VALUES (801,11),(802,11),(803,12);
CREATE TABLE `subscriptionhistory` (`subscriptionid` int, `histstartdate` date,
  `histenddate` date, `missinglist` longtext, `recievedlist` longtext, `opacnote` text,
  `librariannote` text);
INSERT INTO `subscriptionhistory` VALUES
  (1,'2026-01-15','2026-12-31','No. 2','No. 1; No. 3','Na hemeroteca.','Doação fictícia.');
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

/// A library with Koha's branches, frequencies, patterns and subscription 1, the record
/// of Koha's 501 and Items for Koha's 801 and 802.
fn institution(plan: &KohaPlan) -> (tempfile::TempDir, ElzevirStore, Connection, SubscriptionId) {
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
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Revista do vale');
         INSERT INTO circulation_policies (id, name) VALUES (30, 'Periódicos');
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
             SELECT n, 10, b.id, b.id, 30 FROM (SELECT 1 AS n UNION SELECT 2),
                 (SELECT id FROM branches ORDER BY id LIMIT 1) AS b;
         INSERT INTO item_origins (origin, system, external_id, item_id)
             VALUES ('dump', 'koha.itemnumber', '801', 1), ('dump', 'koha.itemnumber', '802', 2);",
    )
    .unwrap();
    db.execute(
        "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, '501', 10)",
        [MatchRule::KohaBiblionumber.code()],
    )
    .unwrap();
    let (subscriptions, _) = plan.subscriptions_batch();
    let mut switched = None;
    for subscription in subscriptions {
        let answer = store
            .submit(WriteCommand::Subscriptions(
                SubscriptionCommand::MigrateKoha {
                    subscription: Box::new(subscription),
                    at: jiff::Timestamp::UNIX_EPOCH,
                },
            ))
            .unwrap()
            .wait();
        if let Ok(WriteOutput::Subscriptions(SubscriptionOutput::Switched { id, .. })) = answer {
            switched = Some(id);
        }
    }
    (dir, store, db, switched.unwrap())
}

/// Switches each subscription's issues: what became of them, by Koha number.
fn switch(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Vec<(u64, Result<IssuesSwitched, IssueRefusal>)> {
    let (batch, _) = plan.issues_batch();
    batch
        .into_iter()
        .map(|issues| {
            let koha_id = issues.subscription;
            let command = WriteCommand::Issues(IssueCommand::MigrateKoha(Box::new(issues)));
            let outcome = match store.submit(command).unwrap().wait() {
                Ok(WriteOutput::Issues(IssueOutput::Switched(switched))) => Ok(switched),
                Err(CommandFailed::Rejected(WriteRefusal::Issues(why))) => Err(why),
                other => panic!("unexpected answer {other:?}"),
            };
            (koha_id, outcome)
        })
        .collect()
}

#[test]
fn koha_issues_come_with_their_items_and_lists() {
    let plan = the_plan();
    let (_dir, store, db, subscription) = institution(&plan);
    let outcomes = switch(&store, &plan);
    assert_eq!(
        outcomes,
        [
            (
                1,
                Ok(IssuesSwitched {
                    again: false,
                    written: 4,
                    linked: 2,
                    unlinked: vec![803],
                })
            ),
            (2, Err(IssueRefusal::UnknownSubscription)),
        ]
    );
    let issues = store.issues(subscription).unwrap();
    let mut shown: Vec<(Option<&str>, IssueState, u32)> = issues
        .iter()
        .map(|issue| (issue.number.as_deref(), issue.state, issue.items))
        .collect();
    shown.reverse();
    assert_eq!(
        shown,
        [
            (Some("No. 1"), IssueState::Arrived, 2),
            (Some("No. 2"), IssueState::Missing(Missing::Damaged), 0),
            (Some("No. 3"), IssueState::Claimed, 0),
            (Some("No. 4"), IssueState::Expected, 0),
        ]
    );
    let first = issues.last().unwrap();
    assert_eq!(first.published, Some(date(2026, 1, 10)));
    assert_eq!(first.published_on.as_deref(), Some("janeiro"));
    assert_eq!(first.values, [1, 0, 0]);
    let damaged = &issues[2];
    assert_eq!(damaged.note.as_deref(), Some("Capa rasgada."));
    let claimed: (i64, String) = db
        .query_row(
            "SELECT claims, claimed_on FROM serial_issues WHERE number = 'No. 3'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(claimed, (2, "2026-04-20".to_owned()));
    let lists = store.history(subscription).unwrap();
    assert_eq!(
        (lists.received.as_str(), lists.missing.as_str()),
        ("No. 1; No. 3", "No. 2")
    );
    // The history's dates and notes come too (history-and-alerts.md, item 14).
    let history = store.subscription_history(subscription).unwrap().unwrap();
    assert_eq!(
        (history.start, history.end),
        (Some(date(2026, 1, 15)), Some(date(2026, 12, 31)))
    );
    assert_eq!(history.public_note.as_deref(), Some("Na hemeroteca."));
    assert_eq!(history.staff_note.as_deref(), Some("Doação fictícia."));
    // Koha's numbers stay at the edge, kind 19.
    let keys: Vec<String> = db
        .prepare("SELECT koha_key FROM koha_keys WHERE kind = 19 ORDER BY local_id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(keys, ["11", "12", "13", "14"]);
}

#[test]
fn switching_again_leaves_the_issues_as_they_are() {
    let plan = the_plan();
    let (_dir, store, db, subscription) = institution(&plan);
    switch(&store, &plan);
    let before = store.issues(subscription).unwrap();
    let outcomes = switch(&store, &plan);
    assert_eq!(
        outcomes[0],
        (
            1,
            Ok(IssuesSwitched {
                again: true,
                ..IssuesSwitched::default()
            })
        )
    );
    assert_eq!(store.issues(subscription).unwrap(), before);
    let links: i64 = db
        .query_row("SELECT count(*) FROM serial_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(links, 2);
}

#[test]
fn a_subscription_with_issues_of_its_own_keeps_them() {
    let plan = the_plan();
    let (_dir, store, db, subscription) = institution(&plan);
    db.execute(
        "INSERT INTO serial_issues (subscription_id, status, planned, value_x, value_y,
             value_z)
         VALUES (?1, 'expected', '2026-05-15', 5, 0, 0)",
        [subscription.0],
    )
    .unwrap();
    let outcomes = switch(&store, &plan);
    assert!(matches!(&outcomes[0], (1, Ok(switched)) if switched.again));
    assert_eq!(store.issues(subscription).unwrap().len(), 1);
}

#[test]
fn the_verifier_finds_the_switched_issues_items_and_history() {
    use elzevir_app::koha_verify::{
        Cause, SerialCause, SerialPart, Unexplained, histories, issue_items, issues,
    };

    let plan = the_plan();
    let (_dir, store, db, _) = institution(&plan);
    switch(&store, &plan);
    let found = store.koha_footprint().unwrap();
    let missing = |part| Cause::Serial(SerialCause::Missing(part));
    let check = issues(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (5, 4));
    assert!(check.unexplained.is_empty(), "{check:?}");
    assert_eq!(
        check.explained.get(&missing(SerialPart::Subscription)),
        Some(&vec!["21".to_owned()])
    );
    let check = issue_items(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (3, 2));
    assert!(check.unexplained.is_empty(), "{check:?}");
    assert_eq!(
        check.explained.get(&missing(SerialPart::Item)),
        Some(&vec!["803".to_owned()])
    );
    let check = histories(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (1, 1));
    assert!(check.unexplained.is_empty(), "{check:?}");

    // A changed claim count, an Item unlinked and a changed list are differences.
    db.execute_batch(
        "UPDATE serial_issues SET claims = 3 WHERE number = 'No. 3';
         DELETE FROM serial_items WHERE item_id = 2;
         UPDATE subscription_history SET missing = '';",
    )
    .unwrap();
    let found = store.koha_footprint().unwrap();
    assert_eq!(
        issues(&plan, &found).unexplained,
        [("13".to_owned(), Unexplained::Field("claims_count"))]
    );
    assert_eq!(
        issue_items(&plan, &found).unexplained,
        [("802".to_owned(), Unexplained::Missing)]
    );
    assert_eq!(
        histories(&plan, &found).unexplained,
        [("1".to_owned(), Unexplained::Field("missinglist"))]
    );
}
