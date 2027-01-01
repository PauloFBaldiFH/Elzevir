// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing the Items a recipe maps on its subject member, with their titles
//! (ADR 0018; spec `import-recipe.md`, Writing items).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::joint_catalog::{Checkpoint, Page as Window};
use elzevir_app::import::recipe::{
    Column, Decision, Engine, Format, Mapping, Member, Reader, Recipe, Source, VERSION_ITEMS,
    item_write::{ItemChoice, ItemRefusal},
    project::{ProjectedRow, Projector},
    write::{Choice, Lineage, OnMatch, Outcome, Page, Review},
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{
    ElzevirHandler, ElzevirStore, RecipeReviewer, StoreConfig, review_recipe_page,
};

const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    operator: StaffId,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for command in [
        CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        },
        CatalogCommand::CreatePolicy {
            name: "Normal".to_owned(),
        },
    ] {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "operator".to_owned(),
            password_hash: String::new(),
            permissions: [
                Permission::Cataloguing,
                Permission::EditPatrons,
                Permission::OperateDesk,
                Permission::StaffInterface,
            ]
            .into_iter()
            .collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(operator) = created else {
        panic!("expected an account, got {created:?}")
    };
    Library {
        dir,
        store,
        operator,
    }
}

const HEADER: [&str; 7] = [
    "id", "titulo", "isbn", "barcode", "casa", "acervo", "politica",
];
const TARGETS: [&str; 7] = [
    "preserve",
    "Work.title",
    "Instance.catalog.isbn",
    "Item.catalog.barcode",
    "Item.catalog.home_branch",
    "Item.catalog.holding_branch",
    "Item.catalog.policy",
];

fn recipe() -> Recipe {
    let numbered = |index: usize| index + 1;
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION_ITEMS,
        engine: Engine::current(),
        source: Source {
            members: vec![Member {
                sha256: DIGEST.to_owned(),
                reader: Reader::Csv,
                columns: HEADER
                    .iter()
                    .enumerate()
                    .map(|(index, text)| Column {
                        position: numbered(index),
                        header: (*text).to_owned(),
                        null: Vec::new(),
                        separator: None,
                        trim: false,
                        clean: None,
                    })
                    .collect(),
                primary_key: Some(vec![1]),
                foreign_keys: None,
            }],
        },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: TARGETS
                .iter()
                .enumerate()
                .map(|(index, target)| Decision {
                    position: numbered(index),
                    target: (*target).to_owned(),
                })
                .collect(),
            items: None,
            links: None,
            patrons: None,
        },
    }
}

/// The recipe with a separator in its barcode column.
fn numbering() -> Recipe {
    let mut plan = recipe();
    let columns = plan
        .source
        .members
        .iter_mut()
        .flat_map(|one| &mut one.columns);
    for column in columns.filter(|one| one.header == "barcode") {
        column.separator = Some('/');
    }
    plan
}

fn rows(lines: &[&str]) -> Vec<ProjectedRow> {
    rows_of(&recipe(), lines)
}

fn rows_of(plan: &Recipe, lines: &[&str]) -> Vec<ProjectedRow> {
    let projector = Projector::new(plan).unwrap();
    lines
        .iter()
        .zip(2..)
        .map(|(line, number)| {
            let cells: Vec<String> = line.split(',').map(str::to_owned).collect();
            projector.project(number, &cells).unwrap().unwrap()
        })
        .collect()
}

fn checkpoint(batch: &str, total: usize) -> Checkpoint {
    Checkpoint {
        batch: batch.to_owned(),
        selection: format!("{batch}-selection"),
        page: Window {
            committed: 0,
            end: total,
            total,
            source_without_barcode: None,
        },
    }
}

fn keep() -> Choice {
    Choice::default_for(["Work.title", "Instance.catalog.isbn"])
}

impl Library {
    fn review(
        &self,
        origin: &str,
        choice: Choice,
        lines: &[&str],
        allow_missing_barcode: bool,
    ) -> (Review, Page) {
        self.review_of(&recipe(), origin, choice, lines, allow_missing_barcode)
    }

    fn review_of(
        &self,
        plan: &Recipe,
        origin: &str,
        choice: Choice,
        lines: &[&str],
        allow_missing_barcode: bool,
    ) -> (Review, Page) {
        let projector = Projector::new(plan).unwrap();
        let items = ItemChoice {
            mapped: projector.item_fields(),
            allow_missing_barcode,
            member_sha256: None,
        };
        review_recipe_page(
            &self.dir.path().join("elzevir.db"),
            self.operator.0,
            // A `#` names another batch of the same source set.
            origin.split('#').next().unwrap_or(origin),
            (choice, projector.targets().to_vec(), Some(items)),
            rows_of(plan, lines),
            checkpoint(origin, lines.len()),
            Lineage {
                kind: "source_set".to_owned(),
                member_sha256: DIGEST.to_owned(),
                recipe_sha256: "b".repeat(64),
                engine: "{}".to_owned(),
                at: "2026-12-17T12:00:00Z".to_owned(),
            },
        )
        .unwrap()
    }

    fn write(&self, page: Page) -> Result<WriteOutput, String> {
        self.store
            .submit_as(self.operator.0, WriteCommand::ImportRecipe(Box::new(page)))
            .unwrap()
            .wait()
            .map_err(|failure| format!("{failure:?}"))
    }

    /// Each stored Item as (Instance, barcode), in Item order.
    fn items(&self) -> Vec<(i64, Option<String>)> {
        let db = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let mut query = db
            .prepare("SELECT instance_id, barcode FROM items ORDER BY id")
            .unwrap();
        query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn origins(&self) -> i64 {
        let db = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        db.query_row(
            "SELECT count(*) FROM item_origins WHERE system = 'tabular.key'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }
}

fn imported(created: usize, items_created: usize, items_bound: usize) -> WriteOutput {
    WriteOutput::RecipeImported {
        created,
        bound: 2,
        items_created,
        items_bound,
    }
}

const BOOKS: [&str; 2] = [
    "1,Dom Casmurro,9780306406157,CA-001,Central,Central,Normal",
    "2,Iracema,9781234567897,CA-002,Central,Central,Normal",
];

/// Spec `import-recipe.md`, Writing items, points 2 and 3.
#[test]
fn subject_items_are_written_with_their_titles_and_found_again() {
    let library = library();
    let (review, page) = library.review("origin-a", keep(), &BOOKS, false);
    let items = review.items.unwrap();
    assert_eq!(items.counts.new, 2);
    assert_eq!(items.sample.len(), 2);
    assert_eq!(library.write(page).unwrap(), imported(2, 2, 0));
    let stored = library.items();
    assert_eq!(
        stored
            .iter()
            .map(|(_, barcode)| barcode.as_deref())
            .collect::<Vec<_>>(),
        [Some("CA-001"), Some("CA-002")]
    );
    assert_ne!(stored[0].0, stored[1].0);
    assert_eq!(library.origins(), 2);

    let (again, _) = library.review("origin-a#2", keep(), &BOOKS, false);
    assert_eq!(again.counts.imported, 2);
    assert_eq!(again.items.unwrap().counts.imported, 2);
}

/// Spec `import-recipe.md`, "Values for every copy and rows left out",
/// point 4: each number of a cell is a copy, found again one by one.
#[test]
fn each_barcode_of_a_cell_is_an_item_and_is_not_doubled() {
    const SEVERAL: [&str; 2] = [
        "1,Dom Casmurro,9780306406157,CA-001/CA-003,Central,Central,Normal",
        "2,Iracema,9781234567897,CA-002,Central,Central,Normal",
    ];
    let library = library();
    let plan = numbering();
    let (_, page) = library.review_of(&plan, "origin-a", keep(), &SEVERAL, false);
    assert_eq!(library.write(page).unwrap(), imported(2, 3, 0));
    let stored = library.items();
    let barcodes: Vec<_> = stored.iter().map(|(_, code)| code.as_deref()).collect();
    assert_eq!(barcodes, [Some("CA-001"), Some("CA-003"), Some("CA-002")]);
    assert_eq!(stored[0].0, stored[1].0, "both are of the same title");
    assert_eq!(library.origins(), 3);
    let (again, _) = library.review_of(&plan, "origin-a#2", keep(), &SEVERAL, false);
    assert_eq!(again.items.unwrap().counts.imported, 3);

    // A catalog imported whole, before its column had a separator.
    let lines = ["3,Ubirajara,,X-1/X-2,Central,Central,Normal"];
    let (_, page) = library.review("origin-b", keep(), &lines, false);
    library.write(page).unwrap();
    let (later, _) = library.review_of(&plan, "origin-b#2", keep(), &lines, false);
    let items = later.items.unwrap();
    assert_eq!((items.counts.differs, items.counts.new), (1, 1));
}

/// Spec `import-recipe.md`, Writing items, point 3: a stored barcode on
/// the same title binds the identity; on another title it refuses the row.
#[test]
fn a_stored_barcode_binds_on_its_title_and_refuses_elsewhere() {
    let library = library();
    let (_, page) = library.review("origin-a", keep(), &BOOKS, false);
    library.write(page).unwrap();

    let (review, page) = library.review("origin-b", keep(), &BOOKS, false);
    assert_eq!(review.counts.matched, 2);
    assert_eq!(review.items.unwrap().counts.matched, 2);
    assert_eq!(library.write(page).unwrap(), imported(0, 0, 2));
    assert_eq!(library.items().len(), 2);
    assert_eq!(library.origins(), 4);

    let create = Choice {
        on_match: OnMatch::Create,
        ..keep()
    };
    let (review, page) = library.review("origin-c", create, &BOOKS, false);
    let items = review.items.unwrap();
    assert_eq!(items.counts.refused, 2);
    assert_eq!(items.refused[0].refusal, Some(ItemRefusal::BarcodeTaken));
    assert!(library.write(page).is_err());
    assert_eq!(library.items().len(), 2);
}

/// Spec `import-recipe.md`, Writing items, point 1.
#[test]
fn a_refused_item_row_writes_nothing_of_the_page() {
    let library = library();
    let lines = [
        BOOKS[0],
        "2,Iracema,9781234567897,CA-002,Anexo,Central,Normal",
    ];
    let (review, page) = library.review("origin-a", keep(), &lines, false);
    assert_eq!(review.counts.new, 2);
    let items = review.items.unwrap();
    assert_eq!(items.counts.new, 1);
    assert_eq!(items.refused.len(), 1);
    assert_eq!(items.refused[0].row, 3);
    assert!(matches!(
        &items.refused[0].refusal,
        Some(ItemRefusal::Field { detail }) if detail.contains("Anexo")
    ));
    assert!(library.write(page).is_err());
    assert!(library.items().is_empty());
}

/// Spec `import-recipe.md`, Writing items, points 1 and 4: an Item without
/// a barcode needs staff to accept it, and the stamp covers that choice.
#[test]
fn an_item_without_barcode_needs_staff_to_accept_it() {
    let library = library();
    let lines = [BOOKS[0], "2,Iracema,9781234567897,,Central,Central,Normal"];
    let (review, refused_page) = library.review("origin-a", keep(), &lines, false);
    assert_eq!(
        review.items.unwrap().refused[0].refusal,
        Some(ItemRefusal::MissingBarcode)
    );
    let (review, page) = library.review("origin-a", keep(), &lines, true);
    assert_eq!(review.items.unwrap().counts.new, 2);
    assert_ne!(page.stamp, refused_page.stamp);
    assert_eq!(library.write(page).unwrap(), imported(2, 2, 0));
    assert_eq!(library.items()[1].1, None);
}

/// Spec `import-recipe.md`, Writing items, point 4.
#[test]
fn a_barcode_stored_after_the_review_refuses_the_page() {
    let library = library();
    // Without matching, only the barcode ties the two pages together.
    let unmatched = Choice {
        rule: None,
        on_match: OnMatch::Keep,
    };
    let (_, stale) = library.review("origin-a", unmatched, &BOOKS, false);
    let (_, other) = library.review("origin-b", unmatched, &BOOKS, false);
    library.write(other).unwrap();
    let refused = library.write(stale).unwrap_err();
    assert!(refused.contains("recipe page changed"), "{refused}");
    assert_eq!(library.items().len(), 2);
}

/// ADR 0048, item 4: the copies of a title that repeats an ISBN go to the record of the earlier
/// one, on the same page as on a later one.
#[test]
fn copies_of_a_repeated_title_go_to_the_earlier_record() {
    let library = library();
    let again = "3,Dom Casmurro,9780306406157,CA-003,Central,Central,Normal";
    let (review, page) = library.review("origin-a", keep(), &[BOOKS[0], BOOKS[1], again], false);
    assert_eq!((review.counts.new, review.counts.matched), (2, 1));
    library.write(page).unwrap();
    let stored = library.items();
    let of = |code: &str| {
        stored
            .iter()
            .find(|(_, barcode)| barcode.as_deref() == Some(code))
            .map(|(instance, _)| *instance)
    };
    assert_eq!(stored.len(), 3);
    assert!(of("CA-001").is_some());
    assert_eq!(of("CA-001"), of("CA-003"));
    assert_ne!(of("CA-001"), of("CA-002"));
    assert_eq!(library.origins(), 3);
}

/// ADR 0048, item 3: a copy that a later page would refuse is refused in the review of
/// everything, before the first page is written.
#[test]
fn a_barcode_repeated_on_another_page_is_refused_before_anything_is_written() {
    let library = library();
    let plan = recipe();
    let projector = Projector::new(&plan).unwrap();
    let items = ItemChoice {
        mapped: projector.item_fields(),
        allow_missing_barcode: false,
        member_sha256: None,
    };
    let lines = [
        BOOKS[0],
        BOOKS[1],
        "3,Helena,9788535902778,CA-001,Central,Central,Normal",
    ];
    let all = rows(&lines);
    let mut reviewer = RecipeReviewer::open(
        &library.dir.path().join("elzevir.db"),
        library.operator.0,
        "origin-a",
        (keep(), projector.targets().to_vec(), Some(items)),
    )
    .unwrap();
    let mut refused = Vec::new();
    for (at, row) in all.chunks(1).enumerate() {
        let mut window = checkpoint("origin-a", lines.len());
        window.page.committed = at;
        window.page.end = at + 1;
        let page = reviewer.page(row, &window).unwrap();
        assert_eq!(page.outcomes, [Outcome::New]);
        refused.push(page.review.items.unwrap().counts.refused);
    }
    assert_eq!(refused, [0, 0, 1]);
    assert_eq!(library.items(), []);
}
