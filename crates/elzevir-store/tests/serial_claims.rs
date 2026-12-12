// SPDX-License-Identifier: GPL-3.0-or-later
//! Claims of late and missing issues (docs/specs/serials/late-issues.md, items 10 to 16,
//! tests 7 to 10), with fictional vendors and subscriptions.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::serial_claims::{ClaimRecord, ClaimRecorded, ClaimRefusal, SerialClaims};
use elzevir_app::serial_issues::{
    Issue, IssueCommand, IssueId, IssueOutput, IssueRefusal, LanguageNumbering, LateNumbering,
    SerialIssues,
};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::names::NameTable;
use elzevir_domain::serial::numbering::{CalendarNames, FactoryPattern};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const LIBRARIAN: StaffId = StaffId(1);
const MONTHLY: FrequencyId = FrequencyId(7);
const NUMBER: PatternId = PatternId(1);
const AGENCY: VendorId = VendorId(1);
const BOOKSHOP: VendorId = VendorId(2);
const NOBODY: VendorId = VendorId(3);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: rusqlite::Connection,
}

/// Three fictional vendors: an agency with two claims contacts, an inactive bookshop
/// with one, and a vendor no claim can reach.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'receive_issues'), (1, 'claim_issues');
         INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO works (id, title) VALUES (1, 'Revista fictícia'), (2, 'Boletim fictício');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Revista fictícia'),
                                                           (11, 2, 'Boletim fictício');
         INSERT INTO vendors (id, name, active, notes) VALUES
             (1, 'Agência Fictícia', 1, ''), (2, 'Livraria Imaginária', 0, ''),
             (3, 'Distribuidora Sem Contato', 1, '');
         INSERT INTO vendor_contacts VALUES
             (1, 0, 'Ana', '', '', '', 'ana@example.org', '', 1, 0),
             (1, 1, 'Bia', '', '', '', 'bia@example.org', '', 1, 1),
             (2, 0, '', '', '', '', 'livraria@example.org', '', 1, 0),
             (3, 0, 'Caio', '', '', '', 'caio@example.org', '', 0, 1);",
    )
    .unwrap();
    Library {
        _dir: dir,
        store,
        db,
    }
}

/// A monthly subscription of `instance` from `vendor`, its first issue on 15 January 2026.
fn subscribe(library: &Library, instance: i64, vendor: Option<VendorId>) -> SubscriptionId {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance: InstanceId(instance),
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
    let id = match Subscriptions::change(&library.store, LIBRARIAN, command).unwrap() {
        SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    };
    // The vendor link as the subscription form writes it; an inactive vendor cannot be
    // chosen for a new subscription, but may have been named before (vendors.md, item 6).
    if let Some(vendor) = vendor {
        library
            .db
            .execute(
                "INSERT INTO subscription_vendors (subscription_id, vendor_id) VALUES (?1, ?2)",
                [id.0, vendor.0],
            )
            .unwrap();
    }
    id
}

/// Adds an issue of `subscription` in `state`, planned on `planned`, numbered `number`.
fn add(
    library: &Library,
    subscription: SubscriptionId,
    state: &str,
    planned: &str,
    number: i64,
) -> IssueId {
    library
        .db
        .execute(
            "INSERT INTO serial_issues (subscription_id, status, planned, published, value_x,
                 value_y, value_z)
             VALUES (?1, ?2, ?3, ?3, ?4, 0, 0)",
            rusqlite::params![subscription.0, state, planned, number],
        )
        .unwrap();
    IssueId(library.db.last_insert_rowid())
}

fn issues(library: &Library, id: SubscriptionId) -> Vec<Issue> {
    library.store.issues(id).unwrap()
}

fn issue(library: &Library, id: SubscriptionId, issue: IssueId) -> Issue {
    issues(library, id)
        .into_iter()
        .find(|found| found.id == issue)
        .unwrap()
}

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

fn record(vendor: VendorId, issues: &[IssueId], today: Date, carry_notes: bool) -> ClaimRecord {
    ClaimRecord {
        vendor,
        issues: issues.to_vec(),
        today,
        carry_notes,
        numbering: LateNumbering {
            library: LanguageNumbering {
                names: NameTable::from_names(&Plain),
                formulas: vec![(FactoryPattern::Number, "Nº {X}".to_owned())],
            },
            languages: Vec::new(),
        },
    }
}

fn claim(library: &Library, record: ClaimRecord) -> Result<ClaimRecorded, IssueRefusal> {
    let command = WriteCommand::Issues(IssueCommand::Claim(Box::new(record)));
    match library
        .store
        .submit_as(LIBRARIAN.0, command)
        .unwrap()
        .wait()
    {
        Ok(WriteOutput::Issues(IssueOutput::Claimed(recorded))) => Ok(recorded),
        Err(CommandFailed::Rejected(WriteRefusal::Issues(refusal))) => Err(refusal),
        other => panic!("expected a claim, got {other:?}"),
    }
}

#[test]
fn the_page_offers_vendors_with_claimable_issues_and_their_issues() {
    let library = library();
    let review = subscribe(&library, 10, Some(AGENCY));
    let bulletin = subscribe(&library, 11, Some(BOOKSHOP));
    let closed = subscribe(&library, 10, Some(AGENCY));
    let unnamed = subscribe(&library, 11, None);
    let today = date(2026, 3, 10);
    // The first expected issue of each, planned on 15 January, is claimable.
    let late = add(&library, review, "late", "2025-12-15", 0);
    let lost = add(&library, review, "missing_lost", "2025-11-15", -1);
    add(&library, review, "arrived", "2025-10-15", -2);
    add(&library, review, "not_issued", "2025-09-15", -3);
    let claimed = add(&library, bulletin, "claimed", "2025-12-15", 0);
    add(&library, closed, "late", "2025-12-15", 0);
    library
        .db
        .execute(
            "UPDATE subscriptions SET closed = 1 WHERE id = ?1",
            [closed.0],
        )
        .unwrap();
    add(&library, unnamed, "late", "2025-12-15", 0);

    let vendors = library.store.claim_vendors(today).unwrap();
    let offered: Vec<(VendorId, &str, usize)> = vendors
        .iter()
        .map(|vendor| (vendor.vendor, vendor.name.as_str(), vendor.issues))
        .collect();
    // By name, the inactive bookshop too; the closed subscription and the one without
    // a vendor count for none.
    assert_eq!(
        offered,
        [
            (AGENCY, "Agência Fictícia", 3),
            (BOOKSHOP, "Livraria Imaginária", 2)
        ]
    );
    let lines = library.store.claimable(AGENCY, today).unwrap();
    let ids: Vec<IssueId> = lines.iter().map(|line| line.issue.id).collect();
    let expected = issues(&library, review)
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap();
    // One title: by planned date.
    assert_eq!(ids, [lost, late, expected.id]);
    let first = &lines[0];
    assert_eq!(first.title, "Revista fictícia");
    assert_eq!(first.branch, "Central");
    assert_eq!((first.claims, first.claimed_on), (0, None));
    assert_eq!(first.subscription, review);
    let bulletin_lines = library.store.claimable(BOOKSHOP, today).unwrap();
    assert!(bulletin_lines.iter().any(|line| line.issue.id == claimed));

    // An expected issue planned after today is not claimable yet.
    let before = library.store.claimable(AGENCY, date(2026, 1, 14)).unwrap();
    assert_eq!(before.len(), 2);
    assert!(library.store.claimable(NOBODY, today).unwrap().is_empty());
}

#[test]
fn a_claim_counts_dates_and_marks_claimed_and_makes_the_next_issue() {
    let library = library();
    let review = subscribe(&library, 10, Some(AGENCY));
    let today = date(2026, 3, 10);
    let late = add(&library, review, "late", "2025-12-15", 0);
    let expected = issues(&library, review)
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap();
    library
        .db
        .execute_batch(&format!(
            "UPDATE serial_issues SET note = 'Pedir à agência' WHERE id = {};
             INSERT INTO subscription_history (subscription_id, received, missing)
             VALUES ({}, '', 'Nº 0; Nº 1; Nº 7');",
            expected.id.0, review.0
        ))
        .unwrap();

    let recorded = claim(&library, record(AGENCY, &[expected.id, late], today, true)).unwrap();
    assert_eq!(recorded.claimed, [expected.id, late]);
    assert!(recorded.kept.is_empty());
    for id in [expected.id, late] {
        let claimed = issue(&library, review, id);
        assert_eq!(claimed.state, IssueState::Claimed);
    }
    let lines = library.store.claimable(AGENCY, today).unwrap();
    let counted: Vec<(IssueId, u32, Option<Date>)> = lines
        .iter()
        .filter(|line| line.issue.id == late || line.issue.id == expected.id)
        .map(|line| (line.issue.id, line.claims, line.claimed_on))
        .collect();
    assert_eq!(counted.len(), 2);
    assert!(
        counted
            .iter()
            .all(|(_, claims, on)| *claims == 1 && *on == Some(today))
    );
    // The claimed numbers leave the missing list.
    assert_eq!(library.store.history(review).unwrap().missing, "Nº 7");
    // The expected issue made the next one, with its note carried.
    let next = issues(&library, review)
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap();
    assert_eq!(next.planned, Some(date(2026, 2, 15)));
    assert_eq!(next.note.as_deref(), Some("Pedir à agência"));

    // Claimed again the next day: only the count and the date move.
    let tomorrow = date(2026, 3, 11);
    claim(&library, record(AGENCY, &[late], tomorrow, true)).unwrap();
    let again = library
        .store
        .claimable(AGENCY, tomorrow)
        .unwrap()
        .into_iter()
        .find(|line| line.issue.id == late)
        .unwrap();
    assert_eq!((again.claims, again.claimed_on), (2, Some(tomorrow)));
    assert_eq!(
        issues(&library, review).len(),
        3,
        "no new issue for a claimed one"
    );
}

#[test]
fn an_issue_received_since_the_list_was_read_keeps_its_state() {
    let library = library();
    let review = subscribe(&library, 10, Some(AGENCY));
    let late = add(&library, review, "late", "2025-12-15", 0);
    let arrived = add(&library, review, "late", "2025-11-15", -1);
    library
        .db
        .execute(
            "UPDATE serial_issues SET status = 'arrived' WHERE id = ?1",
            [arrived.0],
        )
        .unwrap();
    let recorded = claim(
        &library,
        record(AGENCY, &[arrived, late], date(2026, 3, 10), false),
    )
    .unwrap();
    assert_eq!(recorded.claimed, [late]);
    assert_eq!(recorded.kept, [arrived]);
    assert_eq!(issue(&library, review, arrived).state, IssueState::Arrived);
}

#[test]
fn a_claim_that_names_the_wrong_issues_is_refused_and_writes_nothing() {
    let library = library();
    let review = subscribe(&library, 10, Some(AGENCY));
    let bulletin = subscribe(&library, 11, Some(BOOKSHOP));
    let today = date(2026, 3, 10);
    let late = add(&library, review, "late", "2025-12-15", 0);
    let other = add(&library, bulletin, "late", "2025-12-15", 0);
    for (record, refusal) in [
        (
            record(AGENCY, &[late, other], today, false),
            IssueRefusal::Claim(ClaimRefusal::OtherVendor(other)),
        ),
        (
            record(VendorId(99), &[late], today, false),
            IssueRefusal::Claim(ClaimRefusal::UnknownVendor),
        ),
        (
            record(AGENCY, &[late, IssueId(999)], today, false),
            IssueRefusal::UnknownIssue(IssueId(999)),
        ),
        (
            record(AGENCY, &[late, late], today, false),
            IssueRefusal::Repeated(late),
        ),
        (record(AGENCY, &[], today, false), IssueRefusal::Empty),
    ] {
        assert_eq!(claim(&library, record), Err(refusal));
    }
    assert_eq!(issue(&library, review, late).state, IssueState::Late);
    let count: i64 = library
        .db
        .query_row("SELECT sum(claims) FROM serial_issues", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn claiming_needs_its_permission_and_the_audit_keeps_vendor_issues_and_day() {
    let library = library();
    let review = subscribe(&library, 10, Some(AGENCY));
    let late = add(&library, review, "late", "2025-12-15", 0);
    let command = WriteCommand::Issues(IssueCommand::Claim(Box::new(record(
        AGENCY,
        &[late],
        date(2026, 3, 10),
        false,
    ))));
    assert_eq!(command.permission(), Permission::ClaimIssues);
    assert!(!command.allowed(&[Permission::StaffInterface, Permission::ReceiveIssues].into()));
    claim(&library, record(AGENCY, &[late], date(2026, 3, 10), false)).unwrap();
    let payload: String = library
        .db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'serial_issues.claim'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        payload,
        format!(
            r#"{{"vendor":1,"issues":[{}],"today":"2026-03-10"}}"#,
            late.0
        )
    );
}
