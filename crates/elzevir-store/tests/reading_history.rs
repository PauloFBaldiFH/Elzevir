// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's own reading history as the OPAC account reads it
//! (docs/specs/opac/patron-account.md, items 54 to 58 and 71 to 77; evolution roadmap
//! items W1-13 and W2-26).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, ItemData,
    NewContribution, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_account::{
    HISTORY_PAGE, HistoryAsk, HistoryOrder, HoldEnd, PatronAccounts, ReadingHistoryPage,
};
use elzevir_app::patrons::{
    CategoryChange, HistoryPart, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::catalog::{AgentKind, InstanceId, ItemId};
use elzevir_domain::loan_counts::{DayCounts, LoanCountFields};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A record titled `title` by `author`, with one Item; the Instance and the Item's number.
fn record(store: &ElzevirStore, title: &str, author: Option<&str>) -> (InstanceId, i64) {
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: author
                .into_iter()
                .map(|heading| NewContribution {
                    kind: AgentKind::Person,
                    heading: heading.to_owned(),
                    role: Some("aut".to_owned()),
                    role_term: None,
                    primary: true,
                    name_parts: Vec::new(),
                    identifiers: Vec::new(),
                    authority: None,
                })
                .collect(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: title.to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData::new("B1", "P1"),
        }))),
    );
    let item = store.items(instance).unwrap().first().unwrap().id.0;
    (instance, item)
}

/// A library with two fictional patrons, Ana (who keeps a reading history) and Bruno
/// (who does not), and three records: "Zebra" by Assis, "abelha" by Queiroz, "Mapa".
struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    ana: PatronId,
    bruno: PatronId,
    zebra: (InstanceId, i64),
    abelha: (InstanceId, i64),
    mapa: (InstanceId, i64),
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        );
    }
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let patron = |card: &str, name: &str, reading_history| {
        let WriteOutput::Patrons(PatronOutput::Added(id)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some(name.to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        id
    };
    let ana = patron("000401", "Ana", ReadingHistory::Kept);
    let bruno = patron("000402", "Bruno", ReadingHistory::NotKept);
    let zebra = record(&store, "Zebra", Some("Assis, Machado de"));
    let abelha = record(&store, "abelha", Some("Queiroz, Rachel de"));
    let mapa = record(&store, "Mapa", None);
    Library {
        dir,
        store,
        ana,
        bruno,
        zebra,
        abelha,
        mapa,
    }
}

impl Library {
    /// A returned loan of `item`, put straight in as the check-in writes it: only the
    /// patron, the Item and the days matter here.
    fn returned(&self, patron: Option<PatronId>, item: i64, issued: &str, returned: &str) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute(
                "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due,
                                             on_site, returned_at, return_branch_id)
                 VALUES (?1, ?2, 1, ?3 || 'T09:00:00-03:00[America/Sao_Paulo]', ?4, 0,
                         ?4 || 'T10:00:00-03:00[America/Sao_Paulo]', 1)",
                rusqlite::params![item, patron.map(|id| id.0), issued, returned],
            )
            .unwrap();
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn history(&self, patron: PatronId, ask: HistoryAsk) -> Option<ReadingHistoryPage> {
        self.store.reading_history(patron, ask).unwrap()
    }
}

const fn ask(page: usize, order: HistoryOrder) -> HistoryAsk {
    HistoryAsk {
        page,
        order,
        kept_from: None,
        search: None,
    }
}

fn titles(page: &ReadingHistoryPage) -> Vec<&str> {
    page.loans
        .iter()
        .map(|loan| loan.title.as_deref().unwrap_or("-"))
        .collect()
}

#[test]
fn only_the_patron_who_consents_has_a_history_and_only_their_own_loans() {
    let library = library();
    library.returned(
        Some(library.ana),
        library.zebra.1,
        "2026-10-01",
        "2026-10-08",
    );
    library.returned(
        Some(library.ana),
        library.abelha.1,
        "2026-11-01",
        "2026-11-05",
    );
    // Returned without consent: the check-in kept no patron.
    library.returned(None, library.mapa.1, "2026-11-10", "2026-11-12");
    library.returned(
        Some(library.bruno),
        library.mapa.1,
        "2026-09-01",
        "2026-09-02",
    );

    let page = library
        .history(library.ana, ask(1, HistoryOrder::Returned))
        .unwrap();
    assert_eq!((page.total, page.page, page.pages()), (2, 1, 1));
    assert_eq!(titles(&page), ["abelha", "Zebra"]);
    let latest = &page.loans[0];
    assert_eq!(latest.author.as_deref(), Some("Queiroz, Rachel de"));
    assert_eq!(latest.record, Some(library.abelha.0));
    assert_eq!(
        (latest.issued, latest.returned),
        (date(2026, 11, 1), date(2026, 11, 5))
    );
    // Bruno does not keep a history: no page, even with a row that names him.
    assert_eq!(
        library.history(library.bruno, ask(1, HistoryOrder::Returned)),
        None
    );
    // Nobody: no page.
    assert_eq!(
        library.history(PatronId(9_999), ask(1, HistoryOrder::Returned)),
        None
    );

    // Consent withdrawn: the page is gone, and nothing was erased (item 27), so it is
    // back when the patron agrees again.
    let choose = |choice| {
        library
            .store
            .set_reading_history(library.ana, choice)
            .unwrap();
    };
    choose(ReadingHistory::NotKept);
    assert_eq!(
        library.history(library.ana, ask(1, HistoryOrder::Returned)),
        None
    );
    choose(ReadingHistory::Kept);
    let again = library.history(library.ana, ask(1, HistoryOrder::Returned));
    assert_eq!(again.unwrap().total, 2);

    // Anonymized: no page, and the loans no longer name anyone.
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    );
    assert_eq!(
        library.history(library.ana, ask(1, HistoryOrder::Returned)),
        None
    );
}

#[test]
fn the_history_is_ordered_paged_and_cut_at_the_retention_period() {
    let library = library();
    library.returned(
        Some(library.ana),
        library.zebra.1,
        "2026-10-01",
        "2026-10-08",
    );
    library.returned(
        Some(library.ana),
        library.abelha.1,
        "2026-11-01",
        "2026-11-05",
    );
    library.returned(
        Some(library.ana),
        library.mapa.1,
        "2026-09-01",
        "2026-09-03",
    );
    let read = |order| library.history(library.ana, ask(1, order)).unwrap();
    assert_eq!(
        titles(&read(HistoryOrder::Returned)),
        ["abelha", "Zebra", "Mapa"]
    );
    // Capitals do not decide the order by title.
    assert_eq!(
        titles(&read(HistoryOrder::Title)),
        ["abelha", "Mapa", "Zebra"]
    );
    // A title without an author comes after those that have one.
    assert_eq!(
        titles(&read(HistoryOrder::Author)),
        ["Zebra", "abelha", "Mapa"]
    );

    // A return before the first day kept does not show, even before the daily run takes
    // its patron away (lgpd.md, item 21); the day itself still does.
    let within = |day| {
        library
            .history(
                library.ana,
                HistoryAsk {
                    kept_from: Some(day),
                    ..ask(1, HistoryOrder::Returned)
                },
            )
            .unwrap()
    };
    assert_eq!(titles(&within(date(2026, 10, 8))), ["abelha", "Zebra"]);
    assert_eq!(within(date(2026, 10, 9)).total, 1);
    assert_eq!(within(date(2027, 1, 1)).total, 0);
    assert_eq!(within(date(2027, 1, 1)).pages(), 1);

    // Twenty a page; a page past the last one, or page 0, reads as a real page.
    for day in 1..=22 {
        let day = format!("2026-08-{day:02}");
        library.returned(Some(library.ana), library.zebra.1, &day, &day);
    }
    let first = library
        .history(library.ana, ask(0, HistoryOrder::Returned))
        .unwrap();
    assert_eq!((first.total, first.page, first.pages()), (25, 1, 2));
    assert_eq!(first.loans.len(), HISTORY_PAGE);
    let last = library
        .history(library.ana, ask(99, HistoryOrder::Returned))
        .unwrap();
    assert_eq!((last.page, last.loans.len()), (2, 5));
    assert_eq!(last.loans[4].returned, date(2026, 8, 1));
}

#[test]
fn a_hidden_record_has_no_link_and_a_deleted_item_keeps_its_title() {
    let library = library();
    library.returned(
        Some(library.ana),
        library.zebra.1,
        "2026-10-01",
        "2026-10-08",
    );
    library.returned(
        Some(library.ana),
        library.abelha.1,
        "2026-11-01",
        "2026-11-05",
    );
    // "Zebra" is hidden from the public catalogue; the Item of "abelha" is deleted, with
    // its record.
    let version = library
        .store
        .instance(library.zebra.0)
        .unwrap()
        .unwrap()
        .version;
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: library.zebra.0,
            row_version: version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }))),
    );
    let mut deletion = ItemDeletion::new(vec![ItemId(library.abelha.1)]).unwrap();
    deletion.delete_empty = true;
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::DeleteItems(deletion)),
    );
    let page = library
        .history(library.ana, ask(1, HistoryOrder::Returned))
        .unwrap();
    // The patron still reads what they borrowed, without a link to what the public
    // catalogue no longer shows.
    assert_eq!(titles(&page), ["abelha", "Zebra"]);
    assert_eq!(page.loans[0].record, None);
    assert_eq!(page.loans[1].record, None);
}

/// An ended hold of `instance`, put straight in as the hold's end writes it.
fn ended_hold(library: &Library, patron: Option<PatronId>, instance: InstanceId) {
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO ended_holds (patron_id, instance_id, pickup_id, placed_on, ended_at,
                                      outcome)
             VALUES (?1, ?2, 1, '2026-10-01', '2026-10-02T10:00:00Z', 'CANCELLED')",
            rusqlite::params![patron.map(|id| id.0), instance.0],
        )
        .unwrap();
}

fn named(library: &Library, table: &str, patron: PatronId) -> i64 {
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            &format!("SELECT count(*) FROM {table} WHERE patron_id = ?1"),
            [patron.0],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn the_search_folds_accents_and_reads_the_whole_history() {
    let library = library();
    let etica = record(&library.store, "Ética a Nicômaco", Some("Aristóteles"));
    library.returned(Some(library.ana), etica.1, "2026-10-01", "2026-10-08");
    library.returned(
        Some(library.ana),
        library.abelha.1,
        "2026-11-01",
        "2026-11-05",
    );
    for day in 1..=22 {
        let day = format!("2026-08-{day:02}");
        library.returned(Some(library.ana), library.zebra.1, &day, &day);
    }
    let found = |search: &str, page| {
        library
            .history(
                library.ana,
                HistoryAsk {
                    search: Some(search.to_owned()),
                    ..ask(page, HistoryOrder::Returned)
                },
            )
            .unwrap()
    };
    // Item 71: capitals, accents and punctuation do not matter; the author counts too.
    assert_eq!(titles(&found("etica", 1)), ["Ética a Nicômaco"]);
    assert_eq!(titles(&found("ARISTOTELES", 1)), ["Ética a Nicômaco"]);
    assert_eq!(titles(&found("queiroz", 1)), ["abelha"]);
    // Counted before the cut, and the second page holds the rest.
    let zebras = found("zebra", 2);
    assert_eq!((zebras.total, zebras.page, zebras.loans.len()), (22, 2, 2));
    assert_eq!(found("nada disso", 1).total, 0);
    // A blank search lists everything.
    assert_eq!(found("  ", 1).total, 24);

    // Item 72: the whole history, the latest return first, within the period.
    let whole = library
        .store
        .whole_reading_history(library.ana, Some(date(2026, 10, 1)))
        .unwrap()
        .unwrap();
    let whole: Vec<_> = whole.iter().map(|loan| loan.title.clone()).collect();
    assert_eq!(
        whole,
        [
            Some("abelha".to_owned()),
            Some("Ética a Nicômaco".to_owned())
        ]
    );
    assert_eq!(
        library
            .store
            .whole_reading_history(library.bruno, None)
            .unwrap(),
        None
    );
}

#[test]
fn a_patron_forgets_their_loans_their_holds_or_both() {
    let library = library();
    library.returned(
        Some(library.ana),
        library.abelha.1,
        "2026-11-01",
        "2026-11-05",
    );
    library.returned(
        Some(library.bruno),
        library.mapa.1,
        "2026-11-01",
        "2026-11-05",
    );
    ended_hold(&library, Some(library.ana), library.zebra.0);
    ended_hold(&library, Some(library.bruno), library.zebra.0);

    // Item 74: the holds only, then the loans; Bruno's rows stay his.
    let forget = |part| library.store.forget_history(library.ana, part).unwrap();
    assert_eq!(forget(HistoryPart::Holds), (0, 1));
    assert_eq!(named(&library, "ended_holds", library.ana), 0);
    assert_eq!(named(&library, "returned_loans", library.ana), 1);
    assert_eq!(forget(HistoryPart::All), (1, 0));
    assert_eq!(
        library
            .history(library.ana, ask(1, HistoryOrder::Returned))
            .unwrap()
            .total,
        0
    );
    assert_eq!(named(&library, "returned_loans", library.bruno), 1);
    assert_eq!(named(&library, "ended_holds", library.bruno), 1);
    // The rows stay, without anyone, for the statistics.
    let kept: i64 = rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM returned_loans) + (SELECT count(*) FROM ended_holds)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, 4);
    // Forgetting again finds nothing; a patron who is not there is refused.
    assert_eq!(forget(HistoryPart::Loans), (0, 0));
    assert!(
        library
            .store
            .forget_history(PatronId(9_999), HistoryPart::All)
            .is_err()
    );
}

/// An ended hold of `instance` placed on `placed`, with its outcome and reason.
fn hold_ended(
    library: &Library,
    patron: Option<PatronId>,
    instance: InstanceId,
    placed: &str,
    (outcome, reason): (&str, Option<&str>),
) {
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO ended_holds (patron_id, instance_id, pickup_id, placed_on, ended_at,
                                      outcome, cancellation_reason)
             VALUES (?1, ?2, 1, ?3, ?3 || 'T18:00:00-03:00[America/Sao_Paulo]', ?4, ?5)",
            rusqlite::params![patron.map(|id| id.0), instance.0, placed, outcome, reason],
        )
        .unwrap();
}

#[test]
fn ended_holds_show_under_consent_the_latest_placed_first() {
    let library = library();
    hold_ended(
        &library,
        Some(library.ana),
        library.zebra.0,
        "2026-09-01",
        ("FILLED", None),
    );
    hold_ended(
        &library,
        Some(library.ana),
        library.abelha.0,
        "2026-11-01",
        ("CANCELLED", Some("Comprou o livro")),
    );
    hold_ended(
        &library,
        Some(library.ana),
        library.mapa.0,
        "2026-10-01",
        ("CANCELLED", None),
    );
    hold_ended(
        &library,
        Some(library.bruno),
        library.mapa.0,
        "2026-10-05",
        ("FILLED", None),
    );
    let read =
        |patron, page, kept_from| library.store.ended_holds(patron, page, kept_from).unwrap();
    // Items 75 and 76: Ana's three, the latest placed first, each with how it ended.
    let page = read(library.ana, 1, None).unwrap();
    assert_eq!((page.total, page.page, page.pages()), (3, 1, 1));
    let shown: Vec<_> = page
        .holds
        .iter()
        .map(|hold| (hold.title.as_deref().unwrap(), hold.end.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "abelha",
                HoldEnd::Cancelled(Some("Comprou o livro".to_owned()))
            ),
            ("Mapa", HoldEnd::Cancelled(None)),
            ("Zebra", HoldEnd::PickedUp),
        ]
    );
    let first = &page.holds[0];
    assert_eq!(first.author.as_deref(), Some("Queiroz, Rachel de"));
    assert_eq!(first.pickup, "Central");
    assert_eq!(
        (first.placed, first.ended, first.record),
        (date(2026, 11, 1), date(2026, 11, 1), Some(library.abelha.0))
    );
    // The retention period leaves out what ended before it; a page past the last reads
    // as the last.
    assert_eq!(
        read(library.ana, 1, Some(date(2026, 10, 1))).unwrap().total,
        2
    );
    assert_eq!(read(library.ana, 9, None).unwrap().page, 1);
    // No consent, nobody: no page (item 75).
    assert_eq!(read(library.bruno, 1, None), None);
    assert_eq!(read(PatronId(9_999), 1, None), None);
    // Forgetting the holds empties it (item 77).
    library
        .store
        .forget_history(library.ana, HistoryPart::Holds)
        .unwrap();
    assert_eq!(read(library.ana, 1, None).unwrap().total, 0);
}

/// loan-counts.md, items 2 to 5: the day's counts of a patron take their open loans and
/// what they returned today, by the fields the library chose.
#[test]
fn the_loan_counts_of_the_day_follow_the_fields_the_library_chose() {
    let library = library();
    let today = date(2026, 11, 12);
    let lend = |patron: PatronId, item: i64, issued: &str| {
        library
            .database()
            .execute(
                "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 VALUES (?1, ?2, 1, ?3 || 'T23:30:00-03:00[America/Sao_Paulo]', '2026-12-01', 0)",
                rusqlite::params![item, patron.0, issued],
            )
            .unwrap();
    };
    let ana = Some(library.ana);
    library
        .database()
        .execute_batch(
            "INSERT INTO collections (id, branch_id, name) VALUES (71, 1, 'Literatura');
             UPDATE items SET collection_id = 71;",
        )
        .unwrap();
    // Taken before today and back today; taken and back today; back on another day.
    library.returned(ana, library.zebra.1, "2026-10-01", "2026-11-12");
    library.returned(ana, library.abelha.1, "2026-11-12", "2026-11-12");
    library.returned(ana, library.mapa.1, "2026-10-01", "2026-11-11");
    lend(library.ana, library.abelha.1, "2026-11-12");
    lend(library.ana, library.mapa.1, "2026-11-11");
    // Bruno keeps no history: the return kept no patron.
    library.returned(None, library.zebra.1, "2026-10-01", "2026-11-12");

    let day = |before, lent, returned, now| DayCounts {
        before,
        lent,
        returned,
        now,
    };
    let named = |name: &str| Some(name.to_owned());
    let counts = library.store.loan_counts(library.ana, today).unwrap();
    // Koha's default: location, circulation policy and collection.
    assert_eq!(
        counts.lines,
        [(
            vec![None, named("Livros"), named("Literatura")],
            day(2, 2, 2, 2)
        )]
    );
    assert_eq!(counts.total, day(2, 2, 2, 2));
    let bruno = library.store.loan_counts(library.bruno, today).unwrap();
    assert_eq!((bruno.lines, bruno.total), (vec![], day(0, 0, 0, 0)));

    let choose = |fields: &str| {
        submit(
            &library.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
                values: vec![(
                    Choice(ChoiceKey::LoanCountFields),
                    ChoiceValue::OptionSet(OptionSet::from_text(fields).unwrap()),
                )],
            }),
        );
        library.store.loan_counts(library.ana, today).unwrap()
    };
    let by_branch = choose("holdingbranch");
    assert_eq!(by_branch.lines, [(vec![named("Central")], day(2, 2, 2, 2))]);
    let whole = choose("");
    assert_eq!(whole.fields, LoanCountFields::NONE);
    assert_eq!(whole.total, day(2, 2, 2, 2));

    // An Item deleted after its return counts with what it was.
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::DeleteItems(
            ItemDeletion::new(vec![ItemId(library.zebra.1)]).unwrap(),
        )),
    );
    let after = choose("ccode");
    assert_eq!(after.lines, [(vec![named("Literatura")], day(2, 2, 2, 2))]);
}
