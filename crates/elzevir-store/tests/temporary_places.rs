// SPDX-License-Identifier: GPL-3.0-or-later
//! Items taken to another place for some days, through the real store
//! (docs/specs/catalog/temporary-places.md), with the steps recorded on Koha.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::batch::{ItemSet, ItemsChange};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader as _, CatalogRefusal, ItemView,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::inventory::{InventoryArea, InventoryFilters, InventoryScan};
use elzevir_app::item_list::ListRefusal;
use elzevir_app::items::{ItemGridSource as _, RowProblem};
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_app::temporary_places::{
    PlacesAsked, PlacesPage, PlacesWanted, TakenItems, TemporaryPlaceCommand,
    TemporaryPlaceRefusal, TemporaryPlaceResult,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, SublocationId};
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_marc::Limits;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::Date;
use jiff::{ToSpan as _, Zoned};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");
const ORACLE: &str = include_str!("data/koha-temporary-place-oracle.tsv");

/// Two Items of one record on the shelf `own`, with an exhibition, a cart and another branch.
struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    instance: InstanceId,
    items: [ItemId; 2],
    home: BranchId,
    elsewhere: BranchId,
    own: SublocationId,
    shown: SublocationId,
    cart: SublocationId,
    far: SublocationId,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let sent = |command| store.submit(command).unwrap().wait().unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let named = (codes
        .branches
        .into_iter()
        .map(|code| (CodeTable::Branch, code)))
    .chain((codes.item_types.into_iter()).map(|code| (CodeTable::ItemType, code)))
    .map(|(table, code)| NamedCode {
        table,
        name: code.clone(),
        code,
    })
    .collect();
    sent(WriteCommand::Catalog(CatalogCommand::NameCodes(named)));
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    let WriteOutput::Catalog(CatalogOutput::Branch(elsewhere)) =
        sent(WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Leste".to_owned(),
        }))
    else {
        panic!("expected a branch")
    };
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (instance, first, second, home) = database
        .query_row(
            "SELECT instance_id, min(id), max(id), min(home_branch) FROM items
             GROUP BY instance_id HAVING count(*) = 2 AND count(DISTINCT home_branch) = 1
             ORDER BY instance_id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    let home = BranchId(home);
    let place = |branch: BranchId, name: &str| {
        database
            .execute(
                "INSERT INTO sublocations (branch_id, name) VALUES (?1, ?2)",
                rusqlite::params![branch.0, name],
            )
            .unwrap();
        SublocationId(database.last_insert_rowid())
    };
    let library = Library {
        own: place(home, "Estante"),
        shown: place(home, "Exposição"),
        cart: place(home, "Carrinho"),
        far: place(elsewhere, "Exposição"),
        instance: InstanceId(instance),
        items: [ItemId(first), ItemId(second)],
        home,
        elsewhere,
        dir,
        store,
    };
    for item in library.items {
        library.puts(item, library.own);
    }
    library
}

/// Today where the library is.
fn today() -> Date {
    Zoned::now()
        .with_time_zone(StoreConfig::default().time_zone)
        .date()
}

fn after(days: i64) -> Date {
    today().checked_add(days.days()).unwrap()
}

impl Library {
    fn sql(&self, sql: &str, values: impl rusqlite::Params) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute(sql, values)
            .unwrap();
    }

    /// The own place of an Item, as the grid writes it.
    fn puts(&self, item: ItemId, place: SublocationId) {
        self.sql(
            "UPDATE items SET sublocation_id = ?2 WHERE id = ?1",
            [item.0, place.0],
        );
    }

    /// Every temporary place moved `days` days to the past.
    fn days_pass(&self, days: i64) {
        self.sql(
            "UPDATE item_temporary_places SET first_day = date(first_day, ?1),
                    last_day = date(last_day, ?1)",
            [format!("-{days} days")],
        );
    }

    fn send(&self, command: CatalogCommand) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
        let sent = self.store.submit(WriteCommand::Catalog(command)).unwrap();
        sent.wait().map(|output| {
            let WriteOutput::Catalog(output) = output else {
                panic!("unexpected output {output:?}");
            };
            output
        })
    }

    fn changed(&self, command: TemporaryPlaceCommand) -> Vec<TemporaryPlaceResult> {
        match self.send(CatalogCommand::TemporaryPlace(Box::new(command))) {
            Ok(CatalogOutput::TemporaryPlaces(outcomes)) => {
                outcomes.into_iter().map(|one| one.result).collect()
            }
            other => panic!("{other:?}"),
        }
    }

    fn taken(&self, first: i64, last: Option<i64>) -> TakenItems {
        TakenItems {
            items: self.items.to_vec(),
            location: self.shown,
            reason: " Mostra de outubro ".to_owned(),
            first: after(first),
            last: last.map(after),
        }
    }

    fn take(&self, first: i64, last: Option<i64>) -> Vec<TemporaryPlaceResult> {
        self.changed(TemporaryPlaceCommand::Take(self.taken(first, last)))
    }

    fn view(&self, item: ItemId) -> ItemView {
        let items = self.store.items(self.instance).unwrap();
        items.into_iter().find(|one| one.id == item).unwrap()
    }

    fn stands(&self, item: ItemId, day: Date) -> Option<SublocationId> {
        let mut view = self.view(item);
        view.stand_on(day);
        view.location
    }

    fn page(&self, asked: PlacesAsked, of: Option<(SublocationId, String)>) -> PlacesPage {
        let wanted = PlacesWanted {
            asked,
            today: today(),
            branch: Some(self.home),
            of,
        };
        self.store.temporary_places(&wanted, 0).unwrap()
    }

    /// Whether an inventory of `place` expects the first Item there.
    fn expected(&self, place: SublocationId) -> bool {
        let scan = InventoryScan {
            barcodes: Vec::new(),
            seen_on: today(),
            at: Zoned::now(),
            desk: None,
            area: InventoryArea {
                branch: Some(self.home),
                sublocation: Some(place),
                ..InventoryArea::default()
            },
            filters: InventoryFilters::default(),
            scheme: ShelfScheme::Dewey,
            compare: true,
            out_of_order: false,
        };
        let CatalogOutput::Inventory(report) = self
            .send(CatalogCommand::Inventory(Box::new(scan)))
            .unwrap()
        else {
            panic!("not an inventory");
        };
        (report.lines.iter()).any(|line| line.item == Some(self.items[0]))
    }

    /// A line of the recording: the place of today, the own one, and the two inventories.
    fn told(&self) -> String {
        let name = |place: Option<SublocationId>| match place {
            Some(place) if place == self.own => "ESTANTE",
            Some(place) if place == self.shown => "EXPOSICAO",
            Some(place) if place == self.cart => "CART",
            _ => "-",
        };
        let yes = |is: bool| if is { "yes" } else { "no" };
        format!(
            "{}\t{}\t{}\t{}",
            name(self.stands(self.items[0], today())),
            name(self.view(self.items[0]).location),
            yes(self.expected(self.own)),
            yes(self.expected(self.shown)),
        )
    }
}

/// What Koha said at a step.
fn koha(step: &str) -> String {
    let line = ORACLE.lines().find_map(|line| line.strip_prefix(step));
    line.and_then(|line| line.strip_prefix('\t'))
        .unwrap()
        .to_owned()
}

const DONE: [TemporaryPlaceResult; 2] = [TemporaryPlaceResult::Taken, TemporaryPlaceResult::Taken];

#[test]
fn the_places_and_the_inventories_are_those_koha_keeps_with_two_columns() {
    let library = library();
    assert_eq!(library.told(), koha("made at ESTANTE"));
    // Koha needs two edits to have the two apart; here one command does it.
    assert_eq!(library.take(0, None), DONE);
    assert_eq!(
        library.told(),
        koha("the permanent one is corrected in a second edit")
    );
    // The cart comes first, and the Item leaves it for the place it is taken to.
    let [item, _] = library.items;
    library.puts(item, library.cart);
    library.sql(
        "INSERT INTO items_in_passing (item_id, own_sublocation, at_sublocation)
         VALUES (?1, ?2, ?3)",
        [item.0, library.own.0, library.cart.0],
    );
    assert_eq!(library.stands(item, today()), Some(library.cart));
    assert!(!library.expected(library.own) && !library.expected(library.shown));
    library.sql("DELETE FROM items_in_passing", []);
    library.puts(item, library.own);
    assert_eq!(library.told(), koha("checked in with no rule"));
    // At the end it is where a rule of check-in of Koha would put it.
    library.days_pass(3);
    let numbers = numbers(&library);
    library.changed(TemporaryPlaceCommand::End { places: numbers });
    assert_eq!(
        library.told(),
        koha("checked in with the rule _ALL_: _PERM_")
    );
}

/// The numbers of every place of the home branch that did not end.
fn numbers(library: &Library) -> Vec<i64> {
    let wanted = PlacesWanted {
        asked: PlacesAsked::Away,
        today: today(),
        branch: Some(library.home),
        of: None,
    };
    library.store.temporary_place_numbers(&wanted).unwrap()
}

#[test]
fn the_days_decide_and_the_item_keeps_its_own_place() {
    let library = library();
    let [item, other] = library.items;
    assert_eq!(library.take(1, Some(3)), DONE);
    for (day, place) in [
        (0, library.own),
        (1, library.shown),
        (3, library.shown),
        (4, library.own),
    ] {
        assert_eq!(library.stands(item, after(day)), Some(place), "day {day}");
    }
    // An edit changes the own place, and shows when the other one ends.
    library.puts(item, library.cart);
    assert_eq!(library.stands(item, after(2)), Some(library.shown));
    assert_eq!(library.stands(item, after(4)), Some(library.cart));
    library.puts(item, library.own);

    // Another on the same days is refused with the one in the way; a later one is not.
    let in_the_way = TemporaryPlaceResult::InTheWay {
        location: "Exposição".to_owned(),
        first: after(1),
        last: Some(after(3)),
    };
    assert_eq!(
        library.take(3, None),
        [in_the_way.clone(), in_the_way.clone()]
    );
    assert_eq!(library.take(4, Some(5)), DONE);
    // Nor can the first be stretched over the second.
    let first = library.view(item).taken[0].id.0;
    let longer = |last| TemporaryPlaceCommand::SetLastDay {
        places: vec![first],
        last: Some(after(last)),
    };
    assert!(matches!(
        library.changed(longer(4))[..],
        [TemporaryPlaceResult::InTheWay { .. }]
    ));
    assert_eq!(library.changed(longer(2)), [TemporaryPlaceResult::Changed]);
    assert_eq!(library.view(item).taken[0].days.last(), Some(after(2)));
    assert_eq!(library.view(other).taken.len(), 2);
}

#[test]
fn each_item_answers_for_itself() {
    let library = library();
    let [item, other] = library.items;
    library.puts(item, library.shown);
    library.sql("UPDATE items SET lost = 1 WHERE id = ?1", [other.0]);
    let mut asked = library.taken(0, None);
    asked.items = vec![item, other, ItemId(999_999)];
    assert_eq!(
        library.changed(TemporaryPlaceCommand::Take(asked.clone())),
        [
            TemporaryPlaceResult::SamePlace,
            TemporaryPlaceResult::OutOfUse,
            TemporaryPlaceResult::Gone
        ]
    );
    asked.items = vec![item];
    asked.location = library.far;
    assert_eq!(
        library.changed(TemporaryPlaceCommand::Take(asked.clone())),
        [TemporaryPlaceResult::OfAnotherBranch]
    );
    let refused = |asked: TakenItems| {
        let command = TemporaryPlaceCommand::Take(asked);
        match library.send(CatalogCommand::TemporaryPlace(Box::new(command))) {
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(
                CatalogRefusal::TemporaryPlace(why),
            ))) => why,
            answer => panic!("{answer:?}"),
        }
    };
    let unknown = TakenItems {
        location: SublocationId(999_999),
        ..asked.clone()
    };
    assert_eq!(refused(unknown), TemporaryPlaceRefusal::UnknownLocation);
    let past = TakenItems {
        first: after(-1),
        ..asked.clone()
    };
    assert_eq!(refused(past), TemporaryPlaceRefusal::Days);
    let none = TakenItems {
        items: Vec::new(),
        ..asked
    };
    assert_eq!(
        refused(none),
        TemporaryPlaceRefusal::List(ListRefusal::Empty)
    );
}

#[test]
fn what_ended_is_to_put_back_until_somebody_says_it_is() {
    let library = library();
    let [item, other] = library.items;
    library.take(0, Some(1));
    let away = library.page(PlacesAsked::Away, None);
    assert_eq!((away.total, away.groups.len()), (2, 1));
    assert_eq!(away.groups[0].reason, "Mostra de outubro");
    assert_eq!(away.items[0].goes.as_deref(), Some("Estante"));
    let of = |reason: &str| Some((library.shown, reason.to_owned()));
    assert_eq!(library.page(PlacesAsked::Away, of("Outra")).total, 0);
    assert_eq!(
        library
            .page(PlacesAsked::Away, of("Mostra de outubro"))
            .total,
        2
    );
    assert_eq!(library.page(PlacesAsked::ToPutBack, None).total, 0);

    library.days_pass(3);
    assert_eq!(library.page(PlacesAsked::Away, None).total, 0);
    assert_eq!(library.page(PlacesAsked::ToPutBack, None).total, 2);
    // The branch of an Item that is still out of its place does not change.
    let moved = CatalogCommand::ChangeItems(Box::new(ItemsChange {
        instances: vec![library.instance],
        set: vec![
            ItemSet::HomeBranch(library.elsewhere),
            ItemSet::Location(None),
        ],
    }));
    let Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::BatchItems(items)))) =
        library.send(moved)
    else {
        panic!("the batch moved it")
    };
    assert!((items.iter()).any(|one| one.problem == RowProblem::TakenSomewhere));
    assert_eq!(library.view(item).home_branch, library.home);

    let back = |item| library.changed(TemporaryPlaceCommand::PutBack(item));
    assert_eq!(back(item), [TemporaryPlaceResult::PutBack]);
    assert_eq!(back(item), [TemporaryPlaceResult::SamePlace]);
    let left = library.page(PlacesAsked::ToPutBack, None);
    assert_eq!((left.total, left.items[0].item), (1, other));
    // One lost is not waited for.
    library.sql("UPDATE items SET lost = 1 WHERE id = ?1", [other.0]);
    assert_eq!(library.page(PlacesAsked::ToPutBack, None).total, 0);
}

#[test]
fn ending_one_that_began_today_leaves_only_its_history() {
    let library = library();
    library.take(0, None);
    // A location somebody is in is not deleted.
    let deleted = library.send(CatalogCommand::ChangeRegistry(RegistryChange::Delete(
        RegistryEntry::Sublocation(library.shown),
    )));
    assert!(deleted.is_err(), "{deleted:?}");
    let numbers = numbers(&library);
    assert_eq!(
        library.changed(TemporaryPlaceCommand::End {
            places: numbers.clone()
        }),
        [TemporaryPlaceResult::Ended, TemporaryPlaceResult::Ended]
    );
    assert!(library.view(library.items[0]).taken.is_empty());
    assert_eq!(library.page(PlacesAsked::ToPutBack, None).total, 0);
    // Ending it again changes nothing, and nothing says that it did.
    assert!(
        library
            .changed(TemporaryPlaceCommand::End {
                places: vec![numbers[0]]
            })
            .is_empty()
    );
}

#[test]
fn the_search_is_told_when_a_place_begins_and_ends() {
    let library = library();
    let [item, _] = library.items;
    let turned = || library.store.temporary_places_turned(today()).unwrap();
    let refresh = || {
        library
            .send(CatalogCommand::TemporaryPlacesInSearch)
            .unwrap()
    };
    assert!(!turned());
    // Taken from today on, the record goes to the index at once.
    library.take(0, Some(1));
    assert_eq!(library.view(item).searched_location(), Some(library.shown));
    assert!(!turned());
    library.days_pass(3);
    assert!(turned());
    assert_eq!(refresh(), CatalogOutput::PlacesInSearch(1));
    assert_eq!(library.view(item).searched_location(), Some(library.own));
    assert!(!turned());
    // One that begins later waits for its day.
    library.take(2, Some(4));
    assert_eq!(library.view(item).searched_location(), Some(library.own));
    library.days_pass(2);
    assert!(turned());
    refresh();
    assert_eq!(library.view(item).searched_location(), Some(library.shown));
}
