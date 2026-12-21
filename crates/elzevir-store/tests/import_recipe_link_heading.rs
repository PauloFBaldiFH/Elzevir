// SPDX-License-Identifier: GPL-3.0-or-later
//! A heading the catalog command would refuse refuses its title in the write
//! preview, at the row that holds it (spec `import-recipe.md`, Writing links,
//! point 5; ADR 0019).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::joint_catalog::{Checkpoint, Page as Window};
use elzevir_app::import::recipe::{
    Engine, Recipe,
    link_values::LinkRefusal,
    project::{ProjectedRow, Projector},
    rehearse::RefusedLink,
    write::{Choice, Lineage, Page, Refusal, Review},
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::SubjectKind;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, review_recipe_page};
use serde_json::json;

const DIGEST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ORIGIN: &str = "origin-headings";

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

/// Titles with one author and one topic, each with an authority control
/// number.
fn recipe() -> Recipe {
    let document = json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": DIGEST, "reader": "columns-csv",
             "columns": [
                 {"position": 1, "header": "id"},
                 {"position": 2, "header": "titulo"},
                 {"position": 3, "header": "autor"},
                 {"position": 4, "header": "autor_controle"},
                 {"position": 5, "header": "assunto"},
                 {"position": 6, "header": "assunto_controle"}
             ],
             "primary_key": [1]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "preserve"},
                {"position": 2, "target": "Work.title"},
                {"position": 3, "target": "link"},
                {"position": 4, "target": "link"},
                {"position": 5, "target": "link"},
                {"position": 6, "target": "link"}
            ],
            "links": [
                {"role": "contribution", "member": 1, "heading": 3, "kind": "person",
                 "identifier": {"member": 1, "column": 4}, "primary": true},
                {"role": "subject", "member": 1, "heading": 5, "kind": "topic",
                 "thesaurus": "lcsh", "identifier": {"member": 1, "column": 6}}
            ]
        }
    });
    Recipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap()
}

fn rows(lines: &[[&str; 6]]) -> Vec<ProjectedRow> {
    let plan = recipe();
    let projector = Projector::new(&plan).unwrap();
    lines
        .iter()
        .zip(2..)
        .map(|(line, number)| {
            let cells: Vec<String> = line.iter().map(|cell| (*cell).to_owned()).collect();
            projector.project(number, &cells).unwrap().unwrap()
        })
        .collect()
}

impl Library {
    /// An authority of the recipe's origin with control number `number`:
    /// a subject of `kind`, and an agent when `agent` is set.
    fn authority(&self, number: &str, kind: SubjectKind, agent: bool) {
        let c = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        c.execute(
            "INSERT INTO subjects (kind, heading, identity) VALUES (?1, ?2, ?2)",
            rusqlite::params![kind.code(), format!("Autoridade {number}")],
        )
        .unwrap();
        let subject = c.last_insert_rowid();
        let agent = agent.then(|| {
            c.execute(
                "INSERT INTO agents (kind, heading, identity) VALUES (1, ?1, ?1)",
                [format!("Autoridade {number}")],
            )
            .unwrap();
            c.last_insert_rowid()
        });
        c.execute(
            "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                          projection, subject_version, agent_version)
             VALUES (?1, 'FICTIONAL', ?2, ?3, ?4, '{}', 1, 1)",
            rusqlite::params![ORIGIN, number, subject, agent],
        )
        .unwrap();
    }

    fn review(&self, rows: Vec<ProjectedRow>) -> Result<(Review, Page), String> {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let total = rows.len();
        review_recipe_page(
            &self.dir.path().join("elzevir.db"),
            self.operator.0,
            ORIGIN,
            (
                Choice::default_for(projector.targets().iter().map(String::as_str)),
                projector.targets().to_vec(),
                None,
            ),
            rows,
            Checkpoint {
                batch: "batch".to_owned(),
                selection: "batch-selection".to_owned(),
                page: Window {
                    committed: 0,
                    end: total,
                    total,
                    source_without_barcode: None,
                },
            },
            Lineage {
                kind: "source_set".to_owned(),
                member_sha256: DIGEST.to_owned(),
                recipe_sha256: projector.recipe_sha256().to_owned(),
                engine: "{}".to_owned(),
                at: "2026-12-17T12:00:00Z".to_owned(),
            },
        )
    }

    fn write(&self, page: Page) -> Result<WriteOutput, String> {
        self.store
            .submit_as(self.operator.0, WriteCommand::ImportRecipe(Box::new(page)))
            .unwrap()
            .wait()
            .map_err(|failure| format!("{failure:?}"))
    }

    fn count(&self, sql: &str) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }
}

fn heading(member: usize, row: u64) -> RefusedLink {
    RefusedLink {
        member,
        row,
        reason: LinkRefusal::Heading,
    }
}

const ACCEPTED: [&str; 6] = [
    "1",
    "Iracema",
    "Alencar, José de",
    "(FICTIONAL)P1",
    "Lendas",
    "",
];

#[test]
fn a_heading_whose_authority_is_of_another_kind_refuses_its_title() {
    let library = library();
    library.authority("P1", SubjectKind::Person, true);
    library.authority("T1", SubjectKind::Topic, false);
    library.authority("X1", SubjectKind::Person, false);

    // The author's control number names an authority with no agent.
    let mut author = ACCEPTED;
    author[0] = "2";
    author[3] = "(FICTIONAL)X1";
    // The topic's control number names a personal-name authority.
    let mut topic = ACCEPTED;
    topic[0] = "3";
    topic[5] = "(FICTIONAL)P1";
    let (review, page) = library.review(rows(&[ACCEPTED, author, topic])).unwrap();

    assert_eq!((review.counts.new, review.counts.refused), (1, 2));
    let refused: Vec<_> = review
        .refused
        .iter()
        .map(|listed| (listed.row, listed.reason, listed.link))
        .collect();
    assert_eq!(
        refused,
        [
            (3, Some(Refusal::Link), Some(heading(1, 3))),
            (4, Some(Refusal::Link), Some(heading(1, 4))),
        ]
    );
    assert!(
        library.write(page).is_err(),
        "a page with a refused title is not written"
    );
    assert_eq!(library.count("SELECT count(*) FROM instances"), 0);
}

#[test]
fn a_page_whose_headings_resolve_is_written_with_the_authority() {
    let library = library();
    library.authority("P1", SubjectKind::Person, true);
    let mut topic = ACCEPTED;
    topic[0] = "2";
    topic[5] = "";
    let (review, page) = library.review(rows(&[ACCEPTED, topic])).unwrap();
    assert_eq!((review.counts.new, review.counts.refused), (2, 0));
    assert!(matches!(
        library.write(page).unwrap(),
        WriteOutput::RecipeImported { created: 2, .. }
    ));
    assert_eq!(
        library.count(
            "SELECT count(*) FROM contributions c JOIN agents a ON a.id = c.agent_id
             WHERE a.heading = 'Autoridade P1'"
        ),
        2,
        "both titles link the authority their control number names"
    );
}
