// SPDX-License-Identifier: GPL-3.0-or-later
//! The searches patrons keep on their accounts, through the real store
//! (docs/specs/opac/own-searches.md, section 1a; evolution item W4-12).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::kept_searches::{KeptSearch, KeptSearchCommand, KeptSearches, MOST_KEPT};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    ReadingHistory, Retention,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use rusqlite::Connection;

const STAFF: StaffId = StaffId(7);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    ana: PatronId,
    /// A second record of the same person, card 200.
    twin: PatronId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `minute` minutes after noon UTC of 2026-12-01.
fn at(minute: i64) -> Timestamp {
    let noon: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
    noon + jiff::SignedDuration::from_mins(minute)
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let add = |cardnumber: &str| {
            let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
                &store,
                WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                    cardnumber: cardnumber.to_owned(),
                    surname: "Ávila".to_owned(),
                    first_name: Some("Ana".to_owned()),
                    preferred_name: None,
                    cpf: None,
                    external_id: None,
                    date_of_birth: None,
                    email: None,
                    second_email: None,
                    phone: None,
                    mobile_number: None,
                    address: None,
                    branch,
                    category,
                    enrolled: date(2026, 1, 31),
                    expires: None,
                    staff_note: None,
                    reading_history: ReadingHistory::NotKept,
                    extra: Vec::new(),
                }))),
            ) else {
                panic!("no patron");
            };
            patron
        };
        let (ana, twin) = (add("100"), add("200"));
        Self {
            dir,
            store,
            ana,
            twin,
        }
    }

    /// A connection beside the writer, for fixture rows with no Item behind them.
    fn database(&self) -> Connection {
        let connection = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        connection
            .pragma_update(None, "foreign_keys", false)
            .unwrap();
        connection
    }

    fn count(&self, sql: &str) -> i64 {
        self.database()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    fn choose(&self, patron: PatronId, keeps: bool) -> Result<(), PatronRefusal> {
        let at = at(0);
        let command = KeptSearchCommand::Choose { patron, keeps, at };
        self.store.change(command).unwrap()
    }

    fn search(&self, patron: PatronId, words: &str, found: usize, minute: i64) {
        let address = format!("/search?q={words}");
        let search = KeptSearch::new(&address, words, found).unwrap();
        let at = at(minute);
        let command = KeptSearchCommand::Add { patron, search, at };
        self.store.change(command).unwrap().unwrap();
    }

    fn forget(&self, patron: PatronId, address: Option<&str>) {
        let address = address.map(str::to_owned);
        let command = KeptSearchCommand::Forget { patron, address };
        self.store.change(command).unwrap().unwrap();
    }

    /// The searches kept, in words and with what each found.
    fn kept(&self, patron: PatronId) -> Option<Vec<(String, usize)>> {
        let kept = self.store.kept(patron).unwrap()?;
        Some(kept.into_iter().map(|one| (one.said, one.found)).collect())
    }

    fn rows(&self) -> (i64, i64) {
        (
            self.count("SELECT count(*) FROM patron_search_keepers"),
            self.count("SELECT count(*) FROM patron_searches"),
        )
    }
}

fn list(searches: &[(&str, usize)]) -> Vec<(String, usize)> {
    let owned = |&(said, found): &(&str, usize)| (said.to_owned(), found);
    searches.iter().map(owned).collect()
}

/// Items 9, 10, 12 and 13: nothing before the patron asks, one line for each search, and
/// nothing left when they stop.
#[test]
fn nothing_is_kept_before_the_patron_asks_nor_after_they_stop() {
    let library = Library::open();
    let (ana, twin) = (library.ana, library.twin);
    library.search(ana, "machado", 3, 0);
    assert_eq!(library.kept(ana), None);
    assert_eq!(library.rows(), (0, 0));

    library.choose(ana, true).unwrap();
    library.choose(twin, true).unwrap();
    assert!(library.store.keeps(ana).unwrap());
    library.search(ana, "machado", 3, 1);
    library.search(ana, "clarice", 0, 2);
    library.search(ana, "machado", 4, 3);
    library.search(twin, "twin", 1, 4);
    assert_eq!(
        library.kept(ana),
        Some(list(&[("machado", 4), ("clarice", 0)]))
    );
    // Asked twice, it goes on as it was.
    library.choose(ana, true).unwrap();
    assert_eq!(library.kept(ana).unwrap().len(), 2);

    library.forget(ana, Some("/search?q=machado"));
    assert_eq!(library.kept(ana), Some(list(&[("clarice", 0)])));
    library.forget(ana, None);
    assert_eq!(library.kept(ana), Some(list(&[])));
    assert_eq!(library.kept(twin), Some(list(&[("twin", 1)])));

    library.search(ana, "clarice", 0, 5);
    library.choose(ana, false).unwrap();
    assert_eq!(library.kept(ana), None);
    assert_eq!(library.rows(), (1, 1));
    // The search under way when they stopped.
    library.search(ana, "late", 1, 6);
    assert_eq!(library.rows(), (1, 1));
    assert_eq!(
        library.choose(PatronId(999), true),
        Err(PatronRefusal::UnknownPatron)
    );
}

/// Item 14: the log says who chose, and of a search nothing at all.
#[test]
fn the_log_never_has_a_search() {
    let library = Library::open();
    library.choose(library.ana, true).unwrap();
    library.search(library.ana, "machado", 3, 1);
    library.forget(library.ana, Some("/search?q=machado"));
    let database = library.database();
    let mut read = database
        .prepare(
            "SELECT kind, command FROM audit_log
             WHERE actor IS NULL AND kind LIKE '%search%' ORDER BY seq",
        )
        .unwrap();
    let logged: Vec<(String, String)> = read
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let kinds: Vec<&str> = logged.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "patrons.choose_kept_searches",
            "patrons.keep_search",
            "patrons.forget_searches"
        ]
    );
    assert!(logged[0].1.contains("\"keeps\":true"), "{logged:?}");
    assert_eq!(logged[1].1, logged[2].1);
    assert!(!logged[1].1.contains("patron"), "{logged:?}");
    assert!(
        logged
            .iter()
            .all(|(_, command)| !command.contains("machado"))
    );
    // Nor does the staff's History of the patron.
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE l.kind LIKE '%search%'"
        ),
        0
    );
}

/// Item 11: the latest ones, and none past the period.
#[test]
fn the_oldest_searches_go() {
    let library = Library::open();
    let ana = library.ana;
    library.choose(ana, true).unwrap();
    let most = i64::try_from(MOST_KEPT).unwrap();
    for minute in 0..=most {
        library.search(ana, &format!("s{minute}"), 1, minute);
    }
    let kept = library.kept(ana).unwrap();
    assert_eq!(kept.len(), MOST_KEPT);
    assert_eq!(kept[0].0, format!("s{most}"));
    assert_eq!(kept[MOST_KEPT - 1].0, "s1");

    library.search(ana, "later", 1, 24 * 60);
    let retention = |today| {
        let retention = Retention::default();
        let command = PatronCommand::ApplyRetention { today, retention };
        submit(&library.store, WriteCommand::Patrons(command));
    };
    // 180 days after 1 December.
    retention(date(2027, 5, 30));
    assert_eq!(library.kept(ana).unwrap().len(), MOST_KEPT);
    retention(date(2027, 5, 31));
    assert_eq!(library.kept(ana), Some(list(&[("later", 1)])));
}

/// Item 15: in the patron's copy, and gone with the patron.
#[test]
fn the_searches_are_exported_and_go_with_the_patron() {
    let library = Library::open();
    let ana = library.ana;
    library.choose(ana, true).unwrap();
    library.search(ana, "machado", 3, 1);
    let export = library.store.export(ana).unwrap().unwrap();
    assert_eq!(export["kept_searches"][0]["said"], "machado");
    assert_eq!(export["kept_searches_since"][0]["since"], at(0).as_second());
    library
        .store
        .apply(STAFF, PatronCommand::Anonymize(ana))
        .unwrap();
    assert_eq!(library.rows(), (0, 0));
}

/// Item 15: the consent was given for one account, so a merge keeps only the one kept.
#[test]
fn a_merge_keeps_only_the_searches_of_the_record_kept() {
    for keeper_keeps in [true, false] {
        let library = Library::open();
        library.choose(library.twin, true).unwrap();
        library.search(library.twin, "twin", 1, 1);
        if keeper_keeps {
            library.choose(library.ana, true).unwrap();
            library.search(library.ana, "ana", 1, 1);
        }
        submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
                keeper: library.ana,
                cardnumber: "200".to_owned(),
                today: date(2026, 12, 21),
            })),
        );
        let left = i64::from(keeper_keeps);
        assert_eq!(library.rows(), (left, left));
        let expected = keeper_keeps.then(|| vec![("ana".to_owned(), 1)]);
        assert_eq!(library.kept(library.ana), expected);
    }
}
