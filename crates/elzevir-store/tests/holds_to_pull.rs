// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull read from the real store
//! (docs/specs/circulation/holds-to-pull.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, RuleChange,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{ComesFrom, HoldAside, HoldId, HoldLevel, HoldRequest};
use elzevir_app::holds_to_pull::{
    NotFoundList, NotOnShelf, NotOnShelfDone, NotOnShelfRefusal, OlderHolds, PullFilter,
    PullListRow, PullOrder, PullOrderChange, PullPart, Reason, StuckReason,
};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, LoanDesk};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::pending::CirculationPending;
use elzevir_app::record_use::{RecordUse, RecordUseReader};
use elzevir_app::shipments::{
    ShipmentCommand, ShipmentDone, ShipmentId, ShipmentItemState, ShipmentRefusal,
};
use elzevir_app::transfers::{BranchWork, TransferId, TransferRequest};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const AT: &str = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]";

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

struct Library {
    store: ElzevirStore,
    central: BranchId,
    annex: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

/// A title with no Items.
fn record(store: &ElzevirStore, title: &str) -> InstanceId {
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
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
            contributions: Vec::new(),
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
    instance
}

fn library(dir: &tempfile::TempDir) -> Library {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::Branch, "B2", "Anexo"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
    }
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let instance = record(&store, "Dom Casmurro");
    let library = Library {
        central: branch("Central"),
        annex: branch("Anexo"),
        store,
        category,
        instance,
    };
    let values = [
        ("reservesallowed", "5"),
        // Items on the shelf may be held, as at the oracle's MAIN (holds.md, item 4.8).
        ("onshelfholds", "1"),
        ("maxissueqty", "5"),
        ("issuelength", "14"),
    ]
    .iter()
    .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
    .collect();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        })),
    )
    .unwrap();
    library
}

impl Library {
    fn item(&self, barcode: &str, branch: &str, call_number: &str, status: ItemStatus) {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: branch.to_owned(),
                    holding_branch: branch.to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: Some(call_number.to_owned()),
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status,
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
    }

    fn patron(&self, cardnumber: &str, surname: &str) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: surname.to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.central,
                category: self.category,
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
    }

    fn hold(&self, patron: PatronId, barcode: &str, level: HoldLevel) -> HoldId {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level,
                pickup: self.central,
                from: None,
                until: None,
                note: None,
                at: AT.parse().unwrap(),
                send: None,
                by_patron: false,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) => placed.hold,
            other => panic!("{other:?}"),
        }
    }

    fn lend(&self, patron: PatronId, barcode: &str) {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk: self.central,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: AT.parse().unwrap(),
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_))) => {}
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkout(refusal),
            ))) => panic!("{refusal:?}"),
            other => panic!("{other:?}"),
        }
    }

    fn list(&self, first: (i16, i8, i8), branch: Option<BranchId>) -> Vec<PullListRow> {
        self.store
            .holds_to_pull(
                PullFilter {
                    first: date(first.0, first.1, first.2),
                    last: date(2026, 11, 20),
                    branch,
                },
                date(2026, 11, 20),
                PullOrder::Shelf,
                PullPart::Whole,
            )
            .unwrap()
            .rows
    }
}

fn barcodes(row: &PullListRow) -> Vec<(&str, &str)> {
    row.items
        .iter()
        .map(|item| (item.barcode.as_str(), item.branch.as_str()))
        .collect()
}

#[test]
fn the_list_counts_shelf_items_patrons_and_the_first_hold() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1", "869 A1", ItemStatus::default());
    library.item("0002", "B2", "869 A1", ItemStatus::default());
    library.item("0003", "B1", "869 A1", ItemStatus::default());
    let withdrawn = ItemStatus {
        withdrawn: 1,
        ..ItemStatus::default()
    };
    library.item("0004", "B1", "869 A1", withdrawn);
    let silva = library.patron("1", "Silva");
    let souza = library.patron("2", "Souza");
    let lima = library.patron("3", "Lima");
    library.lend(lima, "0003");
    assert!(library.list((2026, 11, 18), None).is_empty());
    let first = library.hold(silva, "0001", HoldLevel::Record);
    library.hold(souza, "0003", HoldLevel::Item);

    let list = library.list((2026, 11, 18), None);
    assert_eq!(list.len(), 1);
    let row = &list[0];
    assert_eq!(row.title, "Dom Casmurro");
    // The Item on loan and the withdrawn one are not on the shelf; the branches sort by name.
    assert_eq!(barcodes(row), vec![("0002", "Anexo"), ("0001", "Central")]);
    assert_eq!((row.patrons, row.to_pull), (2, 2));
    assert_eq!(row.first_hold.patron, silva);
    assert_eq!(row.first_hold.surname, "Silva");
    assert_eq!(row.first_hold.pickup, "Central");
    assert_eq!(row.first_hold.only_item, None);
    assert_eq!(row.first_hold.placed_on, date(2026, 11, 20));

    // One branch counts only its own shelf.
    let central = library.list((2026, 11, 18), Some(library.central));
    assert_eq!(barcodes(&central[0]), vec![("0001", "Central")]);
    assert_eq!(central[0].to_pull, 1);
    let annex = library.list((2026, 11, 18), Some(library.annex));
    assert_eq!(barcodes(&annex[0]), vec![("0002", "Anexo")]);
    // Holds placed before the first day do not count.
    assert!(library.list((2026, 11, 21), None).is_empty());
    // The Circulation hub page counts the rows of the list as it opens: every branch, from
    // two days before through today (interface §22 item 19).
    let work = |day: (i16, i8, i8)| {
        library
            .store
            .circulation_work(
                elzevir_app::staff::StaffId(0),
                &date(day.0, day.1, day.2)
                    .to_zoned(jiff::tz::TimeZone::UTC)
                    .unwrap(),
                None,
            )
            .unwrap()
    };
    assert_eq!(work((2026, 11, 20)).holds_to_pull, 1);
    assert_eq!(work((2026, 11, 22)).holds_to_pull, 1);
    assert_eq!(work((2026, 11, 23)).holds_to_pull, 0);
    assert_eq!(work((2026, 11, 20)).waiting_holds, 0);

    // Set aside, the hold leaves the list and its Item waits for pickup; the other hold
    // asks only for the Item on loan.
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold: first,
            barcode: "0001".to_owned(),
            desk: library.central,
            branch_desk: None,
            at: AT.parse().unwrap(),
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldSetAside(_))) => {}
        other => panic!("{other:?}"),
    }
    assert!(library.list((2026, 11, 18), None).is_empty());
    assert_eq!(work((2026, 11, 20)).holds_to_pull, 0);
    assert_eq!(work((2026, 11, 20)).waiting_holds, 1);
    assert_eq!(library.store.waiting_holds(None).unwrap().len(), 1);
}

/// The Instance block's counts (docs/specs/catalog/listing.md, item 45m).
#[test]
fn a_record_counts_its_loans_and_holds_and_an_idle_one_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let used = |instances: &[InstanceId]| library.store.use_of(instances).unwrap();
    let record = library.instance;
    library.item("0001", "B1", "869 A1", ItemStatus::default());
    library.item("0002", "B2", "869 A1", ItemStatus::default());
    library.item("0003", "B1", "869 A1", ItemStatus::default());
    assert!(used(&[record, InstanceId(999)]).is_empty());
    let silva = library.patron("1", "Silva");
    let souza = library.patron("2", "Souza");
    let lima = library.patron("3", "Lima");
    library.lend(lima, "0002");
    library.lend(lima, "0003");
    let first = library.hold(silva, "0001", HoldLevel::Record);
    library.hold(souza, "0003", HoldLevel::Item);
    let counted = RecordUse { loans: 2, holds: 2 };
    assert_eq!(
        used(&[InstanceId(999), record])
            .into_iter()
            .collect::<Vec<_>>(),
        vec![(record, counted)]
    );
    // A hold waiting at the desk still counts: the record is spoken for.
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetHoldAside(HoldAside {
            hold: first,
            barcode: "0001".to_owned(),
            desk: library.central,
            branch_desk: None,
            at: AT.parse().unwrap(),
        })),
    )
    .unwrap();
    assert_eq!(used(&[record]).get(&record), Some(&counted));
}

#[test]
fn a_hold_for_one_item_on_the_shelf_names_that_item() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1", "869 A1", ItemStatus::default());
    library.item("0002", "B1", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    library.hold(silva, "0002", HoldLevel::Item);
    let list = library.list((2026, 11, 18), None);
    assert_eq!(barcodes(&list[0]), vec![("0002", "Central")]);
    assert_eq!(list[0].first_hold.only_item.as_deref(), Some("0002"));
}

/// The person who pulls the books walks to where the course put them
/// (course-reserves.md, item 23).
#[test]
fn the_list_sends_to_the_shelf_of_the_course_while_it_lasts() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    library.hold(silva, "0001", HoldLevel::Item);
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "INSERT INTO sublocations (id, branch_id, name)
                 SELECT 90, home_branch, 'Reserva' FROM items WHERE barcode = '0001';
             INSERT INTO module_settings (module, is_on, row_version)
                 VALUES ('course_reserves', 1, 1);
             INSERT INTO courses (id, name) VALUES (1, 'Fictional course');
             INSERT INTO course_offerings (id, course_id, first_day, last_day)
                 VALUES (1, 1, '2026-11-01', '2026-11-20');
             INSERT INTO course_item_rules (item_id, offering_id, sublocation_id)
                 SELECT id, 1, 90 FROM items WHERE barcode = '0001';",
        )
        .unwrap();
    let place = || {
        library.list((2026, 11, 18), None)[0].items[0]
            .location
            .clone()
    };
    assert_eq!(place().as_deref(), Some("Reserva"));
    database
        .execute("UPDATE course_offerings SET last_day = '2026-11-19'", [])
        .unwrap();
    assert_eq!(place(), None);
}

#[test]
fn an_item_not_on_the_shelf_ends_only_a_hold_nothing_else_can_fill() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", "B1", "869 A1", ItemStatus::default());
    library.item("0002", "B1", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    let souza = library.patron("2", "Souza");
    library.hold(silva, "0001", HoldLevel::Record);
    let only = library.hold(souza, "0002", HoldLevel::Item);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let choose = |value: &str| {
        db.execute(
            "UPDATE circulation_settings SET can_mark_holds_to_pull_as_lost = ?1",
            [value],
        )
        .unwrap();
    };
    let item = |barcode: &str| -> (ItemId, i64) {
        db.query_row(
            "SELECT id, lost FROM items WHERE barcode = ?1",
            [barcode],
            |row| Ok((ItemId(row.get(0)?), row.get(1)?)),
        )
        .unwrap()
    };
    let say = |barcode: &str, hold: HoldId| match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::NotOnShelf(NotOnShelf {
            item: item(barcode).0,
            hold,
            reason: "Not found".to_owned(),
            at: AT.parse().unwrap(),
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::NotOnShelf(done))) => Ok(done),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::NotOnShelf(refusal),
        ))) => Err(refusal),
        other => panic!("{other:?}"),
    };
    let first = || library.list((2026, 11, 18), None)[0].first_hold.hold;

    // As in a new Koha, the library did not choose it.
    let any = first();
    assert_eq!(say("0001", any), Err(NotOnShelfRefusal::NotAllowed));
    assert_eq!(item("0001").1, 0);

    // A hold for any Item waits for the other one, and the Item gets number 1.
    choose("allow");
    assert_eq!(say("0001", any), Ok(NotOnShelfDone::default()));
    assert_eq!(item("0001").1, 1);
    assert_eq!(first(), any);
    assert_eq!(say("0001", any), Err(NotOnShelfRefusal::Stale));

    // One for this Item alone ends, and nobody is told unless the library chose it.
    let done = say("0002", only).unwrap();
    assert_eq!((done.ended, done.told), (Some((only, souza)), false));
    assert!(library.list((2026, 11, 18), None).is_empty());
    let count = |table: &str| -> i64 {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    };
    assert_eq!((count("holds"), count("notices")), (1, 0));
}

/// The library with a third branch, where one branch pulls for each hold.
struct Network {
    library: Library,
    third: BranchId,
    db: rusqlite::Connection,
    /// The last effect answered.
    through: std::cell::Cell<i64>,
}

impl Network {
    fn open(dir: &tempfile::TempDir) -> Self {
        let library = library(dir);
        let third = NamedCode {
            table: CodeTable::Branch,
            code: "B3".to_owned(),
            name: "Bairro".to_owned(),
        };
        let named = WriteCommand::Catalog(CatalogCommand::NameCodes(vec![third]));
        submit(&library.store, named).unwrap();
        let codes = library.store.codes().unwrap();
        let third = codes.branches.iter().find(|b| b.name == "Bairro").unwrap();
        let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let network = Self {
            third: third.id,
            library,
            db,
            through: 0.into(),
        };
        network.choose("one_branch");
        network
    }

    fn choose(&self, value: &str) {
        self.db
            .execute("UPDATE circulation_settings SET pull_by = ?1", [value])
            .unwrap();
    }

    /// Answers the effects written since the last time, as the server does, and says for how
    /// many titles there was something to write.
    fn answer(&self) -> usize {
        let store = &self.library.store;
        let named = store.titles_named_after(self.through.get()).unwrap();
        self.through.set(named.through);
        let instances = store
            .titles_to_designate(&named.titles, date(2026, 11, 20))
            .unwrap();
        let written = instances.len();
        if written > 0 {
            let command = CirculationCommand::DesignateHolds {
                instances,
                at: AT.parse().unwrap(),
            };
            submit(store, WriteCommand::Circulation(command)).unwrap();
        }
        written
    }

    fn at(&self, branch: BranchId) -> Vec<PullListRow> {
        self.library.list((2026, 11, 18), Some(branch))
    }

    fn set_aside(&self, hold: HoldId, barcode: &str, desk: BranchId) {
        let aside = HoldAside {
            hold,
            barcode: barcode.to_owned(),
            desk,
            branch_desk: None,
            at: AT.parse().unwrap(),
        };
        let command = WriteCommand::Circulation(CirculationCommand::SetHoldAside(aside));
        submit(&self.library.store, command).unwrap();
    }

    fn reasons(&self) -> Vec<String> {
        self.db
            .prepare("SELECT reason FROM hold_designations ORDER BY hold_id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

/// The journey of ADR 0033 up to the shipment: a hold to pick up at Central, with copies at
/// the two other branches, is pulled at one of them only.
#[test]
fn one_branch_pulls_and_the_others_do_not_see_the_hold() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    library.item("0002", "B2", "869 A1", ItemStatus::default());
    library.item("0003", "B3", "869 A1", ItemStatus::default());
    assert_eq!(network.answer(), 0);
    let silva = library.patron("1", "Silva");
    let hold = library.hold(silva, "0003", HoldLevel::Record);

    // Until the server answers, no hold waits unseen.
    assert_eq!(
        (
            network.at(library.annex).len(),
            network.at(network.third).len()
        ),
        (1, 1)
    );
    assert_eq!(network.answer(), 1);
    let annex = network.at(library.annex);
    assert_eq!(barcodes(&annex[0]), [("0002", "Anexo")]);
    assert_eq!(annex[0].to_pull, 1);
    assert_eq!(
        annex[0].pulled_by,
        Some(("Anexo".to_owned(), Reason::Order))
    );
    assert!(network.at(network.third).is_empty());
    assert_eq!(library.list((2026, 11, 18), None), annex);

    // A nearer copy comes: somebody may be at the shelf, and the row stays.
    library.item("0001", "B1", "869 A1", ItemStatus::default());
    assert_eq!(network.answer(), 0);
    assert_eq!(network.at(library.annex), annex);
    // With the choice back, every branch sees it again.
    network.choose("every_branch");
    assert_eq!(network.at(library.central).len(), 1);
    assert_eq!(network.at(network.third)[0].pulled_by, None);
    network.choose("one_branch");

    // The barcode is read at Anexo: the Item travels, and nobody has it to pull.
    network.set_aside(hold, "0002", library.annex);
    network.answer();
    assert!(library.list((2026, 11, 18), None).is_empty());
    assert!(network.reasons().is_empty());
}

/// Whatever takes the copy away, the hold goes on to the next branch, and a hold that is left
/// without one says why.
#[test]
fn the_hold_goes_on_when_the_copy_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    library.item("0002", "B2", "869 A1", ItemStatus::default());
    library.item("0003", "B3", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    let souza = library.patron("2", "Souza");
    library.hold(silva, "0002", HoldLevel::Record);
    library.hold(souza, "0002", HoldLevel::Record);
    network.answer();
    assert_eq!(network.reasons(), ["order", "order"]);
    assert_eq!(network.at(library.annex)[0].first_hold.patron, silva);
    assert_eq!(network.at(network.third)[0].first_hold.patron, souza);

    // The copy of Anexo is lost: the first of the queue keeps a copy, the second waits.
    let lose = |barcode: &str| {
        let lost = "UPDATE items SET lost = 1 WHERE barcode = ?1";
        network.db.execute(lost, [barcode]).unwrap();
        // The next command carries the note of the change.
        library.item(
            &format!("x{barcode}"),
            "B1",
            "0",
            ItemStatus {
                withdrawn: 1,
                ..ItemStatus::default()
            },
        );
    };
    lose("0002");
    assert_eq!(network.answer(), 1);
    assert!(network.at(library.annex).is_empty());
    assert_eq!(network.at(network.third)[0].first_hold.patron, silva);
    assert_eq!(network.reasons(), ["order", "taken"]);
    lose("0003");
    assert_eq!(network.answer(), 1);
    assert_eq!(network.reasons(), ["no_copy", "no_copy"]);
    assert!(library.list((2026, 11, 18), None).is_empty());
}

/// Where every branch pulls, a command writes no effect and nothing is designated.
/// holds-to-pull.md, items 8c and 19a: the audit's probe of finding RES-5 with its assertions
/// inverted. The hold is of the 20th and the list is opened on the 25th.
#[test]
fn a_hold_of_more_than_two_days_ago_is_seen() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    library.item("0001", "B1", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    library.hold(silva, "0001", HoldLevel::Record);
    network.answer();
    let now = "2026-11-25T10:00:00-03:00[America/Sao_Paulo]"
        .parse::<jiff::Zoned>()
        .unwrap();
    let opened = || {
        let since = library.store.pull_opens_since().unwrap();
        let page = library
            .store
            .holds_to_pull(
                PullFilter::opening(now.date(), now.date(), since),
                now.date(),
                PullOrder::Shelf,
                PullPart::Page(1),
            )
            .unwrap();
        let counted = library
            .store
            .circulation_work(elzevir_app::staff::StaffId(1), &now, None)
            .unwrap()
            .holds_to_pull;
        assert_eq!(u64::try_from(page.titles).unwrap(), counted);
        (page.titles, page.older)
    };
    // One branch pulls: the hold is on that branch's list alone, which opens with all of them.
    assert_eq!(opened(), (1, None));

    // Every branch pulls: Koha's list, which says what it leaves out.
    network.choose("every_branch");
    assert_eq!(
        opened(),
        (
            0,
            Some(OlderHolds {
                since: date(2026, 11, 20),
                titles: 1
            })
        )
    );
}

#[test]
fn nothing_is_designated_where_every_branch_pulls() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    network.choose("every_branch");
    let library = &network.library;
    library.item("0002", "B2", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    library.hold(silva, "0002", HoldLevel::Record);
    assert_eq!(library.store.titles_named_after(0).unwrap().titles, []);
    assert!(!library.store.one_branch_pulls().unwrap());
    let command = CirculationCommand::DesignateHolds {
        instances: library.store.titles_with_holds().unwrap(),
        at: AT.parse().unwrap(),
    };
    submit(&library.store, WriteCommand::Circulation(command)).unwrap();
    assert!(network.reasons().is_empty());
}

/// The network's order says which of the other branches is asked, a branch closed today is
/// left out when the library chose so, and the order is refused whole when one is unknown.
#[test]
fn the_network_orders_the_branches_and_may_leave_out_the_closed_ones() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    let (central, annex, third) = (library.central, library.annex, network.third);
    let order = |order: Vec<BranchId>| {
        let change = CirculationCommand::SetPullOrder(PullOrderChange { order });
        submit(&library.store, WriteCommand::Circulation(change))
    };
    assert_eq!(library.store.pull_order().unwrap(), [central, annex, third]);
    // One left without a place goes to the end.
    order(vec![third, annex]).unwrap();
    assert_eq!(library.store.pull_order().unwrap(), [third, annex, central]);
    for wrong in [vec![annex, annex], vec![annex, BranchId(999)]] {
        let refused = order(wrong).unwrap_err();
        assert!(
            refused.to_string().contains("order names a branch"),
            "{refused}"
        );
    }
    assert_eq!(library.store.pull_order().unwrap(), [third, annex, central]);

    library.item("0002", "B2", "869 A1", ItemStatus::default());
    library.item("0003", "B3", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    library.hold(silva, "0002", HoldLevel::Record);
    network.answer();
    assert_eq!(barcodes(&network.at(third)[0]), [("0003", "Bairro")]);

    // Bairro and then Anexo close on the day: the hold goes on, and then waits.
    let close = |branch: BranchId| {
        let closed = "INSERT INTO calendar_dates VALUES (?1, '2026-11-20', 0, 'Obra', NULL)";
        network.db.execute(closed, [branch.0]).unwrap();
        // The whole reading of the hour.
        let store = &library.store;
        let titles = store.titles_with_holds().unwrap();
        store
            .titles_to_designate(&titles, date(2026, 11, 20))
            .unwrap()
    };
    let answer = |instances| {
        let at = AT.parse().unwrap();
        let command = CirculationCommand::DesignateHolds { instances, at };
        submit(&library.store, WriteCommand::Circulation(command)).unwrap();
    };
    // Koha's default: a closed branch goes on being asked.
    assert_eq!(close(third), []);
    let skip = "UPDATE circulation_settings SET pull_skips_closed = 1";
    network.db.execute(skip, []).unwrap();
    let titles = library.store.titles_with_holds().unwrap();
    answer(titles);
    assert!(network.at(third).is_empty());
    assert_eq!(network.at(annex).len(), 1);
    answer(close(annex));
    assert_eq!(network.reasons(), ["closed"]);
    // The next day the hold has a branch again.
    let titles = library.store.titles_with_holds().unwrap();
    let next = library
        .store
        .titles_to_designate(&titles, date(2026, 11, 21));
    assert_eq!(next.unwrap(), titles);
}

/// Shuffled, the work of many titles is spread among the branches, and asking again moves
/// nothing.
#[test]
fn a_shuffled_order_spreads_the_titles() {
    let dir = tempfile::tempdir().unwrap();
    let mut network = Network::open(&dir);
    let shuffle = "UPDATE circulation_settings SET pull_shuffled = 1";
    network.db.execute(shuffle, []).unwrap();
    let silva = network.library.patron("1", "Silva");
    for n in 0..5 {
        network.library.instance = record(&network.library.store, &format!("Volume {n}"));
        let library = &network.library;
        let (annex, third) = (format!("a{n}"), format!("b{n}"));
        library.item(&annex, "B2", &format!("869 A{n}"), ItemStatus::default());
        library.item(&third, "B3", &format!("869 A{n}"), ItemStatus::default());
        library.hold(silva, &annex, HoldLevel::Record);
    }
    network.answer();
    let library = &network.library;
    let (annex, third) = (network.at(library.annex), network.at(network.third));
    assert!(!annex.is_empty() && !third.is_empty());
    let titles = library.store.titles_with_holds().unwrap();
    let today = date(2026, 11, 20);
    assert_eq!(
        library.store.titles_to_designate(&titles, today).unwrap(),
        []
    );
}

/// The rest of the journey of ADR 0033: the copy is not on the shelf of Anexo, the hold goes
/// on to Bairro, and when it is not there either, nobody can send it, until a barcode is read.
#[test]
fn an_item_not_found_passes_the_hold_on() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    library.item("0002", "B2", "869 A1", ItemStatus::default());
    library.item("0003", "B3", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    let hold = library.hold(silva, "0002", HoldLevel::Record);
    network.answer();
    let row = network.at(library.annex).remove(0);
    let missing = |item: ItemId| {
        let asked = NotOnShelf {
            item,
            hold,
            reason: String::new(),
            at: AT.parse().unwrap(),
        };
        let asked = CirculationCommand::NotOnShelf(asked);
        submit(&library.store, WriteCommand::Circulation(asked))
    };
    let done = missing(row.items[0].item).unwrap();
    let WriteOutput::Circulation(CirculationOutput::NotOnShelf(done)) = done else {
        panic!("{done:?}");
    };
    assert!(done.passed_on && done.ended.is_none());
    // Said twice, by two people with the same list on paper.
    assert!(missing(row.items[0].item).is_err());
    // It leaves the list at once, and its status stays.
    assert!(network.at(library.annex).is_empty());
    network.answer();
    let next = network.at(network.third).remove(0);
    assert_eq!(barcodes(&next), [("0003", "Bairro")]);
    let lost = "SELECT sum(lost) FROM items";
    let lost: i64 = network.db.query_row(lost, [], |row| row.get(0)).unwrap();
    assert_eq!(lost, 0);

    let listed = |branch| library.store.items_not_found(branch).unwrap();
    assert_eq!(listed(None).holds, []);
    missing(next.items[0].item).unwrap();
    network.answer();
    let all = listed(None);
    let codes: Vec<_> = all.items.iter().map(|item| item.barcode.as_str()).collect();
    assert_eq!(codes, ["0002", "0003"]);
    assert_eq!(all.holds[0].hold, hold);
    assert_eq!(all.holds[0].reason, StuckReason::NotFound(2));
    assert_eq!(listed(Some(network.third)).items.len(), 1);
    assert_eq!(listed(Some(network.third)).holds, []);
    assert_eq!(listed(Some(library.central)).holds.len(), 1);

    // The barcode is read at a return, at Anexo: the hold has its copy.
    let read = CirculationCommand::Checkin(CheckinRequest {
        barcode: "0002".to_owned(),
        desk: library.annex,
        at: AT.parse().unwrap(),
        returned: None,
        at_desk: true,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    });
    submit(&library.store, WriteCommand::Circulation(read)).unwrap();
    assert_eq!(listed(None).items.len(), 1);
    network.answer();
    assert_eq!(listed(None).holds, []);
    // The other is said to be there after all, once.
    let back = || {
        let back = CirculationCommand::ItemFoundAgain(next.items[0].item);
        submit(&library.store, WriteCommand::Circulation(back))
    };
    back().unwrap();
    assert!(back().is_err());
    assert_eq!(listed(None), NotFoundList::default());
}

/// A mark goes away with whatever shows where the Item is, or that it is gone.
#[test]
fn a_mark_ends_with_a_loan_an_inventory_or_a_loss() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    for barcode in ["0002", "0003", "0004", "0005"] {
        network
            .library
            .item(barcode, "B2", "869 A1", ItemStatus::default());
    }
    let mark = "INSERT INTO items_not_found (item_id, noted_at) SELECT id, '' FROM items";
    network.db.execute(mark, []).unwrap();
    for change in [
        "UPDATE items SET last_seen = '2026-11-20' WHERE barcode = '0002'",
        "UPDATE items SET lost = 1 WHERE barcode = '0003'",
        "UPDATE items SET withdrawn = 1 WHERE barcode = '0004'",
        // Another change of the Item says nothing of where it is.
        "UPDATE items SET lost = 0, copy_number = '2' WHERE barcode = '0005'",
    ] {
        assert_eq!(network.db.execute(change, []).unwrap(), 1);
    }
    let left = network.library.store.items_not_found(None).unwrap().items;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].barcode, "0005");
}

/// A hold whose copies are on loan waits as any other; one with none left, or whose only copy
/// the rules refuse, is listed with why.
#[test]
fn only_a_hold_with_nothing_to_wait_for_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    library.item("0002", "B2", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    let souza = library.patron("2", "Souza");
    library.lend(souza, "0002");
    library.hold(silva, "0002", HoldLevel::Record);
    network.answer();
    assert_eq!(network.reasons(), ["no_copy"]);
    let holds = || library.store.items_not_found(None).unwrap().holds;
    assert_eq!(holds(), []);
    let back = "DELETE FROM loans; UPDATE items SET holding_branch = home_branch;";
    network.db.execute_batch(back).unwrap();
    let limit = "INSERT INTO transfer_limits (policy_id, from_branch, to_branch)
                 SELECT policy_id, holding_branch, ?1 FROM items";
    network.db.execute(limit, [library.central.0]).unwrap();
    assert_eq!(holds()[0].reason, StuckReason::Refused);
    let lost = "UPDATE items SET lost = 1";
    network.db.execute(lost, []).unwrap();
    assert_eq!(holds()[0].reason, StuckReason::NoneLeft);
}

/// How many entries about shipments the History of the Item with `barcode` holds.
fn shipments_in_history(db: &rusqlite::Connection, barcode: &str) -> i64 {
    db.query_row(
        "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
         JOIN items i ON i.id = e.entity_id
         WHERE e.entity_kind = ?2 AND l.kind = 'circ.shipment' AND i.barcode = ?1",
        rusqlite::params![
            barcode,
            elzevir_app::audit_entities::AuditEntity::Item.number()
        ],
        |row| row.get(0),
    )
    .unwrap()
}

/// What two branches do with a bag: send, form, read and finish.
struct Bag<'a> {
    library: &'a Library,
    from: BranchId,
    to: BranchId,
}

impl Bag<'_> {
    /// What waits at a branch: to be pulled, sent on no shipment, and on its way there.
    fn waits(&self, branch: &str) -> (u32, u32, usize) {
        let work: Vec<BranchWork> = self.library.store.network_work().unwrap();
        let one = work.into_iter().find(|one| one.name == branch).unwrap();
        (one.to_pull, one.unlisted, one.coming.len())
    }

    /// Where the Item of the patron's hold comes from.
    fn comes_from(&self, patron: PatronId) -> Option<ComesFrom> {
        let holds = self
            .library
            .store
            .holds(patron, date(2026, 11, 20))
            .unwrap();
        holds.into_iter().next().unwrap().comes_from
    }

    fn act(&self, command: ShipmentCommand) -> Result<ShipmentDone, ShipmentRefusal> {
        let command = WriteCommand::Circulation(CirculationCommand::Shipment(command));
        match submit(&self.library.store, command) {
            Ok(WriteOutput::Circulation(CirculationOutput::Shipment { done, .. })) => Ok(done),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Shipment(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn form(&self, transfers: &[TransferId]) -> Result<ShipmentDone, ShipmentRefusal> {
        self.act(ShipmentCommand::Form {
            from: self.from,
            to: self.to,
            transfers: transfers.to_vec(),
            at: AT.parse().unwrap(),
        })
    }

    fn close(&self, shipment: ShipmentId) -> Result<ShipmentDone, ShipmentRefusal> {
        let at = "2026-11-21T10:00:00-03:00[America/Sao_Paulo]";
        self.act(ShipmentCommand::Close {
            shipment,
            at: at.parse().unwrap(),
        })
    }

    fn send(&self, barcode: &str) {
        let sent = CirculationCommand::Transfer(TransferRequest {
            barcode: barcode.to_owned(),
            from: self.from,
            to: self.to,
            ignore_hold: true,
            at: AT.parse().unwrap(),
        });
        submit(&self.library.store, WriteCommand::Circulation(sent)).unwrap();
    }

    fn read(&self, barcode: &str) {
        let read = CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk: self.to,
            at: "2026-11-20T15:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            returned: None,
            at_desk: true,
            parts_checked: false,
            fill_hold: true,
            branch_desk: None,
        });
        submit(&self.library.store, WriteCommand::Circulation(read)).unwrap();
    }
}

/// The journey of a hold in a network, whole: asked for Central, pulled at Anexo alone, sent
/// in a shipment with another Item, read on arrival, and lent.
#[test]
fn a_hold_travels_in_a_shipment() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    let (central, annex) = (library.central, library.annex);
    for barcode in ["0002", "0004", "0005"] {
        library.item(barcode, "B2", "869 A1", ItemStatus::default());
    }
    library.item("0003", "B3", "869 A1", ItemStatus::default());
    let silva = library.patron("1", "Silva");
    let hold = library.hold(silva, "0002", HoldLevel::Record);
    network.answer();
    assert_eq!(network.at(annex).len(), 1);
    assert!(network.at(network.third).is_empty());

    let bag = Bag {
        library,
        from: annex,
        to: central,
    };
    let asked = ComesFrom::Asked("Anexo".to_owned());
    assert_eq!(bag.comes_from(silva), Some(asked));
    assert_eq!(bag.waits("Anexo"), (1, 0, 0));
    network.set_aside(hold, "0002", annex);
    bag.send("0004");

    let page = |branch| library.store.shipments(branch).unwrap();
    let to_ship: Vec<_> = page(annex).to_ship.iter().map(|one| one.transfer).collect();
    assert_eq!(to_ship.len(), 2);
    assert!(page(central).to_ship.is_empty());
    assert_eq!(bag.form(&[]), Err(ShipmentRefusal::Size));
    let Ok(ShipmentDone::Formed(first)) = bag.form(&to_ship) else {
        panic!("not formed");
    };
    // The other desk had the same page open: nothing goes twice, nor half of it.
    assert_eq!(bag.form(&to_ship[..1]), Err(ShipmentRefusal::Changed));
    assert_eq!(
        bag.act(ShipmentCommand::Undo(first)),
        Ok(ShipmentDone::Undone)
    );
    assert_eq!(bag.close(first), Err(ShipmentRefusal::NotOpen));
    let Ok(ShipmentDone::Formed(shipment)) = bag.form(&to_ship) else {
        panic!("not formed again");
    };
    assert!(page(annex).to_ship.is_empty());
    assert_eq!(bag.waits("Anexo"), (0, 0, 0));
    assert_eq!(bag.waits("Central"), (0, 0, 2));
    let left = AT.parse::<jiff::Zoned>().unwrap().date();
    assert_eq!(
        bag.comes_from(silva),
        Some(ComesFrom::Left("Anexo".to_owned(), left))
    );
    assert_eq!(page(annex).leaving[0].id, shipment);
    assert_eq!(page(central).coming[0].items, 2);

    // Sent after it and in the same bag, on no list.
    bag.send("0005");
    assert_eq!(bag.waits("Anexo"), (0, 1, 0));
    bag.read("0002");
    bag.read("0005");
    // The desk confirms that it stays for the patron, as with any hold found.
    network.set_aside(hold, "0002", central);
    let state = "SELECT found FROM holds";
    let state: String = network.db.query_row(state, [], |row| row.get(0)).unwrap();
    assert_eq!(state, "W");
    assert_eq!(
        bag.act(ShipmentCommand::Undo(shipment)),
        Err(ShipmentRefusal::Received)
    );
    let whole = || library.store.shipment(shipment).unwrap().unwrap();
    let states = || -> Vec<_> {
        let mut states: Vec<_> = whole()
            .lines
            .into_iter()
            .map(|line| (line.item.barcode.unwrap(), line.state))
            .collect();
        states.sort_by(|a, b| a.0.cmp(&b.0));
        states
    };
    let (arrived, on_the_way) = (ShipmentItemState::Arrived, ShipmentItemState::OnTheWay);
    let of = |second| vec![("0002".to_owned(), arrived), ("0004".to_owned(), second)];
    assert_eq!(states(), of(on_the_way));
    let unlisted = whole().unlisted;
    assert_eq!(unlisted.len(), 1);
    assert_eq!(unlisted[0].barcode.as_deref(), Some("0005"));

    // The bag is empty and 0004 was not in it.
    assert_eq!(bag.close(shipment), Ok(ShipmentDone::Closed { missing: 1 }));
    assert_eq!(bag.close(shipment), Err(ShipmentRefusal::NotOpen));
    // Formed, undone and formed again; and only what was missing was closed.
    assert_eq!(shipments_in_history(&network.db, "0002"), 3);
    assert_eq!(shipments_in_history(&network.db, "0004"), 4);
    assert_eq!(page(central).finished[0].on_the_way, 1);
    assert!(page(central).coming.is_empty());
    // It was at Anexo all along, and is sent again: the old list says so.
    bag.send("0004");
    assert_eq!(states(), of(ShipmentItemState::Left));
    assert_eq!(page(annex).to_ship.len(), 1);
    library.lend(silva, "0002");
    // Deleted from the catalog, it stays on the list that left with it.
    bag.read("0004");
    let id = "SELECT id FROM items WHERE barcode = '0004'";
    let id = network.db.query_row(id, [], |row| row.get(0)).unwrap();
    let deletion = ItemDeletion::new(vec![ItemId(id)]).unwrap();
    let deletion = WriteCommand::Catalog(CatalogCommand::DeleteItems(deletion));
    submit(&library.store, deletion).unwrap();
    assert_eq!(states(), of(ShipmentItemState::Left));
}

/// The measure ADR 0033 asks for: choosing the branches again for a title with 200 holds
/// and 100 Items. Run with `cargo test --release -p elzevir-store --test holds_to_pull
/// measure -- --ignored --nocapture`; the numbers are in
/// `docs/performance/r-04-designation.md`.
#[test]
#[ignore = "a measure, run by hand"]
fn measure_a_title_with_200_holds_and_100_items() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::open(&dir);
    let library = &network.library;
    for item in 0..100 {
        let branch = ["B1", "B2", "B3"][item % 3];
        library.item(
            &format!("9{item:04}"),
            branch,
            "869 A1",
            ItemStatus::default(),
        );
    }
    for patron in 0..200 {
        let patron = library.patron(&format!("9{patron:04}"), &format!("Leitor {patron}"));
        library.hold(patron, "90000", HoldLevel::Record);
    }
    network.answer();
    let chosen = [library.central, library.annex, network.third].map(|b| network.at(b).len());
    println!("holds at each branch: {chosen:?}");
    let (mut read, mut written) = (Vec::new(), Vec::new());
    for _ in 0..50 {
        let title = [library.instance];
        let start = std::time::Instant::now();
        let today = date(2026, 11, 20);
        assert!(
            library
                .store
                .titles_to_designate(&title, today)
                .unwrap()
                .is_empty()
        );
        read.push(start.elapsed());
        network
            .db
            .execute("DELETE FROM hold_designations", [])
            .unwrap();
        let command = CirculationCommand::DesignateHolds {
            instances: title.to_vec(),
            at: AT.parse().unwrap(),
        };
        let start = std::time::Instant::now();
        submit(&library.store, WriteCommand::Circulation(command)).unwrap();
        written.push(start.elapsed());
    }
    for (name, mut times) in [
        ("nothing changed", read),
        ("every hold chosen again", written),
    ] {
        times.sort_unstable();
        println!(
            "{name}: median {:?}, 95th percentile {:?}",
            times[25], times[47]
        );
    }
}
