// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial subscriptions written by the switch (docs/specs/serials/subscriptions.md,
//! items 25 to 28), with fictional rows and those recorded on the oracle in
//! `data/koha-subscriptions-oracle.sql`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroU16;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::serials::{SerialCommand, SerialSettings};
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionCommand, SubscriptionId, SubscriptionLanguage, SubscriptionOutput,
    SubscriptionRefusal, Subscriptions, SwitchMissing, UnmappedTypes,
};
use elzevir_app::vendors::{VendorCommand, VendorId, VendorOutput};
use elzevir_domain::catalog::{MatchRule, PolicyId};
use elzevir_domain::serial::numbering::CalendarNames;
use elzevir_domain::serial::prediction::Length;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use rusqlite::Connection;

const ORACLE: &str = include_str!("data/koha-subscriptions-oracle.sql");
const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// A monthly frequency and a numbering pattern; subscription 1 receives record 501 at
/// branch `CTR`, shelved at `PER` in collection `REV`, where the counters stand at 7 after
/// three issues of 12, its new Items of item type `PERIOD` (a switched policy) and its
/// previous issues of `ANTIGO` (none); 2 names record 999, which did not come; 3 names branch `ZZZ`,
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
  `closed` int, `itemtype` varchar(10), `previousitemtype` varchar(10),
  `manualhistory` tinyint, `staffdisplaycount` varchar(10), `opacdisplaycount` varchar(10),
  `reneweddate` date);
INSERT INTO `subscription` VALUES
  (1,501,'CTR','PER','REV',1,'050 R454','Na hemeroteca.',NULL,7,1,'pt-BR',7,NULL,NULL,
   0,0,0,1,'2026-01-15','2026-01-15',12,0,0,'2027-01-15',5,'',0,0,'PERIOD','ANTIGO',
   1,'5','250','2026-01-10'),
  (2,999,'CTR',NULL,NULL,0,NULL,NULL,NULL,7,1,'en',1,NULL,NULL,0,0,0,1,'2026-01-15',
   '2026-01-15',12,0,0,'2027-01-15',0,'',0,0,NULL,NULL,0,NULL,NULL,NULL),
  (3,501,'ZZZ',NULL,NULL,0,NULL,NULL,NULL,7,1,'en',1,NULL,NULL,0,0,0,1,'2026-01-15',
   '2026-01-15',12,0,0,'2027-01-15',0,'',0,0,NULL,NULL,0,NULL,NULL,NULL),
  (4,501,'CTR',NULL,NULL,0,NULL,NULL,NULL,NULL,1,'en',1,NULL,NULL,0,0,0,1,'2026-01-15',
   '2026-01-15',12,0,0,'2027-01-15',0,'',0,0,NULL,NULL,0,NULL,NULL,NULL);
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
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Revista do vale');
         INSERT INTO circulation_policies (id, name) VALUES (30, 'Periódicos');
         INSERT INTO koha_codes (kind, local_id, code) VALUES (4, 30, 'PERIOD');",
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
                at: jiff::Timestamp::UNIX_EPOCH,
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
        (
            1,
            Ok(SubscriptionOutput::Switched {
                id, again: false, ..
            }),
        ),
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
    // Manual history and counts come; Koha's 250 becomes 100 (history-and-alerts.md,
    // item 14).
    assert_eq!(
        draft.history,
        HistorySettings {
            manual: true,
            staff_count: Some(5),
            opac_count: Some(100),
            offers_alerts: false,
        }
    );
    assert_eq!(subscription.in_unit.get(), 1);
    assert_eq!(subscription.end_date, Some(date(2027, 1, 15)));
    assert!(!subscription.closed);
    // Koha's `reneweddate` (renewal-and-expiry.md, item 20).
    assert_eq!(subscription.renewed_on, Some(date(2026, 1, 10)));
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
fn koha_item_types_become_the_policies_of_new_items_and_previous_issues() {
    let plan = the_plan();
    let (_dir, store, _db) = institution(&plan);
    let outcomes = switch(&store, &plan);
    let [
        (
            1,
            Ok(SubscriptionOutput::Switched {
                id,
                again: false,
                unmapped,
                vendor_missing: false,
                ..
            }),
        ),
        ..,
    ] = outcomes.as_slice()
    else {
        panic!("subscription 1 comes, got {outcomes:?}");
    };
    let draft = store.subscription(*id).unwrap().unwrap().draft;
    assert_eq!(draft.item_policy, Some(PolicyId(30)), "PERIOD is a policy");
    assert_eq!(draft.previous_policy, None, "ANTIGO names no policy");
    assert_eq!(
        *unmapped,
        UnmappedTypes {
            new_items: false,
            previous_issues: true
        },
        "the report lists ANTIGO"
    );
}

/// The plan with subscription 1 naming Koha vendor `vendor`; the dump has vendor 7,
/// inactive (docs/specs/acquisitions/vendors.md, item 13).
fn plan_naming_vendor(vendor: u64) -> KohaPlan {
    let serials = SERIALS
        .replace(
            "`reneweddate` date);",
            "`reneweddate` date, `aqbooksellerid` int);",
        )
        .replace(
            "1,'5','250','2026-01-10')",
            &format!("1,'5','250','2026-01-10',{vendor})"),
        )
        .replace("0,NULL,NULL,NULL)", "0,NULL,NULL,NULL,NULL)");
    let vendors = "CREATE TABLE `aqbooksellers` (`id` int, `name` longtext, `active` tinyint(4));
INSERT INTO `aqbooksellers` VALUES (7,'Agência Fictícia',0);";
    plan(
        format!("{PATRONS}\n{serials}\n{vendors}").as_bytes(),
        date(2026, 12, 11),
        &TimeZone::UTC,
    )
    .unwrap()
}

/// Switches the plan's vendors, answering the Elzevir number of each.
fn switch_vendors(store: &ElzevirStore, plan: &KohaPlan) -> Vec<VendorId> {
    plan.vendors_batch()
        .0
        .vendors
        .into_iter()
        .map(|vendor| {
            match submit(
                store,
                WriteCommand::Vendors(VendorCommand::MigrateKoha(Box::new(vendor))),
            ) {
                WriteOutput::Vendors(VendorOutput::Switched { id, .. }) => id,
                other => panic!("expected a switched vendor, got {other:?}"),
            }
        })
        .collect()
}

#[test]
fn a_koha_subscription_keeps_its_switched_vendor_even_inactive() {
    let plan = plan_naming_vendor(7);
    let (_dir, store, _db) = institution(&plan);
    let [vendor] = switch_vendors(&store, &plan)[..] else {
        panic!("one vendor comes");
    };
    let outcomes = switch(&store, &plan);
    let Some((
        1,
        Ok(SubscriptionOutput::Switched {
            id,
            vendor_missing: false,
            ..
        }),
    )) = outcomes.first()
    else {
        panic!("subscription 1 comes with its vendor, got {outcomes:?}");
    };
    let draft = store.subscription(*id).unwrap().unwrap().draft;
    assert_eq!(draft.vendor, Some(vendor));
    let (_, read) = plan.subscriptions_batch();
    assert!(
        read.left_out.is_empty(),
        "the vendor is no longer listed as not kept: {:?}",
        read.left_out
    );
}

#[test]
fn a_vendor_that_did_not_come_leaves_the_subscription_without_one() {
    let plan = plan_naming_vendor(8);
    let (_dir, store, _db) = institution(&plan);
    switch_vendors(&store, &plan);
    let outcomes = switch(&store, &plan);
    let Some((
        1,
        Ok(SubscriptionOutput::Switched {
            id,
            vendor_missing: true,
            ..
        }),
    )) = outcomes.first()
    else {
        panic!("subscription 1 comes without its vendor, got {outcomes:?}");
    };
    assert_eq!(store.subscription(*id).unwrap().unwrap().draft.vendor, None);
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

/// Koha's English names, as `C4::Serials::_numeration` prints them; the recording uses
/// no weekday or month names.
struct KohaNames;

impl CalendarNames for KohaNames {
    fn weekday(&self, index: u8, _short: bool) -> String {
        format!("weekday {index}")
    }

    fn month(&self, index: u8, _short: bool) -> String {
        format!("month {index}")
    }

    fn season(&self, index: u8, short: bool) -> String {
        let names = if short {
            ["Spr", "Sum", "Fal", "Win"]
        } else {
            ["Spring", "Summer", "Fall", "Winter"]
        };
        names
            .get(usize::from(index))
            .copied()
            .unwrap_or_default()
            .to_owned()
    }
}

/// The issues Elzevir predicts for a switched subscription: its first expected issue,
/// then each next one as receiving makes it, `count` in all.
fn predicted(
    store: &ElzevirStore,
    id: SubscriptionId,
    count: usize,
) -> (Vec<String>, Option<Date>) {
    let subscription = store.subscription(id).unwrap().unwrap();
    let draft = &subscription.draft;
    let rule = store
        .frequencies()
        .unwrap()
        .into_iter()
        .find(|frequency| frequency.id == draft.frequency)
        .unwrap()
        .rule;
    let pattern = store
        .patterns()
        .unwrap()
        .into_iter()
        .find(|pattern| pattern.id == draft.pattern)
        .unwrap()
        .pattern;
    let schedule = draft.terms.schedule(rule);
    let mut issue = draft.terms.first_expected();
    let mut issues = Vec::with_capacity(count);
    for _ in 0..count {
        let published = issue.date.published;
        issues.push(format!(
            "{published} {}",
            pattern.render(issue.values, published, &KohaNames)
        ));
        match schedule.next_issue(&pattern, issue) {
            Some(next) => issue = next,
            None => break,
        }
    }
    (issues, subscription.end_date)
}

#[test]
fn the_switch_predicts_the_issues_koha_predicted() {
    // Item 28: for each fictional subscription recorded on the oracle, the end date Koha
    // stored and the 24 issues Koha expected, one after the other as each arrived.
    let plan = plan(ORACLE.as_bytes(), date(2026, 12, 7), &TimeZone::UTC).unwrap();
    let (_dir, store, db) = institution(&plan);
    for (instance, biblionumber) in (1..=5).zip(990_101..) {
        db.execute(
            "INSERT INTO works (id, title) VALUES (?1, 'Ficticia')",
            [instance + 1],
        )
        .unwrap();
        db.execute(
            "INSERT INTO instances (id, work_id, title) VALUES (?1, ?2, 'Ficticia')",
            [instance + 100, instance + 1],
        )
        .unwrap();
        db.execute(
            "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, ?3)",
            rusqlite::params![
                MatchRule::KohaBiblionumber.code(),
                biblionumber.to_string(),
                instance + 100
            ],
        )
        .unwrap();
    }
    let outcomes = switch(&store, &plan);
    assert!(
        outcomes.len() == 5 && outcomes.iter().all(|(_, outcome)| outcome.is_ok()),
        "{outcomes:?}"
    );
    let stored = koha_end_dates();
    let recorded: Vec<&str> = ORACLE
        .lines()
        .filter_map(|line| line.strip_prefix("-- subscription "))
        .collect();
    assert_eq!(recorded.len(), 5, "every Koha subscription is recorded");
    for line in recorded {
        let (koha_id, issues) = line.split_once(" issues: ").unwrap();
        let expected: Vec<&str> = issues.split(" | ").collect();
        let id = SubscriptionId(one(
            &db,
            &format!("SELECT local_id FROM koha_keys WHERE kind = 12 AND koha_key = '{koha_id}'"),
        ));
        let (issues, end) = predicted(&store, id, expected.len());
        assert_eq!(issues, expected, "Koha subscription {koha_id}");
        assert_eq!(
            end,
            stored.get(koha_id).copied(),
            "Koha subscription {koha_id}'s end date"
        );
    }
}

/// The end date Koha stored for each subscription of the recording, by Koha number.
fn koha_end_dates() -> std::collections::BTreeMap<String, Date> {
    let plan = plan(ORACLE.as_bytes(), date(2026, 12, 7), &TimeZone::UTC).unwrap();
    plan.subscriptions
        .iter()
        .filter_map(|row| row.end.map(|end| (row.id.to_string(), end)))
        .collect()
}

#[test]
fn the_verifier_finds_the_switched_serials_as_the_dump_has_them() {
    use elzevir_app::koha_migration::SubscriptionLeftOut;
    use elzevir_app::koha_verify::{
        Cause, SerialCause, SerialPart, Unexplained, frequencies, patterns, subscriptions,
    };

    let plan = the_plan();
    let (_dir, store, db) = institution(&plan);
    // The verifier finds records by the switch's import identities
    // (koha-verification.md, item 7).
    db.execute_batch(
        "INSERT INTO import_identities (origin, entity, system, external_id, instance_id)
         VALUES ('koha', 'instance', 'koha.biblionumber', '501', 10);",
    )
    .unwrap();
    switch(&store, &plan);
    let found = store.koha_footprint().unwrap();
    for check in [frequencies(&plan, &found), patterns(&plan, &found)] {
        assert_eq!((check.in_dump, check.arrived), (1, 1), "{check:?}");
        assert!(check.unexplained.is_empty(), "{check:?}");
    }
    let check = subscriptions(&plan, &found);
    assert_eq!((check.in_dump, check.arrived), (4, 1));
    assert!(check.unexplained.is_empty(), "{check:?}");
    let explained = |cause: SerialCause| check.explained.get(&Cause::Serial(cause)).cloned();
    assert_eq!(
        explained(SerialCause::Missing(SerialPart::Record)),
        Some(vec!["2".to_owned()])
    );
    assert_eq!(
        explained(SerialCause::Missing(SerialPart::Branch)),
        Some(vec!["3".to_owned()])
    );
    assert_eq!(
        explained(SerialCause::Subscription(SubscriptionLeftOut::NoFrequency)),
        Some(vec!["4".to_owned()])
    );

    // A changed grace period, a lost renewal day and a changed rule are differences.
    db.execute_batch(
        "UPDATE subscriptions SET grace_days = 9;
         DELETE FROM subscription_renewals;
         UPDATE serial_frequencies SET units_per_issue = 2
         WHERE id = (SELECT local_id FROM koha_keys WHERE kind = 9);",
    )
    .unwrap();
    let found = store.koha_footprint().unwrap();
    assert_eq!(
        subscriptions(&plan, &found).unexplained,
        [
            ("1".to_owned(), Unexplained::Field("reneweddate")),
            ("1".to_owned(), Unexplained::Field("graceperiod")),
        ]
    );
    let changed = frequencies(&plan, &found).unexplained;
    assert!(
        changed.contains(&("7".to_owned(), Unexplained::Field("unitsperissue"))),
        "{changed:?}"
    );
}
