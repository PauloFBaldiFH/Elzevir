// SPDX-License-Identifier: GPL-3.0-or-later
//! The searches without a result in the store
//! (docs/specs/opac/searches-without-result.md): what a row holds, what staff may see, the
//! limit of a day and the period.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::missed_searches::{
    KeepMissedSearches, KeptDays, MissedCount, MissedSearchBook, MissedSearchCommand,
    MissedSearchFailed, NoiseTerm, TERMS_PER_DAY,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

const TODAY: Date = date(2026, 12, 24);
const YESTERDAY: Date = date(2026, 12, 23);

fn library() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    (dir, store)
}

fn keep(store: &ElzevirStore, before: Date, counts: &[(Date, &str, u32)]) {
    let counts = counts
        .iter()
        .map(|(day, term, searches)| MissedCount {
            day: *day,
            term: (*term).to_owned(),
            searches: *searches,
        })
        .collect();
    let output = store
        .submit(WriteCommand::MissedSearches(MissedSearchCommand::Keep(
            KeepMissedSearches { counts, before },
        )))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(output, WriteOutput::MissedSearchesKept);
}

fn shown(store: &ElzevirStore, since: Date) -> Vec<(String, u64, u64, Date)> {
    let (terms, all) = store.missed_terms(since, 0, 50).unwrap();
    assert_eq!(terms.len(), all);
    terms
        .into_iter()
        .map(|term| (term.term, term.searches, term.days, term.last))
        .collect()
}

#[test]
fn a_term_is_shown_from_its_second_search_on() {
    let (_dir, store) = library();
    let start = date(2026, 6, 27);
    keep(
        &store,
        start,
        &[
            (YESTERDAY, "o cortico", 1),
            (YESTERDAY, "nome de alguem", 1),
            (YESTERDAY, "quadrinhos", 2),
        ],
    );
    assert_eq!(
        shown(&store, start),
        [("quadrinhos".to_owned(), 2, 1, YESTERDAY)],
        "what was searched once may be a name"
    );
    keep(
        &store,
        start,
        &[(TODAY, "o cortico", 1), (TODAY, "quadrinhos", 3)],
    );
    keep(&store, start, &[(TODAY, "o cortico", 1)]);
    assert_eq!(
        shown(&store, start),
        [
            ("quadrinhos".to_owned(), 5, 2, TODAY),
            ("o cortico".to_owned(), 3, 2, TODAY),
        ]
    );
    assert_eq!(
        shown(&store, TODAY),
        [
            ("quadrinhos".to_owned(), 3, 1, TODAY),
            ("o cortico".to_owned(), 2, 1, TODAY),
        ],
        "the count is of the period asked"
    );
    let (page, all) = store.missed_terms(start, 1, 1).unwrap();
    assert_eq!((page.len(), all), (1, 2));
}

/// The acceptance proof: neither the table nor the log says who searched, or when with more
/// than the day.
#[test]
fn nothing_kept_says_who_or_at_what_hour() {
    let (dir, store) = library();
    keep(&store, YESTERDAY, &[(TODAY, "um titulo ficticio", 2)]);
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let row: (String, String, i64) = connection
        .query_row("SELECT * FROM missed_searches", [], |row| {
            assert_eq!(row.as_ref().column_count(), 3);
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap();
    assert_eq!(
        row,
        ("2026-12-24".to_owned(), "um titulo ficticio".to_owned(), 2)
    );
    assert!(
        connection
            .prepare("SELECT rowid FROM missed_searches")
            .is_err(),
        "no number tells the order of the searches"
    );
    let (command, actor, entities): (String, Option<i64>, i64) = connection
        .query_row(
            "SELECT command, actor, (SELECT count(*) FROM audit_entities
                                     WHERE audit_entities.audit_seq = audit_log.seq)
             FROM audit_log WHERE kind = 'opac.keep_missed_searches'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((command.as_str(), actor, entities), ("{}", None, 0));
}

#[test]
fn a_day_has_a_limit_and_a_term_a_period() {
    let (_dir, store) = library();
    let many: Vec<String> = (0..TERMS_PER_DAY + 10)
        .map(|number| format!("random {number:04}"))
        .collect();
    let counts: Vec<_> = many
        .iter()
        .map(|term| (YESTERDAY, term.as_str(), 2))
        .collect();
    keep(&store, YESTERDAY, &counts);
    // The server started again: a new term finds the day full, a known one still counts.
    keep(
        &store,
        YESTERDAY,
        &[(YESTERDAY, "a new one", 9), (YESTERDAY, "random 0000", 1)],
    );
    let (terms, all) = store.missed_terms(YESTERDAY, 0, 1).unwrap();
    assert_eq!(all, TERMS_PER_DAY);
    assert_eq!(terms.first().unwrap().term, "random 0000");
    assert_eq!(terms.first().unwrap().searches, 3);

    assert_eq!(store.oldest_missed_day().unwrap(), Some(YESTERDAY));
    keep(
        &store,
        TODAY,
        &[(YESTERDAY, "too late", 5), (TODAY, "a new one", 2)],
    );
    assert_eq!(store.oldest_missed_day().unwrap(), Some(TODAY));
    assert_eq!(
        shown(&store, date(2026, 1, 1)),
        [("a new one".to_owned(), 2, 1, TODAY)]
    );
}

/// Item 17: noise leaves the list and is not counted until its mark expires, and the log
/// says who marked it and never the words.
#[test]
fn noise_is_forgotten_and_its_mark_expires() {
    let (dir, store) = library();
    let WriteOutput::StaffCreated(ana) = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::NewsAndPages].into(),
        }))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("the account is created");
    };
    let start = date(2026, 6, 27);
    keep(
        &store,
        start,
        &[(TODAY, "nome de alguem", 4), (TODAY, "o cortico", 2)],
    );
    store
        .set_noise(ana, "nome de alguem".to_owned(), Some(TODAY))
        .unwrap();
    keep(&store, start, &[(TODAY, "nome de alguem", 3)]);
    assert_eq!(
        shown(&store, start),
        [("o cortico".to_owned(), 2, 1, TODAY)]
    );
    assert_eq!(
        store.noise_terms().unwrap(),
        [NoiseTerm {
            term: "nome de alguem".to_owned(),
            marked: TODAY
        }]
    );
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (command, actor): (String, i64) = connection
        .query_row(
            "SELECT command, actor FROM audit_log WHERE kind = 'opac.mark_missed_noise'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((command.as_str(), actor), ("{}", ana.0));

    // Counted again by hand, and later by itself.
    store
        .set_noise(ana, "nome de alguem".to_owned(), None)
        .unwrap();
    assert_eq!(store.noise_terms().unwrap(), []);
    keep(&store, start, &[(TODAY, "nome de alguem", 2)]);
    assert_eq!(shown(&store, start).len(), 2);
    store
        .set_noise(ana, "nome de alguem".to_owned(), Some(YESTERDAY))
        .unwrap();
    assert_eq!(store.oldest_missed_day().unwrap(), Some(YESTERDAY));
    keep(&store, TODAY, &[(TODAY, "nome de alguem", 2)]);
    assert_eq!(store.noise_terms().unwrap(), []);
    keep(&store, TODAY, &[(TODAY, "nome de alguem", 2)]);
    assert_eq!(shown(&store, TODAY).len(), 2);

    // Without the permission nothing changes.
    let WriteOutput::StaffCreated(rui) = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "rui".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
        }))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("the account is created");
    };
    assert_eq!(
        store.set_noise(rui, "o cortico".to_owned(), Some(TODAY)),
        Err(MissedSearchFailed::NotPermitted)
    );
    assert_eq!(shown(&store, TODAY).len(), 2);
}

/// Item 20: how many terms a shorter period would forget, each once.
#[test]
fn a_shorter_period_says_how_many_terms_it_forgets() {
    let (_dir, store) = library();
    let start = date(2026, 6, 27);
    keep(
        &store,
        start,
        &[
            (TODAY, "o cortico", 1),
            (YESTERDAY, "o cortico", 1),
            (YESTERDAY, "dom casmurro", 5),
        ],
    );
    let forgotten = |days| {
        let first = KeptDays::new(days).unwrap().first_day(TODAY);
        store.missed_before(first).unwrap()
    };
    assert_eq!((forgotten(1), forgotten(0)), (0, 2));
    keep(
        &store,
        KeptDays::new(0).unwrap().first_day(TODAY),
        &[(TODAY, "o cortico", 4)],
    );
    assert_eq!(store.oldest_missed_day().unwrap(), None);
}
