// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing a recipe's patron member in reviewed pages (ADR 0020; spec
//! `import-recipe.md`, "Writing patrons", points 6 to 10). Every patron
//! here is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::joint_catalog::{Checkpoint, Page as Window};
use elzevir_app::import::recipe::patron_rows::{
    PatronProjector, PatronReason, PatronRow, ProjectedPatron,
};
use elzevir_app::import::recipe::patron_write::{PatronPage, PatronPageCounts, PatronPageReview};
use elzevir_app::import::recipe::rehearse::FirstRefused;
use elzevir_app::import::recipe::{Engine, PatronRecipe};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, review_recipe_patron_page};
use serde_json::json;

const OPERATOR: i64 = 7;
const CATALOGUER: i64 = 8;
const ORIGIN: &str = "set-ficticio";

struct Library {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    store: ElzevirStore,
    setup: rusqlite::Connection,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let setup = rusqlite::Connection::open(&path).unwrap();
    setup
        .execute_batch(
            "INSERT INTO branches(id,name) VALUES(1,'Biblioteca');
             INSERT INTO patron_categories(id,name,enrolment_months) VALUES(2,'Leitor',12),(3,'Infantil',12);
             INSERT INTO staff_accounts(id,login,password_hash) VALUES(7,'operador','disabled'),(8,'catalogador','disabled');
             INSERT INTO staff_permissions(staff_id,permission) VALUES
               (7,'edit_patrons'),(7,'staff_interface'),(8,'cataloguing'),(8,'staff_interface');",
        )
        .unwrap();
    Library {
        _dir: dir,
        path,
        store,
        setup,
    }
}

fn recipe() -> PatronRecipe {
    let headers = ["matricula", "cartao", "nome", "cpf", "tipo"];
    let document = json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [{
            "sha256": "a".repeat(64), "reader": "columns-csv", "primary_key": [1],
            "columns": headers.iter().enumerate()
                .map(|(index, header)| json!({"position": index + 1, "header": header, "trim": true}))
                .collect::<Vec<_>>()
        }]},
        "mapping": {"patrons": {
            "member": 1,
            "agency": "cadastro-ficticio",
            "branch": 1,
            "category": {"column": 5, "map": {"A": 2, "I": 3, "Z": 9}},
            "enrolled": "2026-01-01",
            "columns": [
                {"position": 1, "target": "ignore"},
                {"position": 2, "target": "cardnumber"},
                {"position": 3, "target": "surname"},
                {"position": 4, "target": "cpf"},
                {"position": 5, "target": "category"}
            ]
        }}
    });
    PatronRecipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap()
}

/// The page's patrons and its blank rows, numbered from row 2.
fn page(lines: &[[&str; 5]]) -> (Vec<ProjectedPatron>, u64) {
    let recipe = recipe();
    let projector = PatronProjector::new(
        &recipe.mapping.patrons,
        recipe.source.members.first().unwrap(),
    )
    .unwrap();
    let mut patrons = Vec::new();
    let mut blank = 0;
    for (cells, row) in lines.iter().zip(2..) {
        let cells: Vec<String> = cells.iter().map(|&cell| cell.to_owned()).collect();
        match projector.project(row, &cells) {
            PatronRow::Patron(patron) => patrons.push(*patron),
            PatronRow::Blank => blank += 1,
            PatronRow::Refused(reason) => panic!("row {row} refused for {reason:?}"),
        }
    }
    (patrons, blank)
}

fn checkpoint(batch: &str, end: usize) -> Checkpoint {
    Checkpoint {
        batch: format!("{batch}#patrons"),
        selection: format!("{batch}-selection"),
        page: Window {
            committed: 0,
            end,
            total: end,
            source_without_barcode: None,
        },
    }
}

impl Library {
    fn review(
        &self,
        actor: i64,
        mixed: bool,
        batch: &str,
        lines: &[[&str; 5]],
    ) -> Result<(PatronPageReview, PatronPage), String> {
        let (rows, blank) = page(lines);
        review_recipe_patron_page(
            &self.path,
            actor,
            (ORIGIN, "cadastro-ficticio", mixed),
            rows,
            (blank, checkpoint(batch, lines.len())),
        )
    }

    fn write(&self, page: PatronPage) -> Result<WriteOutput, String> {
        self.store
            .submit_as(OPERATOR, WriteCommand::ImportRecipePatrons(Box::new(page)))
            .unwrap()
            .wait()
            .map_err(|error| format!("{error:?}"))
    }

    fn count(&self, sql: &str) -> i64 {
        self.setup.query_row(sql, [], |row| row.get(0)).unwrap()
    }
}

const FIRST: [[&str; 5]; 4] = [
    ["001", "C-100", "Lima Ficticia", "111.444.777-35", "A"],
    ["002", "C-101", "Souza Inventada", "", "I"],
    ["", "", "", "", ""],
    ["003", "C-102", "Prado Exemplo", "", "Z"],
];

#[test]
fn a_page_writes_its_new_patrons_and_skips_refused_rows() {
    let library = library();
    let (review, page) = library.review(OPERATOR, false, "lote", &FIRST).unwrap();
    assert_eq!(
        review.counts,
        PatronPageCounts {
            blank: 1,
            new: 2,
            matched: 0,
            differs: 0,
            refused: 1,
        }
    );
    assert_eq!(
        review.refused,
        [FirstRefused {
            row: 5,
            reason: PatronReason::Category
        }]
    );
    assert_eq!(
        library.write(page).unwrap(),
        WriteOutput::RecipePatronsImported { created: 2 }
    );
    assert_eq!(library.count("SELECT count(*) FROM patrons"), 2);
    assert_eq!(
        library.count(
            "SELECT count(*) FROM patron_origins WHERE origin='set-ficticio' AND agency='cadastro-ficticio'"
        ),
        2
    );
    assert_eq!(
        library.count("SELECT committed FROM import_catalog_cursors WHERE batch='lote#patrons'"),
        4
    );
    // Neither a name nor a card number reaches the audit log.
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_log WHERE command LIKE '%Ficticia%' OR command LIKE '%C-100%'"
        ),
        0
    );
}

#[test]
fn a_second_set_matches_differs_and_meets_held_card_numbers() {
    let library = library();
    let (_, page) = library.review(OPERATOR, false, "lote", &FIRST).unwrap();
    library.write(page).unwrap();
    let again = [
        ["001", "C-100", "Lima Ficticia", "111.444.777-35", "A"],
        ["002", "C-101", "Souza Mudada", "", "I"],
        ["004", "C-100", "Teles Ficcao", "", "A"],
        ["005", "C-110", "Rocha Modelo", "111.444.777-35", "A"],
    ];
    let (review, page) = library.review(OPERATOR, false, "outro", &again).unwrap();
    assert_eq!(
        review.counts,
        PatronPageCounts {
            blank: 0,
            new: 0,
            matched: 1,
            differs: 1,
            refused: 2,
        }
    );
    assert_eq!(
        review.refused,
        [
            FirstRefused {
                row: 4,
                reason: PatronReason::CardnumberTaken
            },
            FirstRefused {
                row: 5,
                reason: PatronReason::CpfTaken
            }
        ]
    );
    // A page with nothing new still advances, and overwrites nothing.
    assert_eq!(
        library.write(page).unwrap(),
        WriteOutput::RecipePatronsImported { created: 0 }
    );
    assert_eq!(
        library.count("SELECT count(*) FROM patrons WHERE surname='Souza Inventada'"),
        1
    );
    assert_eq!(
        library.count("SELECT committed FROM import_catalog_cursors WHERE batch='outro#patrons'"),
        4
    );
}

#[test]
fn a_page_that_changed_after_its_review_writes_nothing() {
    let library = library();
    let (_, page) = library.review(OPERATOR, false, "lote", &FIRST).unwrap();
    library
        .setup
        .execute(
            "UPDATE patron_categories SET row_version=row_version+1, name='Leitora' WHERE id=2",
            [],
        )
        .unwrap();
    library
        .setup
        .execute("DELETE FROM patron_categories WHERE id=3", [])
        .unwrap();
    assert!(library.write(page).is_err());
    assert_eq!(library.count("SELECT count(*) FROM patrons"), 0);
    assert_eq!(
        library.count("SELECT count(*) FROM import_catalog_cursors"),
        0
    );
    // A page reviewed against an older cursor is refused too.
    let (_, page) = library.review(OPERATOR, false, "lote", &FIRST).unwrap();
    library.write(page.clone()).unwrap();
    assert!(library.write(page).is_err());
    assert!(library.review(OPERATOR, false, "lote", &FIRST).is_err());
}

#[test]
fn only_an_operator_with_the_patrons_permission_reads_the_page() {
    let library = library();
    let refused = library
        .review(CATALOGUER, false, "lote", &FIRST)
        .unwrap_err();
    assert_eq!(refused, "inaccessible batch");
    // A mixed set needs cataloguing, patrons and circulation.
    assert!(library.review(OPERATOR, true, "lote", &FIRST).is_err());
    library
        .setup
        .execute_batch("INSERT INTO staff_permissions VALUES (7,'cataloguing'),(7,'operate_desk');")
        .unwrap();
    let (review, page) = library.review(OPERATOR, true, "lote", &FIRST).unwrap();
    assert_eq!(review.counts.new, 2);
    library
        .setup
        .execute(
            "DELETE FROM staff_permissions WHERE staff_id=7 AND permission='operate_desk'",
            [],
        )
        .unwrap();
    assert!(library.write(page).is_err());
    assert_eq!(library.count("SELECT count(*) FROM patrons"), 0);
}
