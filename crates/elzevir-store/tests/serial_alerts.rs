// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alert requests in the store (docs/specs/serials/history-and-alerts.md, items
//! 18 to 25), with fictional patrons.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::serial_alerts::{
    MAX_REQUESTS, SerialAlertChange, SerialAlertCommand, SerialAlertOutput, SerialAlertRefusal,
    SerialAlerts, SerialAlertsError,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use serde_json::json;

const LIA: PatronId = PatronId(5);
const RUI: PatronId = PatronId(6);
const EVA: PatronId = PatronId(7);
/// Offers alerts.
const JOURNAL: SubscriptionId = SubscriptionId(1);
/// Offers alerts, at another branch.
const BULLETIN: SubscriptionId = SubscriptionId(2);
/// Does not offer alerts.
const QUIET: SubscriptionId = SubscriptionId(3);
/// May see and remove requests.
const DESK: StaffId = StaffId(1);
/// Has the staff interface only.
const READER: StaffId = StaffId(2);
const START: i64 = 1_796_000_000;

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash)
             VALUES (1, 'ana', 'fixture'), (2, 'rui', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'edit_patrons'),
             (2, 'staff_interface');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Norte');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
             VALUES (5, 'L-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01'),
                    (6, 'L-6', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-01-01'),
                    (7, 'L-7', 'Imaginária', NULL, 1, 1, '2026-01-01', '2027-01-01');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal'), (2, 'A bulletin');
         INSERT INTO instances (id, work_id, title)
             VALUES (10, 1, 'A fictional journal'), (20, 2, 'A bulletin');
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date,
             offers_alerts)
             VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15', 1),
                    (2, 20, 2, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15', 1),
                    (3, 20, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15', 0);",
    )
    .unwrap();
    (dir, store, db)
}

fn at(offset: i64) -> Timestamp {
    Timestamp::from_second(START + offset).unwrap()
}

fn change(
    store: &ElzevirStore,
    patron: PatronId,
    change: SerialAlertChange,
    offset: i64,
) -> Result<SerialAlertOutput, SerialAlertsError> {
    let command = SerialAlertCommand {
        patron,
        change,
        at: at(offset),
    };
    store.change_alerts(command, None)
}

fn ask(store: &ElzevirStore, patron: PatronId, subscription: SubscriptionId, offset: i64) {
    let asked = change(store, patron, SerialAlertChange::Ask(subscription), offset);
    assert_eq!(asked, Ok(SerialAlertOutput::Asked { again: false }));
}

fn asked(store: &ElzevirStore, patron: PatronId) -> Vec<(SubscriptionId, String, Timestamp)> {
    store
        .patron_alerts(patron)
        .unwrap()
        .into_iter()
        .map(|request| (request.subscription, request.branch, request.asked_at))
        .collect()
}

fn count(db: &rusqlite::Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_patron_asks_once_and_stops_and_staff_list_who_asked() {
    let (_dir, store, _db) = institution();
    ask(&store, LIA, JOURNAL, 0);
    ask(&store, LIA, BULLETIN, 10);
    ask(&store, EVA, JOURNAL, 20);
    ask(&store, RUI, JOURNAL, 30);
    // A repeat is no change, and keeps the first moment.
    assert_eq!(
        change(&store, LIA, SerialAlertChange::Ask(JOURNAL), 40),
        Ok(SerialAlertOutput::Asked { again: true })
    );
    assert_eq!(
        asked(&store, LIA),
        [
            (BULLETIN, "Norte".to_owned(), at(10)),
            (JOURNAL, "Central".to_owned(), at(0)),
        ]
    );
    let request = &store.patron_alerts(LIA).unwrap()[1];
    assert_eq!(request.title, "A fictional journal");
    assert_eq!(request.instance.0, 10);
    let who: Vec<(PatronId, String, String)> = store
        .subscription_alerts(JOURNAL)
        .unwrap()
        .into_iter()
        .map(|patron| (patron.patron, patron.name, patron.card))
        .collect();
    assert_eq!(
        who,
        [
            (LIA, "Fictícia, Lia".to_owned(), "L-5".to_owned()),
            (EVA, "Imaginária".to_owned(), "L-7".to_owned()),
            (RUI, "Inventada, Rui".to_owned(), "L-6".to_owned()),
        ]
    );
    assert_eq!(
        change(&store, LIA, SerialAlertChange::Stop(JOURNAL), 50),
        Ok(SerialAlertOutput::Stopped(1))
    );
    assert_eq!(
        change(&store, LIA, SerialAlertChange::Stop(JOURNAL), 60),
        Ok(SerialAlertOutput::Stopped(0))
    );
    assert_eq!(asked(&store, LIA).len(), 1);
}

#[test]
fn a_subscription_without_alerts_or_unknown_is_refused() {
    let (_dir, store, db) = institution();
    let refused = |patron, subscription| {
        change(&store, patron, SerialAlertChange::Ask(subscription), 0)
            .err()
            .unwrap()
    };
    assert_eq!(
        refused(LIA, QUIET),
        SerialAlertsError::Refused(SerialAlertRefusal::NotOffered(QUIET))
    );
    assert_eq!(
        refused(LIA, SubscriptionId(99)),
        SerialAlertsError::Refused(SerialAlertRefusal::UnknownSubscription(SubscriptionId(99)))
    );
    assert_eq!(
        refused(PatronId(99), JOURNAL),
        SerialAlertsError::Refused(SerialAlertRefusal::UnknownPatron(PatronId(99)))
    );
    // Turning the box off keeps the requests (item 19).
    ask(&store, LIA, JOURNAL, 0);
    db.execute(
        "UPDATE subscriptions SET offers_alerts = 0 WHERE id = 1",
        [],
    )
    .unwrap();
    assert_eq!(asked(&store, LIA).len(), 1);
    // Deleting the subscription deletes them.
    db.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM subscriptions WHERE id = 1;")
        .unwrap();
    assert!(asked(&store, LIA).is_empty());
}

#[test]
fn a_patron_has_at_most_five_hundred_requests() {
    let (_dir, store, db) = institution();
    let full = MAX_REQUESTS - 1;
    db.execute_batch(&format!(
        "WITH RECURSIVE n(i) AS (SELECT 100 UNION ALL SELECT i + 1 FROM n WHERE i < {})
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date,
             offers_alerts)
             SELECT i, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15', 1 FROM n;
         INSERT INTO serial_alerts (patron_id, subscription_id, asked_at)
             SELECT 5, id, {START} FROM subscriptions WHERE id >= 100;",
        99 + full
    ))
    .unwrap();
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM serial_alerts WHERE patron_id = 5"
        ),
        i64::try_from(full).unwrap()
    );
    ask(&store, LIA, JOURNAL, 0);
    assert_eq!(
        change(&store, LIA, SerialAlertChange::Ask(BULLETIN), 0),
        Err(SerialAlertsError::Refused(SerialAlertRefusal::TooMany))
    );
    // A repeat at the limit is still no change.
    assert_eq!(
        change(&store, LIA, SerialAlertChange::Ask(JOURNAL), 0),
        Ok(SerialAlertOutput::Asked { again: true })
    );
}

#[test]
fn staff_with_the_patrons_permission_stop_requests_but_never_ask() {
    let (_dir, store, db) = institution();
    ask(&store, LIA, JOURNAL, 0);
    ask(&store, LIA, BULLETIN, 0);
    let staff = |staff, change| {
        store.change_alerts(
            SerialAlertCommand {
                patron: LIA,
                change,
                at: at(5),
            },
            Some(staff),
        )
    };
    assert!(staff(DESK, SerialAlertChange::Ask(JOURNAL)).is_err());
    assert!(staff(READER, SerialAlertChange::Stop(JOURNAL)).is_err());
    assert_eq!(asked(&store, LIA).len(), 2);
    assert_eq!(
        staff(DESK, SerialAlertChange::Stop(JOURNAL)),
        Ok(SerialAlertOutput::Stopped(1))
    );
    assert_eq!(
        staff(DESK, SerialAlertChange::StopAll),
        Ok(SerialAlertOutput::Stopped(1))
    );
    // The audit keeps the subscription and the action, not the patron's name.
    let logged: Vec<(String, Option<i64>, String)> = db
        .prepare("SELECT kind, actor, command FROM audit_log WHERE kind = 'serial_alerts.change'")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(logged.len(), 4);
    assert_eq!(logged[2].1, Some(DESK.0));
    assert!(
        logged
            .iter()
            .all(|(_, _, command)| !command.contains("Fictícia"))
    );
}

#[test]
fn anonymizing_exporting_and_merging_carry_the_requests() {
    let (_dir, store, db) = institution();
    ask(&store, LIA, JOURNAL, 0);
    ask(&store, LIA, BULLETIN, 10);
    ask(&store, RUI, JOURNAL, -5);
    ask(&store, RUI, BULLETIN, 20);

    let document = store.export(LIA).unwrap().unwrap();
    assert_eq!(
        document["serial_alerts"],
        json!([
            {"title": "A fictional journal", "branch": "Central", "asked_at": START},
            {"title": "A bulletin", "branch": "Norte", "asked_at": START + 10},
        ])
    );

    // Rui merges into Lia: the journal once, with the earlier moment.
    store
        .submit(WriteCommand::Patrons(PatronCommand::Enrolment(
            EnrolmentCommand::Merge {
                keeper: LIA,
                cardnumber: "L-6".to_owned(),
                today: jiff::civil::date(2026, 12, 12),
            },
        )))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        asked(&store, LIA),
        [
            (BULLETIN, "Norte".to_owned(), at(10)),
            (JOURNAL, "Central".to_owned(), at(-5)),
        ]
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM serial_alerts WHERE patron_id = 6"
        ),
        0
    );

    let WriteOutput::Patrons(_) = store
        .submit(WriteCommand::Patrons(PatronCommand::Anonymize(LIA)))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("expected the patron anonymized");
    };
    assert!(asked(&store, LIA).is_empty());
}
