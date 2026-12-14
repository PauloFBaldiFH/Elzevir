// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing, closing and reopening subscriptions in the store
//! (docs/specs/serials/renewal-and-expiry.md, items 6 to 14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;
use std::path::PathBuf;

use elzevir_app::catalog::CatalogReader;
use elzevir_app::purchase_suggestions::{SuggestionFields, SuggestionRefusal};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    HistorySettings, Subscription, SubscriptionCommand, SubscriptionDraft, SubscriptionId,
    SubscriptionOutput, SubscriptionRefusal, Subscriptions, SubscriptionsError,
};
use elzevir_app::suggestion_catalog::renewal_suggestion;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::renewal::{RenewalForm, RenewalRefusal};
use elzevir_domain::serial::subscription::{LengthUnit, Terms};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

/// May renew, edit and create subscriptions.
const RENEWER: StaffId = StaffId(1);
/// May edit subscriptions, which closes and reopens them, but not renew them.
const EDITOR: StaffId = StaffId(2);

const MONTHLY: FrequencyId = FrequencyId(7);
const IRREGULAR: FrequencyId = FrequencyId(13);
const TODAY: Date = date(2026, 12, 14);

struct Library {
    _dir: tempfile::TempDir,
    path: PathBuf,
    store: ElzevirStore,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash)
                 VALUES (1, 'ana', 'fixture'), (2, 'rui', 'fixture');
             INSERT INTO staff_permissions VALUES (1, 'staff_interface'),
                 (1, 'create_subscriptions'), (1, 'edit_subscriptions'),
                 (1, 'renew_subscriptions'), (2, 'staff_interface'), (2, 'edit_subscriptions');
             INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO works (id, title) VALUES (1, 'A fictional journal');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional journal');",
        )
        .unwrap();
    Library {
        _dir: dir,
        path,
        store,
    }
}

fn issues(count: u16) -> Length {
    Length::Issues(NonZeroU16::new(count).unwrap())
}

fn draft(
    frequency: FrequencyId,
    length: Option<Length>,
    typed_end: Option<Date>,
) -> SubscriptionDraft {
    SubscriptionDraft {
        instance: InstanceId(10),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency,
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: date(2026, 1, 15),
            start: date(2026, 1, 1),
            length,
            typed_end,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: HistorySettings::default(),
    }
}

fn create(library: &Library, draft: SubscriptionDraft) -> SubscriptionId {
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(&library.store, RENEWER, command) {
        Ok(SubscriptionOutput::Saved { id, .. }) => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

fn read(library: &Library, id: SubscriptionId) -> Subscription {
    library.store.subscription(id).unwrap().unwrap()
}

fn change(
    library: &Library,
    actor: StaffId,
    command: SubscriptionCommand,
) -> Result<SubscriptionOutput, SubscriptionsError> {
    Subscriptions::change(&library.store, actor, command)
}

fn renew(
    library: &Library,
    actor: StaffId,
    id: SubscriptionId,
    form: RenewalForm,
) -> Result<SubscriptionOutput, SubscriptionsError> {
    renew_suggesting(library, actor, id, form, None)
}

fn renew_suggesting(
    library: &Library,
    actor: StaffId,
    id: SubscriptionId,
    form: RenewalForm,
    suggestion: Option<SuggestionFields>,
) -> Result<SubscriptionOutput, SubscriptionsError> {
    let row_version = read(library, id).row_version;
    change(
        library,
        actor,
        SubscriptionCommand::Renew {
            id,
            row_version,
            form,
            today: TODAY,
            suggestion: suggestion.map(Box::new),
        },
    )
}

fn close(library: &Library, id: SubscriptionId) -> Result<SubscriptionOutput, SubscriptionsError> {
    let row_version = read(library, id).row_version;
    change(
        library,
        EDITOR,
        SubscriptionCommand::Close { id, row_version },
    )
}

fn reopen(library: &Library, id: SubscriptionId) -> Result<SubscriptionOutput, SubscriptionsError> {
    let row_version = read(library, id).row_version;
    change(
        library,
        EDITOR,
        SubscriptionCommand::Reopen { id, row_version },
    )
}

fn twelve_issues_from(start: Date) -> RenewalForm {
    RenewalForm {
        start: Some(start),
        length: Some((LengthUnit::Issues, 12)),
        end: None,
    }
}

/// The subscription's issues: status and planned date, in the order they were written.
fn issue_states(library: &Library, id: SubscriptionId) -> Vec<(String, Option<String>)> {
    let connection = rusqlite::Connection::open(&library.path).unwrap();
    let mut statement = connection
        .prepare("SELECT status, planned FROM serial_issues WHERE subscription_id = ?1 ORDER BY id")
        .unwrap();
    statement
        .query_map([id.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn audit_kinds(library: &Library) -> Vec<String> {
    let connection = rusqlite::Connection::open(&library.path).unwrap();
    let mut statement = connection
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'subscriptions.%' ORDER BY seq")
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn renewal_moves_the_start_length_and_end_and_keeps_the_issues() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    let before = read(&library, id);
    assert_eq!(before.renewed_on, None);
    assert_eq!(
        renew(&library, RENEWER, id, twelve_issues_from(date(2027, 1, 1))),
        Ok(SubscriptionOutput::Saved {
            id,
            row_version: before.row_version + 1
        })
    );
    let after = read(&library, id);
    assert_eq!(after.draft.terms.start, date(2027, 1, 1));
    assert_eq!(after.draft.terms.length, Some(issues(12)));
    // Koha: `GetExpirationDate`, twelve monthly next dates after the new start.
    assert_eq!(after.end_date, Some(date(2028, 1, 1)));
    assert_eq!(after.renewed_on, Some(TODAY));
    assert!(!after.closed);
    // The first issue's date, the expected issue and the counters stay.
    assert_eq!(
        after.draft.terms.first_issue,
        before.draft.terms.first_issue
    );
    assert_eq!(after.expected, before.expected);
    assert_eq!(after.in_unit, before.in_unit);
    assert_eq!(after.draft.terms.values, before.draft.terms.values);
    assert_eq!(
        audit_kinds(&library),
        ["subscriptions.create", "subscriptions.renew"]
    );
}

#[test]
fn a_regular_renewal_counts_weeks_and_months_and_ignores_a_typed_end() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    let form = RenewalForm {
        start: Some(date(2027, 1, 31)),
        length: Some((LengthUnit::Months, 1)),
        end: Some(date(2030, 1, 1)),
    };
    renew(&library, RENEWER, id, form).unwrap();
    let after = read(&library, id);
    assert_eq!(
        after.draft.terms.length,
        Some(Length::Months(NonZeroU16::new(1).unwrap()))
    );
    assert_eq!(after.end_date, Some(date(2027, 2, 28)));
}

#[test]
fn an_irregular_renewal_keeps_the_end_date_typed() {
    let library = library();
    let id = create(&library, draft(IRREGULAR, None, Some(date(2026, 12, 31))));
    let typed = RenewalForm {
        start: Some(date(2027, 1, 1)),
        length: None,
        end: Some(date(2027, 12, 31)),
    };
    renew(&library, RENEWER, id, typed).unwrap();
    let after = read(&library, id);
    assert_eq!(after.end_date, Some(date(2027, 12, 31)));
    assert_eq!(after.draft.terms.length, None);
    let in_weeks = RenewalForm {
        start: Some(date(2028, 1, 1)),
        length: Some((LengthUnit::Weeks, 4)),
        end: Some(date(2028, 12, 31)),
    };
    assert_eq!(
        renew(&library, RENEWER, id, in_weeks),
        Err(SubscriptionsError::Refused(SubscriptionRefusal::Renewal(
            RenewalRefusal::IrregularNeedsIssues
        )))
    );
}

#[test]
fn a_renewal_against_its_rules_or_without_permission_is_refused() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    let refused = |refusal| {
        Err(SubscriptionsError::Refused(SubscriptionRefusal::Renewal(
            refusal,
        )))
    };
    let no_length = RenewalForm {
        length: None,
        ..twelve_issues_from(date(2027, 1, 1))
    };
    assert_eq!(
        renew(&library, RENEWER, id, no_length),
        refused(RenewalRefusal::NoLength)
    );
    let too_long = RenewalForm {
        length: Some((LengthUnit::Issues, 10_000)),
        ..twelve_issues_from(date(2027, 1, 1))
    };
    assert_eq!(
        renew(&library, RENEWER, id, too_long),
        refused(RenewalRefusal::BadLength)
    );
    let no_start = RenewalForm {
        start: None,
        ..twelve_issues_from(date(2027, 1, 1))
    };
    assert_eq!(
        renew(&library, RENEWER, id, no_start),
        refused(RenewalRefusal::NoStart)
    );
    // Editing subscriptions is not enough (Koha: `serials.renew_subscription`).
    assert!(matches!(
        renew(&library, EDITOR, id, twelve_issues_from(date(2027, 1, 1))),
        Err(SubscriptionsError::Unavailable(_))
    ));
    let stale = SubscriptionCommand::Renew {
        id,
        row_version: read(&library, id).row_version - 1,
        form: twelve_issues_from(date(2027, 1, 1)),
        today: TODAY,
        suggestion: None,
    };
    assert_eq!(
        change(&library, RENEWER, stale),
        Err(SubscriptionsError::Refused(SubscriptionRefusal::Stale))
    );
    let unknown = SubscriptionCommand::Renew {
        id: SubscriptionId(99),
        row_version: 1,
        form: twelve_issues_from(date(2027, 1, 1)),
        today: TODAY,
        suggestion: None,
    };
    assert_eq!(
        change(&library, RENEWER, unknown),
        Err(SubscriptionsError::Refused(SubscriptionRefusal::Unknown))
    );
    let after = read(&library, id);
    assert_eq!(after.draft.terms.start, date(2026, 1, 1));
    assert_eq!(after.renewed_on, None);
}

#[test]
fn closing_stops_the_expected_issue_and_refuses_renewal() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    close(&library, id).unwrap();
    let closed = read(&library, id);
    assert!(closed.closed);
    assert_eq!(closed.expected, None);
    assert_eq!(
        issue_states(&library, id),
        [("stopped".to_owned(), Some("2026-01-15".to_owned()))]
    );
    assert_eq!(
        renew(&library, RENEWER, id, twelve_issues_from(date(2027, 1, 1))),
        Err(SubscriptionsError::Refused(SubscriptionRefusal::Closed))
    );
    assert_eq!(
        audit_kinds(&library),
        ["subscriptions.create", "subscriptions.close"]
    );
}

#[test]
fn reopening_expects_only_the_issue_closing_stopped() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    // An earlier issue that staff stopped by hand before the closing.
    rusqlite::Connection::open(&library.path)
        .unwrap()
        .execute(
            "INSERT INTO serial_issues (subscription_id, status, planned, published, in_unit,
                 value_x, value_y, value_z)
             VALUES (?1, 'stopped', '2025-12-15', '2025-12-15', 1, 0, 0, 0)",
            [id.0],
        )
        .unwrap();
    close(&library, id).unwrap();
    reopen(&library, id).unwrap();
    let reopened = read(&library, id);
    assert!(!reopened.closed);
    assert_eq!(
        reopened.expected.and_then(|issue| issue.planned),
        Some(date(2026, 1, 15))
    );
    assert_eq!(
        issue_states(&library, id),
        [
            ("expected".to_owned(), Some("2026-01-15".to_owned())),
            ("stopped".to_owned(), Some("2025-12-15".to_owned())),
        ]
    );
    // Reopening an open subscription with an expected issue changes no issue.
    reopen(&library, id).unwrap();
    assert_eq!(
        issue_states(&library, id)
            .first()
            .map(|issue| issue.0.as_str()),
        Some("expected")
    );
    assert_eq!(
        audit_kinds(&library),
        [
            "subscriptions.create",
            "subscriptions.close",
            "subscriptions.reopen",
            "subscriptions.reopen"
        ]
    );
}

#[test]
fn closing_and_reopening_need_permission_to_edit_subscriptions() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    rusqlite::Connection::open(&library.path)
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (3, 'eva', 'fixture');
             INSERT INTO staff_permissions VALUES (3, 'staff_interface'), (3, 'receive_issues');",
        )
        .unwrap();
    let row_version = read(&library, id).row_version;
    assert!(matches!(
        change(
            &library,
            StaffId(3),
            SubscriptionCommand::Close { id, row_version }
        ),
        Err(SubscriptionsError::Unavailable(_))
    ));
    assert!(!read(&library, id).closed);
}

/// The suggestion a renewal adds, read from the subscribed Instance.
fn suggestion(library: &Library, branch: i64, note: &str) -> SuggestionFields {
    let instance = library.store.instance(InstanceId(10)).unwrap().unwrap();
    renewal_suggestion(&instance, Some(BranchId(branch)), Some(note.to_owned()))
}

type SuggestionRow = (
    Option<i64>,
    String,
    Option<String>,
    Option<i64>,
    Option<i64>,
    String,
    String,
    Option<i64>,
);

fn suggestions(library: &Library) -> Vec<SuggestionRow> {
    let connection = rusqlite::Connection::open(&library.path).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT patron_id, title, note, branch_id, instance_id, status, suggested_on,
                 created_by
             FROM suggestions ORDER BY id",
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
                row.get(7)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn a_renewal_adds_a_suggestion_for_the_library_each_time() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    let note = "Renovar por mais um ano";
    for start in [date(2027, 1, 1), date(2028, 1, 1)] {
        renew_suggesting(
            &library,
            RENEWER,
            id,
            twelve_issues_from(start),
            Some(suggestion(&library, 1, note)),
        )
        .unwrap();
    }
    let added = (
        None,
        "A fictional journal".to_owned(),
        Some(note.to_owned()),
        Some(1),
        Some(10),
        "pending".to_owned(),
        TODAY.to_string(),
        Some(RENEWER.0),
    );
    // Koha checks no identical suggestion: each renewal adds its own.
    assert_eq!(suggestions(&library), [added.clone(), added]);
    assert_eq!(read(&library, id).draft.terms.start, date(2028, 1, 1));
}

#[test]
fn a_refused_suggestion_refuses_the_whole_renewal() {
    let library = library();
    let id = create(&library, draft(MONTHLY, Some(issues(12)), None));
    let long_note = "x".repeat(2_001);
    assert!(matches!(
        renew_suggesting(
            &library,
            RENEWER,
            id,
            twelve_issues_from(date(2027, 1, 1)),
            Some(suggestion(&library, 1, &long_note)),
        ),
        Err(SubscriptionsError::Refused(
            SubscriptionRefusal::Suggestion(SuggestionRefusal::BadField(_))
        ))
    ));
    assert_eq!(
        renew_suggesting(
            &library,
            RENEWER,
            id,
            twelve_issues_from(date(2027, 1, 1)),
            Some(suggestion(&library, 99, "Outra biblioteca")),
        ),
        Err(SubscriptionsError::Refused(
            SubscriptionRefusal::Suggestion(SuggestionRefusal::UnknownBranch)
        ))
    );
    assert!(suggestions(&library).is_empty());
    let after = read(&library, id);
    assert_eq!(after.draft.terms.start, date(2026, 1, 1));
    assert_eq!(after.renewed_on, None);
}
