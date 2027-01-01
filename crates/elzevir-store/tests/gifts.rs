// SPDX-License-Identifier: GPL-3.0-or-later
//! What enters the library without a purchase (docs/specs/acquisitions/gifts.md, items 17
//! to 26; evolution roadmap item W3-23), with fictitious people and books.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::SendId;
use elzevir_app::catalog::{CatalogCommand, CatalogReader as _, CatalogRefusal};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::donors::{
    DonorChangeRefusal, DonorCommand, DonorId, DonorName, DonorOutput, Donors, DonorsError,
};
use elzevir_app::export::RecordSource as _;
use elzevir_app::gifts::{
    Acceptance, AcceptedAs, CopyCounts, Decision, EntryQuery, GiftChangeRefusal, GiftCommand,
    GiftEntry, GiftEntryId, GiftOutput, GiftTitleId, Gifts, GiftsError, StoredEntry, StoredTitle,
};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::order_line_items::{ItemsRefusal, LineCopies};
use elzevir_app::order_record::ShortRecord;
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory, Retention,
};
use elzevir_app::quality_rules::QualityRulesStore as _;
use elzevir_app::reports::{Period, ReportReader as _};
use elzevir_app::search::document_of;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::donor::{Donor, DonorForm, DonorKind};
use elzevir_domain::acquisitions::gift::{
    Destination, GiftKind, GiftRefusal, GiftTitle, ItemSource,
};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use rusqlite::Connection;

const TODAY: Date = date(2027, 3, 10);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        let library = Self { dir, store };
        let code = |table, code: &str| NamedCode {
            table,
            code: code.to_owned(),
            name: code.to_owned(),
        };
        library.catalog(CatalogCommand::NameCodes(vec![
            code(CodeTable::Branch, "Central"),
            code(CodeTable::ItemType, "Livro"),
        ]));
        library
    }

    fn catalog(&self, command: CatalogCommand) {
        if let Err(refusal) = self.try_catalog(command) {
            panic!("refused: {refusal:?}");
        }
    }

    fn try_catalog(&self, command: CatalogCommand) -> Result<(), CatalogRefusal> {
        let done = self.store.submit(WriteCommand::Catalog(command)).unwrap();
        match done.wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn change(&self, command: GiftCommand) -> Result<GiftOutput, GiftChangeRefusal> {
        match self.store.change_gifts(StaffId(0), command) {
            Ok(output) => Ok(output),
            Err(GiftsError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("unexpected {other:?}"),
        }
    }

    fn donor(&self, donor: Donor) -> DonorId {
        self.store
            .change_donor(
                StaffId(0),
                DonorCommand::Add {
                    donor,
                    same_name: false,
                    today: TODAY,
                },
            )
            .map(DonorOutput::donor)
            .unwrap()
    }

    fn change_donor(&self, command: DonorCommand) -> Result<DonorOutput, DonorChangeRefusal> {
        match self.store.change_donor(StaffId(0), command) {
            Ok(output) => Ok(output),
            Err(DonorsError::Refused(refusal)) => Err(refusal),
            Err(other) => panic!("unexpected {other:?}"),
        }
    }

    fn patrons(&self, command: PatronCommand) -> PatronOutput {
        let done = self.store.submit(WriteCommand::Patrons(command)).unwrap();
        let Ok(WriteOutput::Patrons(output)) = done.wait() else {
            panic!("refused");
        };
        output
    }

    fn create(&self, entry: GiftEntry) -> GiftEntryId {
        self.change(GiftCommand::Create {
            entry,
            today: TODAY,
            send: None,
        })
        .unwrap()
        .entry()
    }

    fn title(&self, entry: GiftEntryId, title: &str, copies: u16) -> StoredTitle {
        let output = self.change(GiftCommand::AddTitle {
            send: None,
            entry,
            title: GiftTitle {
                title: title.to_owned(),
                copies,
                ..GiftTitle::default()
            },
        });
        let Ok(GiftOutput::TitleSaved(_, id)) = output else {
            panic!("refused: {output:?}");
        };
        self.stored_title(entry, id)
    }

    fn entry(&self, id: GiftEntryId) -> StoredEntry {
        self.store
            .gift_entry(id, Some(StaffId(0)))
            .unwrap()
            .unwrap()
    }

    fn stored_title(&self, entry: GiftEntryId, id: GiftTitleId) -> StoredTitle {
        let stored = self.entry(entry);
        stored.titles.into_iter().find(|t| t.id == id).unwrap()
    }

    fn accept(
        &self,
        entry: GiftEntryId,
        title: &StoredTitle,
        accepted: u16,
        record: AcceptedAs,
    ) -> Result<(InstanceId, Vec<ItemId>), GiftChangeRefusal> {
        let output = self.change(accepting(entry, title, accepted, record, None))?;
        let GiftOutput::Accepted(done) = output else {
            panic!("unexpected {output:?}");
        };
        Ok((done.instance, done.items))
    }

    fn refuse(
        &self,
        entry: GiftEntryId,
        title: &StoredTitle,
    ) -> Result<GiftOutput, GiftChangeRefusal> {
        self.change(GiftCommand::Refuse {
            entry,
            id: title.id,
            row_version: title.row_version,
            destination: Destination::PassedOn,
            today: TODAY,
        })
    }

    fn reopen(&self, entry: GiftEntryId, id: GiftTitleId) -> Result<GiftOutput, GiftChangeRefusal> {
        self.change(GiftCommand::Reopen {
            entry,
            id,
            row_version: self.stored_title(entry, id).row_version,
        })
    }

    fn delete_item(&self, item: ItemId) {
        self.catalog(CatalogCommand::DeleteItems(ItemDeletion {
            items: vec![item],
            delete_empty: false,
        }));
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn number(&self, sql: &str) -> i64 {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    /// How many Items have each source, in alphabetical order.
    fn sources(&self) -> Vec<(String, i64)> {
        self.connection()
            .prepare("SELECT source, count(*) FROM item_sources GROUP BY 1 ORDER BY 1")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn accepting(
    entry: GiftEntryId,
    title: &StoredTitle,
    accepted: u16,
    record: AcceptedAs,
    barcode: Option<&str>,
) -> GiftCommand {
    GiftCommand::Accept {
        entry,
        acceptance: Box::new(Acceptance {
            title: title.id,
            row_version: title.row_version,
            record,
            accepted,
            copies: LineCopies {
                fields: elzevir_app::items::ItemFields {
                    barcode: barcode.map(str::to_owned),
                    inventory_number: None,
                    home_branch: BranchId(1),
                    holding_branch: BranchId(1),
                    policy: PolicyId(1),
                    call_number: None,
                    location: None,
                    collection: None,
                    copy_number: None,
                    price: None,
                },
                auto_barcode: AutoBarcode::Off,
                acquired_on: TODAY,
            },
            today: TODAY,
        }),
    }
}

fn new_record(title: &str) -> AcceptedAs {
    let short = ShortRecord {
        title: title.to_owned(),
        ..ShortRecord::default()
    };
    AcceptedAs::New(Box::new(short.record().unwrap()))
}

fn gift(donor: Option<DonorId>) -> GiftEntry {
    GiftEntry {
        kind: GiftKind::Gift,
        donor,
        branch: BranchId(1),
        received_on: TODAY,
        note: String::new(),
    }
}

fn person(name: &str) -> Donor {
    DonorForm {
        kind: DonorKind::Person,
        name: name.to_owned(),
        ..DonorForm::default()
    }
    .checked()
    .unwrap()
}

/// The card's acceptance (W3-23): 20 books given, 15 accepted and 5 refused.
#[test]
fn of_twenty_books_given_fifteen_stay_and_five_go_on() {
    let library = Library::open();
    let donor = library.donor(person("Ana Fictícia"));
    let entry = library.create(gift(Some(donor)));
    let titles = (1..=20)
        .map(|number| library.title(entry, &format!("Livro fictício {number}"), 1))
        .collect::<Vec<_>>();
    for title in &titles[..15] {
        library
            .accept(entry, title, 1, new_record(&title.title.title))
            .unwrap();
    }
    for title in &titles[15..] {
        library.refuse(entry, title).unwrap();
    }
    assert_eq!(library.sources(), [("gift".to_owned(), 15)]);
    assert_eq!(library.number("SELECT count(*) FROM items"), 15);
    assert_eq!(library.number("SELECT count(*) FROM order_lines"), 0);
    assert_eq!(library.number("SELECT count(*) FROM baskets"), 0);

    let query = EntryQuery {
        names_for: Some(StaffId(0)),
        ..EntryQuery::default()
    };
    let page = library.store.gift_entries(&query).unwrap();
    assert_eq!(page.total, 1);
    let line = page.lines.first().unwrap();
    assert_eq!(
        line.copies,
        CopyCounts {
            waiting: 0,
            accepted: 15,
            refused: 5
        }
    );
    let named = DonorName::Known("Ana Fictícia".to_owned());
    assert_eq!(line.donor, Some((donor, named)));
    // One line in the report of entries, on the day it came and not on another.
    let report = |from, to| library.store.gifts(Period { from, to }).unwrap();
    let lines = report(TODAY, TODAY);
    assert_eq!(lines.len(), 1);
    let reported = lines.first().unwrap();
    assert_eq!((reported.entry, reported.copies), (entry, line.copies));
    assert_eq!(reported.branch, "Central");
    assert!(report(date(2027, 1, 1), date(2027, 3, 9)).is_empty());
    // Nothing waits any more, and another donor gave nothing.
    let waiting = EntryQuery {
        waiting: true,
        ..query
    };
    assert_eq!(library.store.gift_entries(&waiting).unwrap().total, 0);
    let other = EntryQuery {
        donor: Some(DonorId(99)),
        ..query
    };
    assert_eq!(library.store.gift_entries(&other).unwrap().total, 0);

    // The next title starts where the last Item went; another entry starts empty.
    let place = library.store.last_place(entry).unwrap().unwrap();
    assert_eq!(place.branch, BranchId(1));
    assert!(place.policy.is_some());
    let empty = library.create(gift(None));
    assert_eq!(library.store.last_place(empty).unwrap(), None);
}

#[test]
fn part_of_the_copies_may_stay_and_the_others_wait() {
    let library = Library::open();
    let entry = library.create(gift(None));
    let title = library.title(entry, "O rio fictício", 5);
    let accept = |accepted| library.accept(entry, &title, accepted, new_record("O rio"));
    for wrong in [0, 6] {
        let refusal = GiftChangeRefusal::Invalid(GiftRefusal::Copies);
        assert_eq!(accept(wrong), Err(refusal));
    }
    assert_eq!(library.number("SELECT count(*) FROM instances"), 0);
    let (instance, items) = accept(2).unwrap();
    assert_eq!(items.len(), 2);
    let stored = library.entry(entry);
    assert_eq!(stored.donor, None);
    let [kept, rest] = stored.titles.as_slice() else {
        panic!("{stored:?}");
    };
    assert_eq!(
        kept.decision,
        Decision::Accepted {
            instance: Some(instance),
            items: 2,
            on: TODAY
        }
    );
    assert_eq!((rest.title.copies, rest.decision), (3, Decision::Waiting));
    // Sending the same form again makes no second Items.
    assert_eq!(accept(2), Err(GiftChangeRefusal::AlreadyAccepted));
    // The others join the record the first ones made.
    let stored = AcceptedAs::Stored(instance);
    assert_eq!(library.accept(entry, rest, 3, stored).unwrap().0, instance);
    assert_eq!(library.sources(), [("gift".to_owned(), 5)]);
}

#[test]
fn an_entry_names_who_and_where_or_is_refused() {
    let library = Library::open();
    let try_create = |entry| {
        library.change(GiftCommand::Create {
            entry,
            today: TODAY,
            send: None,
        })
    };
    let exchange = GiftEntry {
        kind: GiftKind::Exchange,
        ..gift(None)
    };
    let nobody = GiftChangeRefusal::Invalid(GiftRefusal::ExchangeWithoutDonor);
    assert_eq!(try_create(exchange), Err(nobody));
    assert_eq!(
        try_create(gift(Some(DonorId(9)))),
        Err(GiftChangeRefusal::UnknownDonor)
    );
    let elsewhere = GiftEntry {
        branch: BranchId(9),
        ..gift(None)
    };
    assert_eq!(try_create(elsewhere), Err(GiftChangeRefusal::UnknownBranch));

    let donor = library.donor(person("Ana Fictícia"));
    let noted = GiftEntry {
        note: "Da estante de Ana Fictícia".to_owned(),
        ..gift(Some(donor))
    };
    let entry = library.create(noted.clone());
    // The donor's history holds the entry, so it stays, and erasing takes the note too.
    let row_version = 1;
    assert_eq!(
        library.change_donor(DonorCommand::Delete {
            id: donor,
            row_version
        }),
        Err(DonorChangeRefusal::HasEntries { entries: 1 })
    );
    library
        .change_donor(DonorCommand::Erase {
            id: donor,
            row_version,
        })
        .unwrap();
    let stored = library.entry(entry);
    assert_eq!(stored.donor, Some(DonorName::Erased));
    assert_eq!(stored.entry.note, "");
    assert_eq!(
        try_create(gift(Some(donor))),
        Err(GiftChangeRefusal::ErasedDonor)
    );
    // An entry that already names an erased donor may still be corrected.
    let edit = |row_version| {
        library.change(GiftCommand::Edit {
            id: entry,
            row_version,
            entry: GiftEntry {
                received_on: date(2027, 3, 9),
                ..gift(Some(donor))
            },
            today: TODAY,
        })
    };
    assert_eq!(edit(1), Err(GiftChangeRefusal::Stale));
    assert_eq!(edit(2), Ok(GiftOutput::Saved(entry)));
    let log: String = library
        .connection()
        .query_row(
            "SELECT group_concat(kind || command) FROM audit_log WHERE kind LIKE 'gifts.%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(log.contains("gifts.create"), "{log}");
    assert!(!log.contains("Fictícia"), "{log}");
}

#[test]
fn a_decision_goes_back_only_while_no_item_depends_on_it() {
    let library = Library::open();
    let entry = library.create(gift(None));
    let title = library.title(entry, "O rio fictício", 1);
    assert_eq!(
        library.reopen(entry, title.id),
        Err(GiftChangeRefusal::AlreadyWaiting)
    );
    // Accepted after it was refused.
    library.refuse(entry, &title).unwrap();
    assert_eq!(library.refuse(entry, &title), Err(GiftChangeRefusal::Stale));
    let refused = library.stored_title(entry, title.id);
    let (instance, items) = library
        .accept(entry, &refused, 1, new_record("O rio"))
        .unwrap();
    let accepted = library.stored_title(entry, title.id);
    assert_eq!(
        library.refuse(entry, &accepted),
        Err(GiftChangeRefusal::AlreadyAccepted)
    );
    assert_eq!(
        library.reopen(entry, title.id),
        Err(GiftChangeRefusal::HasItems { items: 1 })
    );
    let delete = |row_version| {
        library.change(GiftCommand::Delete {
            id: entry,
            row_version,
        })
    };
    assert_eq!(delete(1), Err(GiftChangeRefusal::HasAccepted { titles: 1 }));
    // The Item given is deleted: the entry says so, and the title may be decided again.
    library.delete_item(*items.first().unwrap());
    assert_eq!(library.sources(), []);
    assert_eq!(
        library.stored_title(entry, title.id).decision,
        Decision::Accepted {
            instance: Some(instance),
            items: 0,
            on: TODAY
        }
    );
    library.reopen(entry, title.id).unwrap();
    let waiting = library.stored_title(entry, title.id);
    assert_eq!(waiting.decision, Decision::Waiting);
    // An entry all refused, or by mistake, goes whole.
    library.refuse(entry, &waiting).unwrap();
    assert_eq!(delete(1), Ok(GiftOutput::Deleted(entry)));
    assert_eq!(library.number("SELECT count(*) FROM gift_titles"), 0);
}

/// The list of titles received that wait for cataloging: the record and the day.
fn to_catalog(library: &Library) -> Vec<(InstanceId, Date)> {
    let page = library.store.titles_to_catalog(1).unwrap();
    let titles = page.titles.into_iter();
    titles
        .map(|title| (title.instance, title.received_on))
        .collect()
}

/// Item 22a, and items 24 to 27 of docs/specs/catalog/quality-rules.md.
#[test]
fn the_first_copy_given_puts_the_title_before_who_catalogs_it() {
    let library = Library::open();
    let entry = library.create(gift(None));
    let title = library.title(entry, "O rio fictício", 3);
    library.refuse(entry, &title).unwrap();
    assert_eq!(to_catalog(&library), []);

    // Two of the three copies, and then the other: the title waits once.
    let refused = library.stored_title(entry, title.id);
    let (instance, items) = library
        .accept(entry, &refused, 2, new_record("O rio"))
        .unwrap();
    let waiting = [(instance, TODAY)];
    assert_eq!(to_catalog(&library), waiting);
    let rest = library.entry(entry).titles.pop().unwrap();
    let (_, others) = library
        .accept(entry, &rest, 1, AcceptedAs::Stored(instance))
        .unwrap();
    assert_eq!(to_catalog(&library), waiting);

    // Putting one back to wait leaves the other, and putting both back takes it off.
    for item in items {
        library.delete_item(item);
    }
    library.reopen(entry, title.id).unwrap();
    assert_eq!(to_catalog(&library), waiting);
    library.delete_item(*others.first().unwrap());
    library.reopen(entry, rest.id).unwrap();
    assert_eq!(to_catalog(&library), []);
}

/// Item 24 of docs/specs/catalog/quality-rules.md: one more copy of a title cataloged when
/// the first one came does not wait again.
#[test]
fn one_more_copy_given_of_a_title_does_not_wait_for_cataloging() {
    let library = Library::open();
    let entry = library.create(gift(None));
    let first = library.title(entry, "O rio fictício", 1);
    let (instance, _) = library
        .accept(entry, &first, 1, new_record("O rio"))
        .unwrap();
    library.catalog(CatalogCommand::FinishCataloging(instance));
    assert_eq!(to_catalog(&library), []);
    let more = library.title(entry, "O rio fictício", 1);
    library
        .accept(entry, &more, 1, AcceptedAs::Stored(instance))
        .unwrap();
    assert_eq!(to_catalog(&library), []);

    // Nor does one of a title whose only Item has no known source.
    let connection = library.connection();
    connection
        .execute("UPDATE gift_titles SET instance_id = NULL", [])
        .unwrap();
    connection.execute("DELETE FROM item_sources", []).unwrap();
    let again = library.title(entry, "O rio fictício", 1);
    library
        .accept(entry, &again, 1, AcceptedAs::Stored(instance))
        .unwrap();
    assert_eq!(to_catalog(&library), []);
}

#[test]
fn a_refused_acceptance_writes_nothing() {
    let library = Library::open();
    let entry = library.create(gift(None));
    let first = library.title(entry, "Um", 1);
    let second = library.title(entry, "Outro", 1);
    let with =
        |title, record, barcode| library.change(accepting(entry, title, 1, record, Some(barcode)));
    with(&first, new_record("Um"), "FICT-1").unwrap();
    assert_eq!(
        with(&second, new_record("Outro"), "FICT-1"),
        Err(GiftChangeRefusal::Items(ItemsRefusal::BarcodeTaken))
    );
    assert_eq!(
        with(&second, AcceptedAs::Stored(InstanceId(99)), "FICT-2"),
        Err(GiftChangeRefusal::UnknownRecord)
    );
    assert_eq!(library.number("SELECT count(*) FROM instances"), 1);
    assert_eq!(
        library.stored_title(entry, second.id).decision,
        Decision::Waiting
    );
    // A title is found only in its own entry.
    let other = library.create(gift(None));
    assert_eq!(
        library.refuse(other, &second),
        Err(GiftChangeRefusal::UnknownTitle)
    );
}

#[test]
fn an_entry_corrected_to_an_exchange_corrects_its_items() {
    let library = Library::open();
    let entry = library.create(gift(None));
    let title = library.title(entry, "Um", 1);
    library.accept(entry, &title, 1, new_record("Um")).unwrap();
    let school = library.donor(person("Escola Fictícia"));
    library
        .change(GiftCommand::Edit {
            id: entry,
            row_version: 1,
            entry: GiftEntry {
                kind: GiftKind::Exchange,
                ..gift(Some(school))
            },
            today: TODAY,
        })
        .unwrap();
    assert_eq!(library.sources(), [("exchange".to_owned(), 1)]);
    // The staff's search and the export read the source from the Items.
    let made = library.store.items(InstanceId(1)).unwrap();
    let sources: Vec<_> = made.iter().map(|item| item.source).collect();
    assert_eq!(sources, [Some(ItemSource::Exchange)]);
    let instance = library.store.instance(InstanceId(1)).unwrap().unwrap();
    assert_eq!(document_of(&instance, &made).item_sources, ["exchange"]);
    let held = library.store.held_items(InstanceId(1)).unwrap();
    assert_eq!(held.first().unwrap().source, Some(ItemSource::Exchange));
}

#[test]
fn a_period_counts_from_the_last_gift_and_a_merge_keeps_the_gifts() {
    let library = Library::open();
    let PatronOutput::CategoryChanged(Some(category)) =
        library.patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        }))
    else {
        panic!("no category");
    };
    let patron = |cardnumber: &str| {
        let added = library.patrons(PatronCommand::Add(Box::new(PatronFields {
            external_id: None,
            cardnumber: cardnumber.to_owned(),
            surname: "Quintanilha".to_owned(),
            first_name: None,
            preferred_name: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            second_email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: BranchId(1),
            category,
            enrolled: TODAY,
            expires: Some(date(2099, 1, 1)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        })));
        let PatronOutput::Added(patron) = added else {
            panic!("no patron");
        };
        patron
    };
    let cardholder = |cardnumber: &str| {
        let form = DonorForm {
            cardnumber: cardnumber.to_owned(),
            ..DonorForm::default()
        };
        library.donor(form.checked().unwrap())
    };
    let keeper = patron("FIC1");
    patron("FIC2");
    let (kept, gone) = (cardholder("FIC1"), cardholder("FIC2"));
    let entry = library.create(gift(Some(gone)));
    library.patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
        keeper,
        cardnumber: "FIC2".to_owned(),
        today: TODAY,
    }));
    assert_eq!(library.entry(entry).entry.donor, Some(kept));

    let ana = library.donor(person("Ana Fictícia"));
    let retained = |today| {
        let applied = library.patrons(PatronCommand::ApplyRetention {
            today,
            retention: Retention {
                donor_days: Some(365),
                ..Retention::default()
            },
        });
        let PatronOutput::RetentionApplied(applied) = applied else {
            panic!("no retention");
        };
        applied.donors
    };
    // Registered on 2027-03-10; the last gift came on 2027-06-01.
    library
        .change(GiftCommand::Create {
            entry: GiftEntry {
                received_on: date(2027, 6, 1),
                ..gift(Some(ana))
            },
            today: date(2027, 6, 1),
            send: None,
        })
        .unwrap();
    assert_eq!(retained(date(2028, 5, 31)), 0);
    assert_eq!(retained(date(2028, 6, 1)), 1);
}

/// A double click on "Add" of a title (orders.md, item 29; audit of rules, ACQ-6).
#[test]
fn a_title_sent_twice_is_one_title() {
    let library = Library::open();
    let entry = library.create(gift(None));
    let send = |word: &str| {
        library.change(GiftCommand::AddTitle {
            send: Some(SendId::of_terminal(&[word])),
            entry,
            title: GiftTitle {
                title: "Dom Casmurro".to_owned(),
                copies: 1,
                ..GiftTitle::default()
            },
        })
    };
    send("first").unwrap();
    assert_eq!(send("first"), Err(GiftChangeRefusal::AlreadySent));
    send("second").unwrap();
    assert_eq!(library.entry(entry).titles.len(), 2);
}

/// A double click on "Save" of a new entry (orders.md, item 29; audit of the code, B4).
#[test]
fn an_entry_sent_twice_is_one_entry() {
    let library = Library::open();
    let send = |word: &str| {
        library.change(GiftCommand::Create {
            entry: gift(None),
            today: TODAY,
            send: Some(SendId::of_terminal(&[word])),
        })
    };
    let GiftOutput::Saved(id) = send("first").unwrap() else {
        panic!("expected an entry")
    };
    assert_eq!(send("first"), Err(GiftChangeRefusal::AlreadyOpened(id)));
    // Another form with the same content is another box.
    assert_ne!(send("second").unwrap().entry(), id);
    // Deleted since, the first is opened again when it is sent again.
    library
        .change(GiftCommand::Delete {
            id,
            row_version: library.entry(id).row_version,
        })
        .unwrap();
    assert_ne!(send("first").unwrap().entry(), id);
}
