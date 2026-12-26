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
use elzevir_app::holds::{HoldAside, HoldId, HoldLevel, HoldRequest};
use elzevir_app::holds_to_pull::{
    NotOnShelf, NotOnShelfDone, NotOnShelfRefusal, PullFilter, PullListRow, PullOrder, PullPart,
};
use elzevir_app::loans::{CheckoutRequest, LoanDesk};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::pending::CirculationPending;
use elzevir_app::record_use::{RecordUse, RecordUseReader};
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
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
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
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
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
