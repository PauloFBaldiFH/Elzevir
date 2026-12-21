// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing the links on the subject member of a version 3 recipe (spec
//! `import-recipe.md`, Writing links, points 4 and 6; ADR 0019).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::export::{ExportOptions, export_marc21};
use elzevir_app::import::joint_catalog::{Checkpoint, Page as Window};
use elzevir_app::import::recipe::{
    Engine, Recipe,
    project::{ProjectedRow, Projector},
    write::{Choice, Lineage, Page, Refusal, Review},
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_marc::{Limits, MarcReader};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, review_recipe_page};
use serde_json::json;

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
                 {"position": 3, "header": "autores", "separator": "|"},
                 {"position": 4, "header": "funcoes", "separator": "|"},
                 {"position": 5, "header": "assuntos", "separator": ";"},
                 {"position": 6, "header": "local"}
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
                 "relator": {"member": 1, "column": 4}, "primary": true},
                {"role": "subject", "member": 1, "heading": 5, "kind": "topic",
                 "uncontrolled": true},
                {"role": "place", "member": 1, "heading": 6}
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
    fn review(&self, batch: &str, rows: Vec<ProjectedRow>) -> Result<(Review, Page), String> {
        let plan = recipe();
        let projector = Projector::new(&plan).unwrap();
        let total = rows.len();
        review_recipe_page(
            &self.dir.path().join("elzevir.db"),
            self.operator.0,
            "origin-a",
            (
                Choice::default_for(projector.targets().iter().map(String::as_str)),
                projector.targets().to_vec(),
                None,
            ),
            rows,
            Checkpoint {
                batch: batch.to_owned(),
                selection: format!("{batch}-selection"),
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

    fn query(&self, sql: &str) -> Vec<String> {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .prepare(sql)
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

const DOM_CASMURRO: [&str; 6] = [
    "1",
    "Dom Casmurro",
    "Assis, Machado de.|Silva, J.",
    "aut|ilustrador",
    "Romance brasileiro;Ciúme",
    "Rio de Janeiro :",
];

#[test]
fn links_are_written_and_a_second_import_reads_them_back_the_same() {
    let library = library();
    let (review, page) = library.review("first", rows(&[DOM_CASMURRO])).unwrap();
    assert_eq!(review.counts.new, 1);
    assert_eq!(review.sample[0].contributions.len(), 2);
    let tallies: Vec<_> = review
        .links
        .iter()
        .map(|tally| (tally.index, tally.links))
        .collect();
    assert_eq!(tallies, [(1, 2), (2, 2), (3, 1)], "links per mapping");
    assert!(matches!(
        library.write(page).unwrap(),
        WriteOutput::RecipeImported { created: 1, .. }
    ));

    assert_eq!(
        library.query(
            "SELECT a.heading || ' ' || coalesce(t.code, '-') || ' ' || coalesce(c.role_term, '-')
                    || ' ' || c.is_primary
             FROM contributions c JOIN agents a ON a.id = c.agent_id
             LEFT JOIN terms t ON t.id = c.role ORDER BY c.position"
        ),
        ["Assis, Machado de aut - 1", "Silva, J. - ilustrador 0"]
    );
    assert_eq!(
        library.query(
            "SELECT s.heading FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
             WHERE s.uncontrolled ORDER BY w.position"
        ),
        ["Romance brasileiro", "Ciúme"]
    );
    assert_eq!(
        library.query("SELECT place FROM instances"),
        ["Rio de Janeiro"]
    );

    let (review, _) = library.review("second", rows(&[DOM_CASMURRO])).unwrap();
    assert_eq!(
        (review.counts.new, review.counts.imported),
        (0, 1),
        "written links read back as the recipe gives them"
    );

    let mut reordered = DOM_CASMURRO;
    reordered[2] = "Silva, J.|Assis, Machado de";
    reordered[3] = "ilustrador|aut";
    reordered[5] = "Lisboa";
    let (review, _) = library.review("third", rows(&[reordered])).unwrap();
    assert_eq!(review.counts.differs, 1);
    assert_eq!(review.differs[0].properties, ["contribution", "place"]);
}

#[test]
fn a_title_with_a_refused_link_row_cannot_be_confirmed() {
    let library = library();
    let mut unpaired = DOM_CASMURRO;
    unpaired[0] = "2";
    unpaired[3] = "aut|ilustrador|edt";
    let (review, page) = library
        .review("first", rows(&[DOM_CASMURRO, unpaired]))
        .unwrap();
    assert_eq!((review.counts.new, review.counts.refused), (1, 1));
    assert_eq!(review.refused[0].reason, Some(Refusal::Link));
    let link = review.refused[0].link.unwrap();
    assert_eq!((link.member, link.row), (1, 3));
    assert!(
        library.write(page).is_err(),
        "a page with a refused title is not written"
    );
}

/// The exported record's fields with `tag`, as text: indicators, then each
/// subfield as `$` and its code and value.
fn fields(marc: &[u8], tag: &str) -> Vec<String> {
    let mut reader = MarcReader::new(marc, Limits::default());
    let record = reader.next_record().unwrap().unwrap();
    record
        .fields()
        .filter(|field| field.tag().to_string() == tag)
        .map(|field| {
            String::from_utf8_lossy(field.raw())
                .trim_end_matches('\u{1e}')
                .replace('\u{1f}', "$")
        })
        .collect()
}

#[test]
fn written_links_export_as_main_and_added_entries_subjects_and_place() {
    let library = library();
    let (_, page) = library.review("first", rows(&[DOM_CASMURRO])).unwrap();
    library.write(page).unwrap();
    let mut marc = Vec::new();
    export_marc21(&library.store, &mut marc, &ExportOptions::default()).unwrap();

    let main = fields(&marc, "100");
    assert_eq!(main.len(), 1, "{main:?}");
    assert!(main[0].contains("$aAssis, Machado de"), "{main:?}");
    assert!(main[0].contains("$4aut"), "{main:?}");
    let added = fields(&marc, "700");
    assert_eq!(added.len(), 1, "{added:?}");
    assert!(added[0].contains("$aSilva, J."), "{added:?}");
    assert!(added[0].contains("$eilustrador"), "{added:?}");
    let subjects = fields(&marc, "653");
    assert_eq!(subjects.len(), 2, "{subjects:?}");
    assert!(subjects[0].contains("$aRomance brasileiro"), "{subjects:?}");
    assert!(subjects[1].contains("$aCiúme"), "{subjects:?}");
    let publication: Vec<String> = [fields(&marc, "260"), fields(&marc, "264")].concat();
    assert_eq!(publication.len(), 1, "{publication:?}");
    assert!(
        publication[0].contains("$aRio de Janeiro"),
        "{publication:?}"
    );
}
