// SPDX-License-Identifier: GPL-3.0-or-later
//! What the database says of the health of the system, over the real store
//! (docs/specs/operations/system-health.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogCommand, CatalogReader as _};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::notices::{NoticeFailure, NoticeId, NoticeOutcome};
use elzevir_app::system_health::{IndexName, Refusals, StoredHealth as _, WriteQueue};
use elzevir_domain::notice::Transport;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, SubmitError};
use jiff::civil::date;
use jiff::{ToSpan as _, Zoned};
use rusqlite::Connection;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    /// A library with a fictional patron, written beside the store's own connection.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("library.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let library = Self { dir, store };
        library.write(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Estudante', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                  expires)
             VALUES (1, '00012345', 'Fictícia', 1, 1, '2026-01-31', '2027-01-31');",
        );
        library
    }

    fn write(&self, sql: &str) {
        Connection::open(self.dir.path().join("library.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    /// A receipt of a return: it tells what happened, so it waits until it goes out.
    fn notice(&self, id: i64, transport: &str, address: Option<&str>, created: &str) {
        Connection::open(self.dir.path().join("library.db"))
            .unwrap()
            .execute(
                "INSERT INTO notices (id, patron_id, kind, branch_id, transport, to_address, day,
                                      created_at)
                 VALUES (?1, 1, 'CHECKIN', 1, ?2, ?3, substr(?4, 1, 10), ?4)",
                rusqlite::params![id, transport, address, created],
            )
            .unwrap();
    }

    fn mark(&self, id: i64, outcome: NoticeOutcome, at: &str) {
        self.store
            .submit(WriteCommand::Circulation(CirculationCommand::MarkNotice {
                notice: NoticeId(id),
                outcome,
                at: at.parse::<Zoned>().unwrap(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
}

#[test]
fn an_empty_library_has_nothing_waiting_and_a_database_of_some_size() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("library.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let changes = store.waiting_changes(0).unwrap();
    assert_eq!((changes.waiting, changes.oldest), (0, None));
    for index in IndexName::ALL {
        store.rows_of(index).unwrap();
    }
    assert!(store.database_size().unwrap() > 0);
}

/// The false alarm of a library whose records came with uncontrolled terms (MARC 653): the
/// search leaves them out of the authorities on purpose.
#[test]
fn an_uncontrolled_term_is_not_counted_among_the_authorities() {
    let library = Library::new();
    library.write(
        "INSERT INTO agents (kind, heading) VALUES (1, 'Autoria inventada');
         INSERT INTO subjects (kind, heading, uncontrolled) VALUES (1, 'Assunto', 0);
         INSERT INTO subjects (kind, heading, uncontrolled) VALUES (1, 'palavra solta', 1);",
    );
    assert_eq!(library.store.rows_of(IndexName::Authorities).unwrap(), 2);
}

#[test]
fn the_changes_after_the_last_one_the_search_has_are_counted_from_the_oldest() {
    let library = Library::new();
    library.write(
        "INSERT INTO audit_log (seq, kind, command, at) VALUES
             (900, 'a', '{}', '2026-12-24T10:00:00Z'), (901, 'a', '{}', '2026-12-24T11:00:00Z');
         INSERT INTO effect_outbox (id, audit_seq, kind, payload) VALUES
             (700, 900, 'x', '{}'), (701, 901, 'x', '{}'), (702, 901, 'x', '{}');",
    );
    let after = |cursor| {
        let changes = library.store.waiting_changes(cursor).unwrap();
        (changes.waiting, changes.oldest.map(|at| at.to_string()))
    };
    assert_eq!(after(699), (3, Some("2026-12-24T10:00:00Z".to_owned())));
    assert_eq!(after(700), (2, Some("2026-12-24T11:00:00Z".to_owned())));
    assert_eq!(after(702), (0, None));
    let last = library.store.last_change().unwrap().unwrap();
    assert_eq!(last.to_string(), "2026-12-24T11:00:00Z");
}

#[test]
fn a_channel_counts_its_week_and_keeps_failing_only_after_three_in_a_row() {
    let library = Library::new();
    let created = "2026-12-20T09:00:00-03:00[America/Sao_Paulo]";
    for id in 1..=6 {
        library.notice(id, "mobile", Some("+5511900000000"), created);
    }
    library.notice(7, "email", None, created);
    let since = date(2026, 12, 18);
    let of = |channel: Transport| {
        let all = library.store.channel_notices(since).unwrap();
        *all.iter().find(|one| one.channel == channel).unwrap()
    };
    let phone = of(Transport::Mobile);
    assert_eq!((phone.sent, phone.failed, phone.waiting), (0, 0, 6));
    assert_eq!(phone.oldest.unwrap().to_string(), "2026-12-20T12:00:00Z");
    assert!(!phone.keeps_failing);

    let failed = NoticeOutcome::NotDelivered(NoticeFailure::NotTaken);
    let at = |hour: u8| format!("2026-12-21T{hour:02}:00:00-03:00[America/Sao_Paulo]");
    // Sent long ago, out of the week.
    library.mark(
        1,
        NoticeOutcome::Sent,
        "2026-12-01T10:00:00-03:00[America/Sao_Paulo]",
    );
    library.mark(2, NoticeOutcome::Sent, &at(10));
    library.mark(3, failed, &at(11));
    library.mark(4, failed, &at(12));
    let phone = of(Transport::Mobile);
    assert_eq!((phone.sent, phone.failed, phone.waiting), (1, 2, 2));
    assert!(!phone.keeps_failing, "one of the last three went out");
    library.mark(5, failed, &at(13));
    assert!(of(Transport::Mobile).keeps_failing);
    // The address of a patron says nothing of the channel.
    let wrong = NoticeOutcome::NotDelivered(NoticeFailure::BadAddress);
    library.mark(6, wrong, &at(14));
    let phone = of(Transport::Mobile);
    assert_eq!((phone.failed, phone.waiting, phone.oldest), (4, 0, None));
    assert!(!phone.keeps_failing);

    // The notices of an anonymized patron are in no count, as in the notice center.
    library.write("UPDATE patrons SET anonymized_at = '2026-12-22' WHERE id = 1;");
    let mail = of(Transport::Email);
    assert_eq!((mail.sent, mail.failed, mail.waiting), (0, 0, 0));
    assert_eq!(mail.oldest, None);
}

/// system-health.md, item 10: a full mailbox is not a channel that is stopped, and a server
/// that takes nothing is.
#[test]
fn a_notice_refused_for_now_is_no_trouble_while_the_others_go() {
    let library = Library::new();
    let created = "2026-12-20T09:00:00-03:00[America/Sao_Paulo]";
    for id in 1..=2 {
        library.notice(id, "email", Some("ana@example.org"), created);
    }
    let at = |hour: u8| format!("2026-12-21T{hour:02}:00:00-03:00[America/Sao_Paulo]");
    let mail = || {
        let all = library.store.channel_notices(date(2026, 12, 18)).unwrap();
        *all.iter()
            .find(|one| one.channel == Transport::Email)
            .unwrap()
    };
    let refused = NoticeOutcome::Postponed { code: Some(450) };
    library.mark(1, refused, &at(10));
    library.mark(2, refused, &at(10));
    assert!(mail().oldest.is_some(), "nothing went out since");
    library.mark(2, NoticeOutcome::Sent, &at(11));
    assert_eq!((mail().waiting, mail().oldest), (1, None));
}

/// How the queue is, from the first day of the count on.
fn queue(store: &ElzevirStore) -> WriteQueue {
    store.write_queue(date(2000, 1, 1)).unwrap()
}

/// A change that anyone can count afterwards: a new branch by its number.
fn branch(number: usize) -> WriteCommand {
    WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
        table: CodeTable::Branch,
        code: format!("F{number}"),
        name: format!("Filial inventada {number}"),
    }]))
}

#[test]
fn what_a_full_queue_refused_is_exactly_what_was_not_recorded() {
    const ASKED: usize = 60;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let config = StoreConfig {
        queue_capacity: NonZeroUsize::new(4).unwrap(),
        max_batch: NonZeroUsize::MIN,
        ..StoreConfig::default()
    };
    let store = ElzevirStore::open(&path, &config, ElzevirHandler).unwrap();
    assert_eq!(queue(&store).refusals, Refusals::default());

    // Another program holds the database: nothing is recorded, and the queue fills.
    let mut other = Connection::open(&path).unwrap();
    let hold = other
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let asked: Vec<_> = (0..ASKED)
        .map(|number| store.submit(branch(number)))
        .collect();
    let refused = asked
        .iter()
        .filter(|one| matches!(one, Err(SubmitError::Busy)))
        .count();
    assert!(
        refused >= ASKED - 6,
        "one in hand and four waiting: {refused}"
    );
    // Told at once, before anything can be written down.
    assert_eq!(queue(&store).refusals.refused, refused as u64);
    drop(hold);
    for accepted in asked.into_iter().flatten() {
        accepted.wait().unwrap();
    }

    let recorded = |store: &ElzevirStore| store.codes().unwrap().branches.len();
    assert_eq!(recorded(&store) + refused, ASKED);
    let after = queue(&store);
    assert_eq!((after.capacity, after.peak), (4, 4));
    store.shutdown().unwrap();

    // The count outlives the server, and the peak is of each start.
    let store = ElzevirStore::open(&path, &config, ElzevirHandler).unwrap();
    let kept = queue(&store);
    assert_eq!(kept.refusals.refused, refused as u64);
    assert!(kept.refusals.last.is_some());
    assert_eq!(kept.peak, 0);
    let tomorrow = Zoned::now().date().saturating_add(2.days());
    assert_eq!(
        store.write_queue(tomorrow).unwrap().refusals,
        Refusals::default()
    );
}

/// Nothing in Elzevir deletes a line of the log, so a number that is missing was deleted from
/// outside (system-health.md, item 12d).
#[test]
fn a_line_deleted_from_the_log_by_hand_is_counted() {
    let library = Library::new();
    library.write(
        "INSERT INTO audit_log (kind, command) VALUES ('a', '{}'), ('b', '{}'), ('c', '{}');",
    );
    assert_eq!(library.store.lines_lost().unwrap(), 0);
    library.write(
        "PRAGMA foreign_keys = OFF;
         DELETE FROM audit_log WHERE kind = 'b';",
    );
    assert_eq!(library.store.lines_lost().unwrap(), 1);
}
