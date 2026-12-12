// SPDX-License-Identifier: GPL-3.0-or-later
//! The alerts of a new serial issue, queued when the expected issue arrives
//! (docs/specs/serials/history-and-alerts.md, items 26 to 29).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::serial_issues::{
    Generate, Issue, IssueAction, IssueChange, IssueCommand, IssueOutput, IssueRefusal,
    IssuesError, SerialIssues,
};
use elzevir_app::serial_items::ReceivedItems;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::names::{NameTable, Numbering};
use elzevir_domain::serial::numbering::CalendarNames;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::{Date, date};

const LIBRARIAN: StaffId = StaffId(1);
const MONTHLY: FrequencyId = FrequencyId(7);
const NUMBER: PatternId = PatternId(1);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: rusqlite::Connection,
}

/// A library with two branches and four fictional patrons of the annex: Ana by e-mail and
/// to the phone, Bia by e-mail with no address, Caio who turned the message off, and Duda,
/// anonymized.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'receive_issues');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');
         INSERT INTO works (id, title) VALUES (1, 'Revista Fictícia');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Revista Fictícia');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adulto', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, email, mobile_number,
                              branch_id, category_id, enrolled, expires, anonymized_at)
         VALUES (1, 'F001', 'Souza', 'Ana', 'ana@example.org', '+5544998765432', 2, 1,
                 '2026-01-01', '2027-12-31', NULL),
                (2, 'F002', 'Lima', 'Bia', NULL, NULL, 2, 1, '2026-01-01', '2027-12-31', NULL),
                (3, 'F003', 'Rocha', 'Caio', 'caio@example.org', NULL, 2, 1, '2026-01-01',
                 '2027-12-31', NULL),
                (4, 'F004', 'Anon', NULL, NULL, NULL, 2, 1, '2026-01-01', '2027-12-31',
                 '2026-06-01');
         INSERT INTO due_notice_preferences (patron_id, kind, digest, email, sms)
         VALUES (1, 'SERIAL', 0, 1, 1), (2, 'SERIAL', 0, 1, 0), (4, 'SERIAL', 0, 1, 0);",
    )
    .unwrap();
    Library {
        _dir: dir,
        store,
        db,
    }
}

/// A monthly subscription of the central branch, with every patron asking for its alerts;
/// `offers` turns its box on.
fn subscribe(library: &Library, offers: bool) -> SubscriptionId {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance: InstanceId(10),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: MONTHLY,
        pattern: NUMBER,
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    let SubscriptionOutput::Saved { id, .. } =
        Subscriptions::change(&library.store, LIBRARIAN, command).unwrap()
    else {
        panic!("no subscription");
    };
    library
        .db
        .execute_batch(&format!(
            "UPDATE subscriptions SET offers_alerts = {offers} WHERE id = {id};
             INSERT INTO serial_alerts (patron_id, subscription_id, asked_at)
             VALUES (2, {id}, 100), (1, {id}, 200), (3, {id}, 300), (4, {id}, 400);",
            offers = i64::from(offers),
            id = id.0,
        ))
        .unwrap();
    id
}

fn at() -> Zoned {
    "2026-02-16T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

fn send(library: &Library, command: IssueCommand) -> Result<IssueOutput, IssueRefusal> {
    SerialIssues::change(&library.store, LIBRARIAN, command).map_err(|error| match error {
        IssuesError::Refused(refusal) => refusal,
        other => panic!("unexpected failure: {other}"),
    })
}

fn expected(library: &Library, id: SubscriptionId) -> Issue {
    library
        .store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap()
}

fn edit(number: &str, published: Option<Date>, state: IssueState) -> IssueEdit {
    IssueEdit {
        number: number.to_owned(),
        planned: published,
        published,
        published_on: None,
        note: None,
        state,
    }
}

/// Changes `issue` to `edit` as the receiving form does, at `at`.
fn change(
    library: &Library,
    id: SubscriptionId,
    (issue, row_version): (&Issue, i64),
    edit: IssueEdit,
    at: Option<Zoned>,
) -> Result<IssueOutput, IssueRefusal> {
    send(
        library,
        IssueCommand::Change {
            subscription: id,
            changes: vec![IssueChange {
                issue: issue.id,
                row_version,
                action: IssueAction::Edit(edit),
            }],
            skipped: 0,
            carry_notes: false,
            added: None,
            items: ReceivedItems::default(),
            at,
        },
    )
}

/// Receives the expected issue as `number` on its planned date.
fn receive(library: &Library, id: SubscriptionId, number: &str) {
    let issue = expected(library, id);
    let published = issue.planned;
    change(
        library,
        id,
        (&issue, issue.row_version),
        edit(number, published, IssueState::Arrived),
        Some(at()),
    )
    .unwrap();
}

/// Plain names; the alerts do not depend on them.
struct Plain;

impl CalendarNames for Plain {
    fn weekday(&self, index: u8, _short: bool) -> String {
        format!("d{index}")
    }

    fn month(&self, index: u8, _short: bool) -> String {
        format!("m{index}")
    }

    fn season(&self, index: u8, _short: bool) -> String {
        format!("s{index}")
    }
}

fn generate(library: &Library, id: SubscriptionId, generate: Generate) {
    let command = IssueCommand::Generate {
        subscription: id,
        generate,
        skipped: 0,
        carry_notes: false,
        today: date(2026, 6, 1),
        planned_today: false,
        numbering: Box::new(Numbering {
            names: NameTable::from_names(&Plain),
            factory_formula: Some("Nº {X}".to_owned()),
        }),
        at: Some(at()),
    };
    send(library, command).unwrap();
}

/// The alerts queued: patron, branch, transport, address, status, day, and the kept issue.
type Queued = (i64, i64, String, Option<String>, String, String, String);

fn queued(library: &Library) -> Vec<Queued> {
    let mut statement = library
        .db
        .prepare(
            "SELECT n.patron_id, n.branch_id, n.transport, n.to_address, n.status, n.day,
                    a.title || ' | ' || a.issue || ' | ' || coalesce(a.published, '-')
                        || ' | ' || a.branch
             FROM notices n JOIN notice_serial_issues a ON a.notice_id = n.id
             WHERE n.kind = 'SERIAL_ALERT' ORDER BY n.id",
        )
        .unwrap();
    statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// Items 26 and 28: the expected issue received as arrived alerts every patron who asked,
/// first asked first, by each transport of the message and from the patron's branch; a
/// patron without the address gets it as failed, one who turned the message off or was
/// anonymized gets none. Each alert keeps the issue as it arrived.
#[test]
fn an_expected_issue_that_arrives_alerts_each_patron_who_asked() {
    let library = library();
    let id = subscribe(&library, true);
    receive(&library, id, "v. 1, n. 1");
    let kept = "Revista Fictícia | v. 1, n. 1 | 2026-01-15 | Central".to_owned();
    let day = "2026-02-16".to_owned();
    assert_eq!(
        queued(&library),
        [
            (
                2,
                2,
                "email".to_owned(),
                None,
                "failed".to_owned(),
                day.clone(),
                kept.clone()
            ),
            (
                1,
                2,
                "email".to_owned(),
                Some("ana@example.org".to_owned()),
                "pending".to_owned(),
                day.clone(),
                kept.clone()
            ),
            (
                1,
                2,
                "mobile".to_owned(),
                Some("+5544998765432".to_owned()),
                "pending".to_owned(),
                day,
                kept
            ),
        ]
    );
}

/// Item 18: a subscription that does not offer alerts sends none, whoever asked.
#[test]
fn a_subscription_without_the_box_sends_nothing() {
    let library = library();
    let id = subscribe(&library, false);
    receive(&library, id, "v. 1, n. 1");
    assert!(queued(&library).is_empty());
}

/// Item 26: "generate next" with a count of arrived issues alerts once for each, with the
/// number the list reads; marking late sends nothing.
#[test]
fn generate_next_alerts_once_for_each_arrived_issue_and_never_for_late() {
    let library = library();
    let id = subscribe(&library, true);
    generate(&library, id, Generate::Late);
    assert!(queued(&library).is_empty());
    generate(&library, id, Generate::Arrived(2));
    let issues: Vec<String> = queued(&library)
        .into_iter()
        .filter(|row| row.0 == 1 && row.2 == "email")
        .map(|row| row.6)
        .collect();
    assert_eq!(
        issues,
        [
            "Revista Fictícia | Nº 2 | 2026-02-15 | Central",
            "Revista Fictícia | Nº 3 | 2026-03-15 | Central"
        ]
    );
    // Bia's failed e-mail and Ana's two transports, for each of the two issues.
    assert_eq!(queued(&library).len(), 6);
}

/// Item 26: a late issue that later arrives, an issue added as arrived and a change of an
/// issue already arrived send nothing; nor does a command logged without its time.
#[test]
fn only_the_expected_issue_arriving_sends() {
    let library = library();
    let id = subscribe(&library, true);
    let first = expected(&library, id);
    let published = first.planned;
    change(
        &library,
        id,
        (&first, first.row_version),
        edit("v. 1, n. 1", published, IssueState::Late),
        Some(at()),
    )
    .unwrap();
    let late = library
        .store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|issue| issue.id == first.id)
        .unwrap();
    change(
        &library,
        id,
        (&late, late.row_version),
        edit("v. 1, n. 1", published, IssueState::Arrived),
        Some(at()),
    )
    .unwrap();
    assert!(queued(&library).is_empty());
    let added = IssueCommand::Change {
        subscription: id,
        changes: Vec::new(),
        skipped: 0,
        carry_notes: false,
        added: Some(edit("extra", Some(date(2026, 1, 20)), IssueState::Arrived)),
        items: ReceivedItems::default(),
        at: Some(at()),
    };
    send(&library, added).unwrap();
    assert!(queued(&library).is_empty());
    let next = expected(&library, id);
    let next_published = next.planned;
    change(
        &library,
        id,
        (&next, next.row_version),
        edit("v. 1, n. 2", next_published, IssueState::Arrived),
        None,
    )
    .unwrap();
    assert!(queued(&library).is_empty());
}

/// Item 29: a refused change queues nothing.
#[test]
fn a_refused_change_queues_nothing() {
    let library = library();
    let id = subscribe(&library, true);
    let issue = expected(&library, id);
    let published = issue.planned;
    let stale = change(
        &library,
        id,
        (&issue, issue.row_version - 1),
        edit("v. 1, n. 1", published, IssueState::Arrived),
        Some(at()),
    );
    assert!(matches!(stale, Err(IssueRefusal::Stale(_))), "{stale:?}");
    assert!(queued(&library).is_empty());
}
