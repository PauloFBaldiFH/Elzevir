// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing the Items a recipe maps on a member of their own: every copy of
//! a title, the item identity and the copy's source row (ADR 0018; spec
//! `import-recipe.md`, Writing items, points 2 to 4 and 6).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::joint_catalog::{Checkpoint, Page as Window};
use elzevir_app::import::recipe::{
    Column, Decision, Engine, ForeignKey, Format, ItemMapping, Mapping, Member, Reader, Recipe,
    Source, VERSION_ITEMS,
    item_write::{ItemChoice, ItemRefusal},
    project::{Copies, ItemRow, PAGE_ITEMS, Projector},
    write::{Choice, Lineage, Page, Refusal, Review},
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, review_recipe_page};

const TITLES: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const COPIES: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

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

fn member(digest: &str, header: &[&str]) -> Member {
    Member {
        sha256: digest.to_owned(),
        reader: Reader::Csv,
        columns: header
            .iter()
            .enumerate()
            .map(|(index, text)| Column {
                position: index + 1,
                header: (*text).to_owned(),
                null: Vec::new(),
                separator: None,
                trim: false,
                clean: None,
            })
            .collect(),
        primary_key: Some(vec![1]),
        foreign_keys: None,
    }
}

fn decisions(targets: &[&str]) -> Vec<Decision> {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| Decision {
            position: index + 1,
            target: (*target).to_owned(),
        })
        .collect()
}

/// Titles keyed by `id`; copies keyed by `tombo`, whose `obra` names the
/// title and whose `estante` is preserved.
fn recipe() -> Recipe {
    let mut copies = member(
        COPIES,
        &[
            "tombo", "obra", "barcode", "casa", "acervo", "politica", "estante",
        ],
    );
    copies.foreign_keys = Some(vec![ForeignKey {
        columns: vec![2],
        member: 1,
        key: vec![1],
        orphans: None,
        chosen: None,
    }]);
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION_ITEMS,
        engine: Engine::current(),
        source: Source {
            members: vec![member(TITLES, &["id", "titulo"]), copies],
        },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: decisions(&["ignore", "Work.title"]),
            items: Some(ItemMapping {
                member: 2,
                columns: decisions(&[
                    "ignore",
                    "ignore",
                    "Item.catalog.barcode",
                    "Item.catalog.home_branch",
                    "Item.catalog.holding_branch",
                    "Item.catalog.policy",
                    "preserve",
                ]),
            }),
            links: None,
            patrons: None,
        },
    }
}

/// The copies of title `id` as the index gives them: `(tombo, barcode)`.
fn copies(projector: &Projector<'_>, title: usize, list: &[(&str, &str)]) -> Vec<ItemRow> {
    let items = projector.item_member().unwrap();
    list.iter()
        .zip(2..)
        .map(|(&(tombo, barcode), row)| {
            let cells = [
                tombo,
                &title.to_string(),
                barcode,
                "Central",
                "Central",
                "Normal",
                "E1",
            ]
            .map(str::to_owned);
            items.project(row, &cells).unwrap().unwrap()
        })
        .collect()
}

impl Library {
    /// Reviews titles `1..=lists.len()`, title `n` with copies `lists[n-1]`.
    fn review(&self, batch: &str, lists: &[Vec<(&str, &str)>]) -> (Review, Page) {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let subject = std::iter::once(["id", "titulo"].map(str::to_owned))
            .chain((1..=lists.len()).map(|id| [id.to_string(), format!("Título {id}")]))
            .map(|cells| Ok::<_, ()>(cells.to_vec()));
        let window = projector
            .window_with(subject, 0, |index, _| {
                Ok(Copies::Rows(copies(
                    &projector,
                    index + 1,
                    lists.get(index).unwrap(),
                )))
            })
            .unwrap();
        let items = ItemChoice {
            mapped: projector.item_fields(),
            allow_missing_barcode: false,
            member_sha256: Some(COPIES.to_owned()),
        };
        review_recipe_page(
            &self.dir.path().join("elzevir.db"),
            self.operator.0,
            "origin-a",
            (
                Choice::default_for(["Work.title"]),
                projector.targets().to_vec(),
                Some(items),
            ),
            window.rows,
            Checkpoint {
                batch: batch.to_owned(),
                selection: format!("{batch}-selection"),
                page: Window {
                    committed: 0,
                    end: window.end,
                    total: window.total,
                    source_without_barcode: None,
                },
            },
            Lineage {
                kind: "source_set".to_owned(),
                member_sha256: TITLES.to_owned(),
                recipe_sha256: "c".repeat(64),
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

    fn query<T: rusqlite::types::FromSql>(&self, sql: &str) -> Vec<T> {
        let db = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let mut query = db.prepare(sql).unwrap();
        query
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn shelf() -> Vec<Vec<(&'static str, &'static str)>> {
    vec![
        vec![("T1", "CA-001"), ("T2", "CA-002")],
        vec![("T3", "CA-003")],
    ]
}

/// Points 2, 3 and 6: every copy is created on its title's Instance, keeps
/// its own identity and its source row, and is found again.
#[test]
fn every_copy_of_a_title_is_written_with_its_source_row() {
    let library = library();
    let (review, page) = library.review("batch-1", &shelf());
    assert_eq!(review.items.as_ref().unwrap().counts.new, 3);
    assert_eq!(
        library.write(page).unwrap(),
        WriteOutput::RecipeImported {
            created: 2,
            bound: 2,
            items_created: 3,
            items_bound: 0,
        }
    );
    let per_instance: Vec<i64> =
        library.query("SELECT count(*) FROM items GROUP BY instance_id ORDER BY instance_id");
    assert_eq!(per_instance, [2, 1]);
    let identities: Vec<String> = library.query(
        "SELECT external_id FROM item_origins WHERE system = 'tabular.key' ORDER BY external_id",
    );
    assert_eq!(
        identities,
        [
            r#"[["tombo","T1"]]"#,
            r#"[["tombo","T2"]]"#,
            r#"[["tombo","T3"]]"#
        ]
    );
    let kept: Vec<String> = library.query(
        "SELECT preserved FROM import_source_rows
         WHERE system = 'tabular.item-key' ORDER BY external_id",
    );
    assert_eq!(kept, [r#"[["estante","E1"]]"#; 3]);

    let (again, _) = library.review("batch-2", &shelf());
    let items = again.items.unwrap();
    assert_eq!((items.counts.new, items.counts.imported), (0, 3));
}

/// Point 1: two copies with one barcode refuse the page, which writes
/// nothing.
#[test]
fn a_repeated_barcode_among_copies_refuses_the_page() {
    let library = library();
    let lists = vec![vec![("T1", "CA-001"), ("T2", "CA-001")]];
    let (review, page) = library.review("batch-1", &lists);
    let items = review.items.unwrap();
    assert_eq!(items.refused.len(), 1);
    assert_eq!(items.refused[0].refusal, Some(ItemRefusal::RepeatedBarcode));
    assert!(library.write(page).is_err());
    let stored: Vec<i64> = library.query("SELECT count(*) FROM instances");
    assert_eq!(stored, [0]);
}

/// Point 4: a title with more copies than a page writes is refused, and so
/// is its page.
#[test]
fn a_title_with_too_many_copies_cannot_be_confirmed() {
    let library = library();
    let tombos: Vec<String> = (0..=PAGE_ITEMS).map(|n| format!("T{n}")).collect();
    let crowded: Vec<(&str, &str)> = tombos.iter().map(|t| (t.as_str(), t.as_str())).collect();
    let (review, page) = library.review("batch-1", &[crowded]);
    assert_eq!(review.counts.refused, 1);
    assert_eq!(review.refused.len(), 1);
    assert_eq!(review.refused[0].reason, Some(Refusal::TooManyCopies));
    assert!(library.write(page).is_err());
}
