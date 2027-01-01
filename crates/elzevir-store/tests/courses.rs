// SPDX-License-Identifier: GPL-3.0-or-later
//! The courses, their offerings and the Items set aside for them, through the real store
//! (docs/specs/circulation/course-reserves.md, section 2), with two fictitious branches.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

#[path = "courses_end/mod.rs"]
mod end;
#[path = "courses_lists/mod.rs"]
mod lists;

use elzevir_app::batch::{ItemSet, ItemsChange};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::courses::{
    CourseCommand, CourseDesk, CourseDetails, CourseError, CourseId, CourseOutput, CourseRefusal,
    OfferingDetails,
};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_list::{ItemListChange, ItemResult, ListSet};
use elzevir_app::items::{ItemColumn, ItemGridSource, ItemRow, ItemsUpdate, RowProblem};
use elzevir_app::items_found::{ItemsAsked, ItemsFoundReader as _};
use elzevir_app::modules::{ModuleCommand, ModuleError, ModuleRefusal, ModuleSettings, ModuleUse};
use elzevir_app::next_shelf::{NextShelf, PublicShelves};
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_app::self_check::SelfCheck as _;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach, StaffProfiles};
use elzevir_data::module::Module;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId, SublocationId};
use elzevir_domain::course_rule::{ChangedValue, CourseChange, OfferingId};
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_marc::Limits;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

/// A title with one Item of each branch, a shelf of the first branch and one of the second,
/// and an account for the courses that works at the first branch only.
struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    desk: StaffId,
    instance: InstanceId,
    there: BranchId,
    ours: (ItemId, String),
    theirs: (ItemId, String),
    reserve: SublocationId,
    far: SublocationId,
    policy: PolicyId,
}

fn day(month: i8, day: i8) -> Date {
    date(2026, month, day)
}

/// A store with the records of the staff export and the names of its codes.
fn imported(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let sent = |command| store.submit(command).unwrap().wait().unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let branches = codes.branches.into_iter();
    let types = codes.item_types.into_iter();
    let named = branches
        .map(|code| (CodeTable::Branch, code))
        .chain(types.map(|code| (CodeTable::ItemType, code)))
        .map(|(table, code)| NamedCode {
            table,
            name: code.clone(),
            code,
        })
        .collect();
    sent(WriteCommand::Catalog(CatalogCommand::NameCodes(named)));
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    store
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let sent = |command| store.submit(command).unwrap().wait().unwrap();
    let created = sent(WriteCommand::Catalog(CatalogCommand::CreateBranch {
        name: "Leste".to_owned(),
    }));
    let WriteOutput::Catalog(CatalogOutput::Branch(there)) = created else {
        panic!("expected a branch, got {created:?}")
    };
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (instance, ours, theirs, here) = database
        .query_row(
            "SELECT instance_id, min(id), max(id), min(home_branch) FROM items
             GROUP BY instance_id HAVING count(*) = 2 AND count(DISTINCT home_branch) = 1
             ORDER BY instance_id LIMIT 1",
            [],
            |row| {
                Ok((
                    InstanceId(row.get(0)?),
                    ItemId(row.get(1)?),
                    ItemId(row.get(2)?),
                    BranchId(row.get(3)?),
                ))
            },
        )
        .unwrap();
    database
        .execute(
            "UPDATE items SET home_branch = ?1, sublocation_id = NULL, collection_id = NULL
             WHERE id = ?2",
            [there.0, theirs.0],
        )
        .unwrap();
    let place = |branch: BranchId, name: &str| {
        database
            .execute(
                "INSERT INTO sublocations (branch_id, name) VALUES (?1, ?2)",
                rusqlite::params![branch.0, name],
            )
            .unwrap();
        SublocationId(database.last_insert_rowid())
    };
    let (reserve, far) = (place(here, "Reserva"), place(there, "Reserva"));
    let barcode = |item: ItemId| {
        let read = |row: &rusqlite::Row<'_>| row.get::<_, String>(0);
        database
            .query_row("SELECT barcode FROM items WHERE id = ?1", [item.0], read)
            .unwrap()
    };
    let (ours, theirs) = ((ours, barcode(ours)), (theirs, barcode(theirs)));
    database
        .execute(
            "INSERT INTO circulation_policies (name) VALUES ('Duas horas')",
            [],
        )
        .unwrap();
    let policy = PolicyId(
        database
            .query_row("SELECT max(id) FROM circulation_policies", [], |row| {
                row.get(0)
            })
            .unwrap(),
    );
    let desk = account(
        &store,
        "cursos",
        &[
            Permission::StaffInterface,
            Permission::CourseReserves,
            Permission::CourseItemsAdd,
            Permission::CourseItemsRemove,
        ],
    );
    let manager = account(
        &store,
        "gestora",
        &[Permission::StaffInterface, Permission::StaffAccounts],
    );
    let reach = ProfileCommand::SetReach {
        staff: desk,
        reach: Reach::Only([here].into()),
    };
    store.change(manager, reach).unwrap();
    let library = Library {
        dir,
        store,
        desk,
        instance,
        there,
        ours,
        theirs,
        reserve,
        far,
        policy,
    };
    library.switch(true).unwrap();
    library
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let command = WriteCommand::Staff(StaffCommand::Create {
        login: login.to_owned(),
        password_hash: String::new(),
        permissions: permissions.iter().copied().collect(),
    });
    match store.submit(command).unwrap().wait() {
        Ok(WriteOutput::StaffCreated(id)) => id,
        other => panic!("expected an account, got {other:?}"),
    }
}

fn term(first: Date, last: Option<Date>) -> OfferingDetails {
    OfferingDetails {
        term: "2026/1".to_owned(),
        class: "A".to_owned(),
        first,
        last,
        places: Some(40),
        instructors: vec!["Ana Fictícia".to_owned(), "Bruno Fictício".to_owned()],
        staff_note: "Guardar no balcão".to_owned(),
        public_note: "Leituras da semana".to_owned(),
        is_on: true,
    }
}

impl Library {
    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn switch(&self, on: bool) -> Result<(), ModuleError> {
        let row_version = (self.store.modules().unwrap().into_iter())
            .find(|state| state.module == Module::CourseReserves)
            .unwrap()
            .row_version;
        let command = ModuleCommand::Switch {
            module: Module::CourseReserves,
            on,
            row_version,
        };
        self.store.change_module(StaffId(0), command)
    }

    fn send(&self, command: CourseCommand) -> Result<CourseOutput, CourseRefusal> {
        match self.store.change_course(self.desk, command) {
            Ok(done) => Ok(done),
            Err(CourseError::Refused(refusal)) => Err(refusal),
            Err(failed) => panic!("the store failed: {failed:?}"),
        }
    }

    fn course(&self, name: &str) -> CourseId {
        let details = CourseDetails {
            department: "Matemática".to_owned(),
            number: "MAT 1".to_owned(),
            name: name.to_owned(),
        };
        match self.send(CourseCommand::AddCourse(details)) {
            Ok(CourseOutput::Course(course)) => course,
            other => panic!("{other:?}"),
        }
    }

    /// An offering of a course of its own.
    fn offering(&self, name: &str, details: OfferingDetails) -> OfferingId {
        let course = self.course(name);
        match self.send(CourseCommand::AddOffering { course, details }) {
            Ok(CourseOutput::Offering(of, offering)) if of == course => offering,
            other => panic!("{other:?}"),
        }
    }

    fn aside(
        &self,
        offering: OfferingId,
        barcode: &str,
        change: CourseChange,
    ) -> Result<CourseOutput, CourseRefusal> {
        self.send(CourseCommand::SetAside {
            offering,
            barcode: barcode.to_owned(),
            change,
        })
    }

    /// The offering changed as `edit` says, from what it is now.
    fn edited(
        &self,
        offering: OfferingId,
        edit: impl FnOnce(&mut OfferingDetails),
    ) -> Result<CourseOutput, CourseRefusal> {
        let kept = self.store.offering(offering).unwrap().unwrap();
        let mut details = kept.details;
        edit(&mut details);
        self.send(CourseCommand::ChangeOffering {
            offering,
            row_version: kept.row_version,
            details,
        })
    }

    const fn shelf(&self) -> CourseChange {
        CourseChange {
            policy: None,
            location: Some(self.reserve),
            collection: None,
        }
    }

    const fn lent_as(policy: PolicyId) -> CourseChange {
        CourseChange {
            policy: Some(policy),
            location: None,
            collection: None,
        }
    }

    /// Where our Item stands on `today`, as the catalog says it.
    fn stands(&self, today: Date) -> Option<SublocationId> {
        let items = self.store.items(self.instance).unwrap();
        let mut ours = items.into_iter().find(|one| one.id == self.ours.0).unwrap();
        ours.stand_on(today);
        // The list of Items of the staff says the same place.
        let asked = ItemsAsked {
            items: Some(vec![self.ours.0]),
            ..ItemsAsked::default()
        };
        let mut found = self.store.items_found(&asked, 0, 10).unwrap().items;
        let listed = &mut found.first_mut().unwrap().view;
        listed.stand_on(today);
        assert_eq!(listed.location, ours.location);
        // And so does a self-service terminal that tells the location.
        let told = self.store.item(&self.ours.1, today).unwrap().unwrap();
        let name = ours.location.map(|place| {
            let read = |row: &rusqlite::Row<'_>| row.get::<_, String>(0);
            self.database()
                .query_row(
                    "SELECT name FROM sublocations WHERE id = ?1",
                    [place.0],
                    read,
                )
                .unwrap()
        });
        assert_eq!(told.location, name);
        ours.location
    }
}

#[test]
fn a_course_is_added_read_searched_changed_and_deleted_when_it_has_no_offering() {
    let library = library();
    let offering = library.offering(" Álgebra ", term(day(3, 1), Some(day(7, 12))));
    let today = day(4, 1);
    let page = library.store.courses("algebra ana", today, 0).unwrap();
    assert_eq!(page.total, 1);
    let course = page.courses.into_iter().next().unwrap();
    assert_eq!(course.details.title(), "MAT 1 Álgebra");
    let kept = course.offerings.into_iter().next().unwrap();
    assert_eq!((kept.id, kept.items), (offering, 0));
    assert_eq!(kept.details, term(day(3, 1), Some(day(7, 12))));
    let words = library.store.course_words().unwrap();
    assert_eq!(words.departments, ["Matemática"]);
    assert_eq!(words.terms, ["2026/1"]);

    let delete = |row_version| CourseCommand::DeleteCourse {
        course: course.id,
        row_version,
    };
    let refused = |refusal| Err::<CourseOutput, _>(refusal);
    assert_eq!(
        library.send(delete(1)),
        refused(CourseRefusal::HasOfferings(1))
    );
    assert_eq!(library.send(delete(9)), refused(CourseRefusal::Stale));
    library
        .send(CourseCommand::DeleteOffering {
            offering,
            row_version: kept.row_version,
        })
        .unwrap();
    library
        .send(CourseCommand::ChangeCourse {
            course: course.id,
            row_version: 1,
            details: CourseDetails {
                name: "Cálculo".to_owned(),
                ..CourseDetails::default()
            },
        })
        .unwrap();
    let changed = library.store.course(course.id).unwrap().unwrap();
    assert_eq!(changed.details.title(), "Cálculo");
    library.send(delete(changed.row_version)).unwrap();
    assert_eq!(library.store.course(course.id).unwrap(), None);
    assert_eq!(
        library.send(CourseCommand::AddOffering {
            course: course.id,
            details: term(day(3, 1), None),
        }),
        refused(CourseRefusal::UnknownCourse)
    );
}

#[test]
fn an_item_set_aside_by_its_barcode_stands_where_the_course_says_until_the_last_day() {
    let library = library();
    let own = library.stands(day(4, 1));
    let offering = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library
        .aside(offering, &format!(" {} ", library.ours.1), library.shelf())
        .unwrap();
    assert_eq!(library.stands(day(2, 28)), own);
    assert_eq!(library.stands(day(3, 1)), Some(library.reserve));
    assert_eq!(library.stands(day(7, 12)), Some(library.reserve));
    assert_eq!(library.stands(day(7, 13)), own);

    let page = library.store.aside(offering, 0).unwrap();
    assert_eq!(page.total, 1);
    let aside = page.items.into_iter().next().unwrap();
    assert_eq!(aside.barcode.as_deref(), Some(library.ours.1.as_str()));
    assert_eq!(aside.own.location, own);
    assert_eq!(aside.change, library.shelf());
    // The grid says it under the Item, and keeps the own value in the field.
    let grid = library.store.grid_items(library.instance).unwrap();
    let ours = grid.iter().find(|item| item.id == library.ours.0).unwrap();
    assert_eq!(ours.fields.location, own);
    assert_eq!(ours.courses.len(), 1);
    assert_eq!(ours.courses[0].course, "MAT 1 Álgebra · 2026/1");

    // Its rule changes, and it leaves.
    let at = |change| CourseCommand::ChangeRule {
        offering,
        item: library.ours.0,
        change,
    };
    library.send(at(Library::lent_as(library.policy))).unwrap();
    assert_eq!(library.stands(day(4, 1)), own);
    let take_out = || CourseCommand::TakeOut {
        offering,
        item: library.ours.0,
    };
    library.send(take_out()).unwrap();
    assert_eq!(library.send(take_out()), Err(CourseRefusal::NotAside));
    assert_eq!(
        library.send(at(library.shelf())),
        Err(CourseRefusal::NotAside)
    );
}

#[test]
fn an_item_that_cannot_be_set_aside_is_refused_with_the_reason() {
    let library = library();
    let offering = library.offering("Álgebra", term(day(3, 1), None));
    let ours = &library.ours.1;
    let aside = |barcode: &str, change| library.aside(offering, barcode, change).unwrap_err();
    assert_eq!(
        aside("nenhum", library.shelf()),
        CourseRefusal::UnknownBarcode("nenhum".to_owned())
    );
    assert_eq!(
        aside(ours, CourseChange::default()),
        CourseRefusal::ChangesNothing
    );
    assert_eq!(
        aside(ours, Library::lent_as(PolicyId(9_999))),
        CourseRefusal::UnknownValue(ChangedValue::Policy)
    );
    let far = CourseChange {
        location: Some(library.far),
        ..CourseChange::default()
    };
    assert!(matches!(
        aside(ours, far),
        CourseRefusal::OfAnotherBranch { item, value: ChangedValue::Location, .. } if item == *ours
    ));
    assert_eq!(
        library.aside(OfferingId(9_999), ours, library.shelf()),
        Err(CourseRefusal::UnknownOffering)
    );
    library.aside(offering, ours, library.shelf()).unwrap();
    assert_eq!(
        aside(ours, library.shelf()),
        CourseRefusal::AlreadyAside(ours.clone())
    );
    // The library that keeps the Items of each branch apart keeps them here too.
    library
        .database()
        .execute("UPDATE staff_settings SET branches_kept_apart = 1", [])
        .unwrap();
    assert_eq!(
        aside(&library.theirs.1, far),
        CourseRefusal::KeptApart(library.theirs.1.clone())
    );
}

#[test]
fn two_courses_that_disagree_on_a_day_are_refused_when_set_when_moved_and_when_switched_on() {
    let library = library();
    let other_policy = PolicyId(library.policy.0 - 1);
    let first = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    let next = library.offering("Cálculo", term(day(7, 13), None));
    let ours = &library.ours.1;
    let aside = |offering, policy| library.aside(offering, ours, Library::lent_as(policy));
    aside(first, library.policy).unwrap();
    // One after the other is no disagreement.
    aside(next, other_policy).unwrap();
    let conflict = |refused: Result<CourseOutput, CourseRefusal>, with, course: &str| {
        let Err(CourseRefusal::Disagrees(conflict)) = refused else {
            panic!("expected a disagreement, got {refused:?}")
        };
        assert_eq!(conflict.item, *ours);
        assert_eq!(
            (conflict.with, conflict.value),
            (with, ChangedValue::Policy)
        );
        assert_eq!(conflict.course, course);
        assert!(!conflict.says.is_empty());
    };
    let earlier = |details: &mut OfferingDetails| details.first = day(7, 12);
    conflict(
        library.edited(next, earlier),
        first,
        "MAT 1 Álgebra · 2026/1",
    );
    // Switched off by hand, the first lets the Item go; back on, it is asked again.
    library
        .edited(first, |details| details.is_on = false)
        .unwrap();
    library.edited(next, earlier).unwrap();
    conflict(
        library.edited(first, |details| details.is_on = true),
        next,
        "MAT 1 Cálculo · 2026/1",
    );
}

#[test]
fn the_module_is_switched_off_only_when_no_item_follows_a_course() {
    let library = library();
    let offering = library.offering("Álgebra", term(date(2020, 1, 1), None));
    library
        .aside(offering, &library.ours.1, library.shelf())
        .unwrap();
    let kept = library.store.use_of(Module::CourseReserves, day(4, 1));
    let ModuleUse::Courses(kept) = kept.unwrap() else {
        panic!("not the use of the courses")
    };
    assert_eq!((kept.courses, kept.in_force), (1, 1));
    assert_eq!(
        library.switch(false),
        Err(ModuleError::Refused(ModuleRefusal::CourseRules(1)))
    );
    library
        .edited(offering, |details| details.is_on = false)
        .unwrap();
    library.switch(false).unwrap();
    assert!(matches!(
        library.store.change_course(
            library.desk,
            CourseCommand::AddCourse(CourseDetails {
                name: "Topologia".to_owned(),
                ..CourseDetails::default()
            })
        ),
        Err(CourseError::Unavailable(_))
    ));
}

#[test]
fn the_home_branch_does_not_change_while_a_course_keeps_the_item_on_a_shelf_of_it() {
    let library = library();
    let offering = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    let ours = library.ours.0;
    let catalog = |command| match library
        .store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
    {
        Ok(WriteOutput::Catalog(done)) => Ok(done),
        Err(elzevir_store::CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => Err(refusal),
        other => panic!("not an answer of the catalog: {other:?}"),
    };
    let grid = || {
        let mut rows: Vec<ItemRow> = (library.store.grid_items(library.instance).unwrap())
            .into_iter()
            .map(|item| ItemRow {
                id: Some(item.id),
                fields: item.fields,
                replacement_price: elzevir_app::items::ReplacementPrice::Kept,
            })
            .collect();
        for row in rows.iter_mut().filter(|row| row.id == Some(ours)) {
            row.fields.home_branch = library.there;
            row.fields.location = None;
            row.fields.collection = None;
        }
        let version = library.store.instance(library.instance).unwrap().unwrap();
        CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance: library.instance,
            row_version: version.version,
            rows,
            automatic: None,
        }))
    };
    library
        .aside(offering, &library.ours.1, library.shelf())
        .unwrap();
    let Err(CatalogRefusal::ItemRows(rows)) = catalog(grid()) else {
        panic!("the grid moved it")
    };
    assert_eq!(
        (rows.len(), rows[0].column, rows[0].problem),
        (1, ItemColumn::HomeBranch, RowProblem::InCourse)
    );
    let batch = CatalogCommand::ChangeItems(Box::new(ItemsChange {
        instances: vec![library.instance],
        set: vec![
            ItemSet::HomeBranch(library.there),
            ItemSet::Location(None),
            ItemSet::Collection(None),
        ],
    }));
    let Err(CatalogRefusal::BatchItems(items)) = catalog(batch) else {
        panic!("the batch moved it")
    };
    assert!(items.iter().any(|one| one.problem == RowProblem::InCourse));
    let list = CatalogCommand::ChangeItemList(Box::new(ItemListChange {
        desk: None,
        items: vec![ours],
        set: vec![
            ListSet::HomeBranch(library.there),
            ListSet::Location(None),
            ListSet::Collection(None),
        ],
        loans: elzevir_app::item_list::ListLoans::default(),
        at: None,
    }));
    let Ok(CatalogOutput::ItemListChanged(outcomes)) = catalog(list) else {
        panic!("the list was refused whole")
    };
    assert!(matches!(
        &outcomes[0].result,
        ItemResult::Refused { problems }
            if problems.contains(&(ItemColumn::HomeBranch, RowProblem::InCourse))
    ));
    // A rule about the policy alone keeps nothing at a branch.
    library
        .send(CourseCommand::ChangeRule {
            offering,
            item: ours,
            change: Library::lent_as(library.policy),
        })
        .unwrap();
    catalog(grid()).unwrap();
}

#[test]
fn the_next_shelf_of_the_public_is_the_one_where_the_item_stands_today() {
    let library = library();
    library
        .database()
        .execute(
            "UPDATE items SET call_number = '869.3 F1', withdrawn = 0, lost = 0,
                              sublocation_id = NULL, collection_id = NULL
             WHERE id = ?1",
            [library.ours.0.0],
        )
        .unwrap();
    let offering = library.offering("Álgebra", term(day(3, 1), Some(day(7, 12))));
    library
        .aside(offering, &library.ours.1, library.shelf())
        .unwrap();
    let around = |today| {
        library
            .store
            .around(
                library.ours.0,
                NextShelf::default(),
                ShelfScheme::Dewey,
                today,
            )
            .unwrap()
            .unwrap()
    };
    let during = around(day(4, 1));
    assert_eq!(during.here.location, Some(library.reserve));
    assert!(during.before.is_empty() && during.after.is_empty());
    assert_eq!(around(day(7, 13)).here.location, None);
}

#[test]
fn a_location_or_a_policy_in_a_course_is_not_deleted() {
    let library = library();
    let offering = library.offering("Álgebra", term(day(3, 1), None));
    library
        .aside(offering, &library.ours.1, library.shelf())
        .unwrap();
    let delete = CatalogCommand::ChangeRegistry(RegistryChange::Delete(
        RegistryEntry::Sublocation(library.reserve),
    ));
    let refused = library
        .store
        .submit(WriteCommand::Catalog(delete))
        .unwrap()
        .wait();
    assert!(refused.is_err(), "{refused:?}");
}
