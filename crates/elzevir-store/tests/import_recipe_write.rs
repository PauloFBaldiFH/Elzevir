// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing a recipe to the catalog in reviewed pages (ADR 0016; spec
//! `import-recipe.md`, Writing a recipe).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::joint_catalog::{Checkpoint, Page as Window};
use elzevir_app::import::recipe::{
    Column, Decision, Engine, Format, Mapping, Member, Reader, Recipe, Source, VERSION,
    project::{ProjectedRow, Projector},
    write::{Change, Choice, Lineage, OnMatch, Page, Review},
};
use elzevir_app::import::register::{ImportCommand, ImportStep};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BatchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, review_recipe_page};

const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    operator: StaffId,
}

fn staff(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions
                .iter()
                .copied()
                .chain([Permission::StaffInterface])
                .collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let operator = staff(
        &store,
        "operator",
        &[
            Permission::Cataloguing,
            Permission::EditPatrons,
            Permission::OperateDesk,
        ],
    );
    Library {
        dir,
        store,
        operator,
    }
}

fn recipe() -> Recipe {
    let header = ["id", "titulo", "isbn"];
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION,
        engine: Engine::current(),
        source: Source {
            members: vec![Member {
                sha256: DIGEST.to_owned(),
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
            }],
        },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: ["preserve", "Work.title", "Instance.catalog.isbn"]
                .iter()
                .enumerate()
                .map(|(index, target)| Decision {
                    position: index + 1,
                    target: (*target).to_owned(),
                })
                .collect(),
            items: None,
            links: None,
            patrons: None,
        },
    }
}

fn rows(plan: &Recipe, lines: &[&str]) -> Vec<ProjectedRow> {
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

fn checkpoint(batch: &str, committed: usize, end: usize, total: usize) -> Checkpoint {
    Checkpoint {
        batch: batch.to_owned(),
        selection: format!("{batch}-selection"),
        page: Window {
            committed,
            end,
            total,
            source_without_barcode: None,
        },
    }
}

fn lineage() -> Lineage {
    Lineage {
        kind: "source_set".to_owned(),
        member_sha256: DIGEST.to_owned(),
        recipe_sha256: "b".repeat(64),
        engine: "{}".to_owned(),
        at: "2026-12-17T12:00:00Z".to_owned(),
    }
}

impl Library {
    fn review(
        &self,
        actor: StaffId,
        origin: &str,
        choice: Choice,
        rows: Vec<ProjectedRow>,
        window: Checkpoint,
    ) -> Result<(Review, Page), String> {
        let targets = Projector::new(&recipe()).unwrap().targets().to_vec();
        review_recipe_page(
            &self.dir.path().join("elzevir.db"),
            actor.0,
            origin,
            (choice, targets, None),
            rows,
            window,
            lineage(),
        )
    }

    fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// Each numbered import and what it keeps (undoing-an-import.md, items 2 and 7).
    fn imports(&self) -> Vec<String> {
        self.db()
            .prepare(
                "SELECT b.id || ': ' || b.changed || ' of ' || b.asked
                        || iif(b.finished_at IS NULL, ', going on, ', ', ended, ')
                        || sum(r.created) || ' created, ' || sum(NOT r.created) || ' noted'
                 FROM operation_batches b JOIN import_batch_rows r ON r.batch_id = b.id
                 GROUP BY b.id ORDER BY b.id",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn write(&self, page: Page) -> Result<WriteOutput, String> {
        self.store
            .submit_as(self.operator.0, WriteCommand::ImportRecipe(Box::new(page)))
            .unwrap()
            .wait()
            .map_err(|failure| format!("{failure:?}"))
    }
}

fn keep() -> Choice {
    Choice::default_for(["Work.title", "Instance.catalog.isbn"])
}

const BOOKS: [&str; 2] = ["1,Dom Casmurro,9780306406157", "2,Iracema,9781234567897"];

#[test]
fn a_page_creates_records_and_a_second_import_finds_them() {
    let library = library();
    let plan = recipe();
    let (review, page) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("first", 0, 2, 2),
        )
        .unwrap();
    assert_eq!(review.counts.new, 2);
    assert_eq!(review.sample.len(), 2);
    assert_eq!(
        library.write(page).unwrap(),
        WriteOutput::RecipeImported {
            created: 2,
            bound: 2,
            items_created: 0,
            items_bound: 0,
        }
    );

    let again = library.review(
        library.operator,
        "origin-a",
        keep(),
        rows(&plan, &BOOKS),
        checkpoint("first", 0, 2, 2),
    );
    assert!(again.is_err(), "the cursor already passed this page");

    let (review, _) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("second", 0, 2, 2),
        )
        .unwrap();
    assert_eq!(
        (review.counts.new, review.counts.imported),
        (0, 2),
        "a written record reads back with the same values"
    );

    let (review, _) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &["1,Dom Casmurro (2. ed.),9780306406157"]),
            checkpoint("third", 0, 1, 1),
        )
        .unwrap();
    assert_eq!(review.counts.differs, 1);
    assert_eq!(review.differs[0].properties, ["Work.title"]);
    assert_eq!(
        review.differs[0].change,
        Some(Change::ChangedInSource),
        "the row now reads differently from when it was imported"
    );

    let lineage: Vec<(String, String)> = library
        .db()
        .prepare(
            "SELECT o.name, coalesce(s.label, s.literal) FROM statements s
             JOIN ontology_names o ON o.id = s.property
             WHERE o.name IN ('generationProcess', 'generationDate', 'identifiedBy')
               AND s.parent IS NOT NULL
             ORDER BY s.subject_id, s.id",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let first: Vec<_> = lineage.iter().take(3).cloned().collect();
    assert_eq!(
        first,
        [
            (
                "generationProcess".to_owned(),
                "Elzevir import {}".to_owned()
            ),
            (
                "generationDate".to_owned(),
                "2026-12-17T12:00:00Z".to_owned()
            ),
            ("identifiedBy".to_owned(), r#"[["id","1"]]"#.to_owned()),
        ],
        "each created Instance names how and from which row it was made"
    );
    assert_eq!(lineage.len(), 6);
}

/// Undoes import 2, whose two records go back in the first slice and which ends in the second.
fn undo_second_import(library: &Library) {
    let undo = ImportCommand::Undo {
        batch: BatchId(2),
        at: jiff::Timestamp::UNIX_EPOCH,
    };
    for finished in [false, true] {
        let command = WriteCommand::Catalog(CatalogCommand::Import(undo.clone()));
        let answer = library.store.submit(command).unwrap().wait().unwrap();
        let WriteOutput::Catalog(CatalogOutput::Import(ImportStep::Undone(slice))) = answer else {
            panic!("{answer:?}")
        };
        let back = if finished { 0 } else { 2 };
        assert_eq!((slice.back.len(), slice.finished), (back, finished));
    }
}

#[test]
fn another_origin_matches_by_isbn_and_keeps_the_stored_record() {
    let library = library();
    let plan = recipe();
    let (_, page) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("first", 0, 2, 2),
        )
        .unwrap();
    library.write(page).unwrap();

    let (review, page) = library
        .review(
            library.operator,
            "origin-b",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("other", 0, 2, 2),
        )
        .unwrap();
    assert_eq!(review.counts.matched, 2);
    assert_eq!(
        library.write(page).unwrap(),
        WriteOutput::RecipeImported {
            created: 0,
            bound: 2,
            items_created: 0,
            items_bound: 0,
        }
    );
    let (review, _) = library
        .review(
            library.operator,
            "origin-b",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("check", 0, 2, 2),
        )
        .unwrap();
    assert_eq!(review.counts.imported, 2);
    assert_eq!(
        library.imports().last().map(String::as_str),
        Some("2: 2 of 2, ended, 0 created, 2 noted"),
        "giving a stored record the number it has there is what this import did"
    );

    // Undone, the records stay and only their numbers there go (undoing-an-import.md, item 21).
    undo_second_import(&library);
    let (review, _) = library
        .review(
            library.operator,
            "origin-b",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("again", 0, 2, 2),
        )
        .unwrap();
    assert_eq!(review.counts.matched, 2);

    let create = Choice {
        on_match: OnMatch::Create,
        ..keep()
    };
    let (_, page) = library
        .review(
            library.operator,
            "origin-c",
            create,
            rows(&plan, &BOOKS[..1]),
            checkpoint("copy", 0, 1, 1),
        )
        .unwrap();
    assert_eq!(
        library.write(page).unwrap(),
        WriteOutput::RecipeImported {
            created: 1,
            bound: 1,
            items_created: 0,
            items_bound: 0,
        }
    );
    let (review, _) = library
        .review(
            library.operator,
            "origin-d",
            keep(),
            rows(&plan, &BOOKS[..1]),
            checkpoint("ambiguous", 0, 1, 1),
        )
        .unwrap();
    assert_eq!(review.counts.refused, 1);
    assert_eq!(review.refused[0].row, 2);
}

/// A recipe leaves rows out, so a page goes past more rows than it writes.
#[test]
fn a_page_goes_past_the_rows_that_are_left_out() {
    let library = library();
    let plan = recipe();
    let review = |rows, window| library.review(library.operator, "origin-a", keep(), rows, window);
    let titles = rows(
        &plan,
        &[
            BOOKS[0],
            "2,Ubirajara,",
            "3,Senhora,",
            BOOKS[1],
            "5,Lucíola,",
        ],
    );
    let of = |places: &[usize]| places.iter().map(|at| titles[*at].clone()).collect();

    // Rows 1, 2 and 4 write nothing; the second page has only such rows.
    let (found, page) = review(of(&[0, 3]), checkpoint("gaps", 0, 4, 6)).unwrap();
    assert_eq!(found.counts.new, 2);
    library.write(page).unwrap();
    let (found, page) = review(Vec::new(), checkpoint("gaps", 4, 5, 6)).unwrap();
    assert_eq!(found.counts.new, 0);
    library.write(page).unwrap();
    let cursor: i64 = library
        .db()
        .query_row("SELECT committed FROM import_catalog_cursors", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(cursor, 5);

    // A row of another page, one out of order and a page without rows are refused.
    assert!(review(of(&[0]), checkpoint("gaps", 5, 6, 6)).is_err());
    assert!(review(of(&[3, 0]), checkpoint("other", 0, 6, 6)).is_err());
    assert!(review(of(&[4]), checkpoint("other", 0, 4, 6)).is_err());
    assert!(review(Vec::new(), checkpoint("other", 0, 0, 6)).is_err());
}

#[test]
fn a_stale_page_or_a_refused_row_writes_nothing() {
    let library = library();
    let plan = recipe();
    let (_, stale) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("first", 0, 2, 2),
        )
        .unwrap();
    let (_, other) = library
        .review(
            library.operator,
            "origin-z",
            keep(),
            rows(&plan, &BOOKS[1..]),
            checkpoint("other", 0, 1, 1),
        )
        .unwrap();
    library.write(other).unwrap();
    assert!(
        library.write(stale).is_err(),
        "a record created since the review changes the evidence"
    );
    let (review, page) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("first", 0, 2, 2),
        )
        .unwrap();
    assert_eq!((review.counts.new, review.counts.matched), (1, 1));
    library.write(page).unwrap();
}

#[test]
fn only_staff_who_may_inventory_sources_review_or_write() {
    let library = library();
    let cataloguer = staff(&library.store, "cataloguer", &[Permission::Cataloguing]);
    let plan = recipe();
    assert!(
        library
            .review(
                cataloguer,
                "origin-a",
                keep(),
                rows(&plan, &BOOKS),
                checkpoint("first", 0, 2, 2),
            )
            .is_err()
    );
    let (_, page) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("first", 0, 2, 2),
        )
        .unwrap();
    let refused = library
        .store
        .submit_as(cataloguer.0, WriteCommand::ImportRecipe(Box::new(page)))
        .unwrap()
        .wait();
    assert!(refused.is_err());
}

/// One activity per cursor, ended by the last page, with a source row for
/// every created or bound record (spec `import-recipe.md`, Keeping preserved
/// cells and lineage, points 1 and 2).
#[test]
fn each_page_keeps_its_source_rows_under_one_activity() {
    let library = library();
    // Each row keeps the number it has in the source.
    let plan = recipe();
    let all = rows(&plan, &BOOKS);
    for (committed, end) in [(0, 1), (1, 2)] {
        let (_, page) = library
            .review(
                library.operator,
                "origin-a",
                keep(),
                all[committed..end].to_vec(),
                checkpoint("first", committed, end, 2),
            )
            .unwrap();
        library.write(page).unwrap();
        let ended: Option<String> = library
            .db()
            .query_row("SELECT ended_at FROM import_activities", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(ended.is_some(), end == 2, "only the last page ends it");
    }
    assert_eq!(library.imports(), ["1: 2 of 2, ended, 4 created, 0 noted"]);

    let db = library.db();
    let (activities, staff): (i64, Option<i64>) = db
        .query_row(
            "SELECT count(*), max(staff_id) FROM import_activities",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((activities, staff), (1, Some(library.operator.0)));
    let kept: Vec<(String, String)> = db
        .prepare("SELECT external_id, preserved FROM import_source_rows ORDER BY external_id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        kept,
        [
            (r#"[["id","1"]]"#.to_owned(), r#"[["id","1"]]"#.to_owned()),
            (r#"[["id","2"]]"#.to_owned(), r#"[["id","2"]]"#.to_owned()),
        ]
    );
    let digests: i64 = db
        .query_row(
            "SELECT count(*) FROM import_source_rows WHERE length(row_sha256) = 64",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(digests, 2);

    let (_, page) = library
        .review(
            library.operator,
            "origin-b",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("bound", 0, 2, 2),
        )
        .unwrap();
    library.write(page).unwrap();
    let (activities, rows_kept): (i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM import_activities),
                    (SELECT count(*) FROM import_source_rows WHERE origin = 'origin-b')",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (activities, rows_kept),
        (2, 2),
        "bound rows keep their source"
    );

    let (_, page) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS),
            checkpoint("again", 0, 2, 2),
        )
        .unwrap();
    library.write(page).unwrap();
    let activities: i64 = db
        .query_row("SELECT count(*) FROM import_activities", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(activities, 2, "an activity that kept no row is removed");
}

#[test]
fn the_import_origin_panel_reads_each_source_row_with_its_import() {
    use elzevir_app::history::{HistoryReader, ImportOrigin};
    use elzevir_domain::catalog::InstanceId;
    let library = library();
    let plan = recipe();
    let (_, page) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS[..1]),
            checkpoint("first", 0, 1, 1),
        )
        .unwrap();
    library.write(page).unwrap();
    let instance: i64 = library
        .db()
        .query_row("SELECT instance_id FROM import_source_rows", [], |row| {
            row.get(0)
        })
        .unwrap();

    let origin = library
        .store
        .import_origin(InstanceId(instance), 64)
        .unwrap();
    assert_eq!(
        origin,
        [ImportOrigin {
            at: "2026-12-17T12:00:00Z".to_owned(),
            staff: Some("operator".to_owned()),
            origin: "origin-a".to_owned(),
            identity: vec![["id".to_owned(), "1".to_owned()]],
            preserved: vec![["id".to_owned(), "1".to_owned()]],
        }]
    );
    assert!(
        library
            .store
            .import_origin(InstanceId(instance + 1000), 64)
            .unwrap()
            .is_empty(),
        "an Instance no import wrote has no source rows"
    );
    assert!(
        library
            .store
            .import_origin(InstanceId(instance), 0)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn staff_exports_write_preserved_cells_and_lineage_and_public_ones_leave_them_out() {
    use elzevir_app::export::{
        Addressed, ExportOptions, RecordFormat, export_marc21, export_record, marc_record,
        preserved_cells,
    };
    use elzevir_app::import::{ImportOptions, import_marc21};
    use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
    use elzevir_domain::catalog::InstanceId;
    use elzevir_marc::{Limits, Record, RecordRef};
    let library = library();
    let plan = recipe();
    let (_, page) = library
        .review(
            library.operator,
            "origin-a",
            keep(),
            rows(&plan, &BOOKS[..1]),
            checkpoint("first", 0, 1, 1),
        )
        .unwrap();
    library.write(page).unwrap();
    let instance = InstanceId(
        library
            .db()
            .query_row("SELECT instance_id FROM import_source_rows", [], |row| {
                row.get(0)
            })
            .unwrap(),
    );
    let limits = Limits::default();
    let read = |bytes: &[u8]| Record::from_ref(&RecordRef::parse(bytes, &limits).unwrap());
    let kept = vec![["id".to_owned(), "1".to_owned()]];

    // The staff's MARC21 ends with one 887 per preserved cell.
    let staff = export_record(&library.store, instance, RecordFormat::Marc21, &limits)
        .unwrap()
        .unwrap();
    let record = read(&staff);
    assert_eq!(
        record.fields.last().map(|field| *field.tag().as_bytes()),
        Some(*b"887")
    );
    assert_eq!(preserved_cells(&record), kept);
    // The lineage writes no MARC21 field and leaves Leader/18 as a new record has it.
    assert_eq!(record.leader.get(18), Some(&b'i'));
    let tags: Vec<[u8; 3]> = record.fields.iter().map(|f| *f.tag().as_bytes()).collect();
    assert_eq!(tags, [*b"008", *b"020", *b"245", *b"887"]);
    let xml = export_record(&library.store, instance, RecordFormat::MarcXml, &limits)
        .unwrap()
        .unwrap();
    let xml = String::from_utf8(xml).unwrap();
    assert!(xml.contains("tag=\"887\"") && xml.contains("elzevir-import"));
    // UNIMARC has no 887; a reader who may not catalogue and the public readings get none.
    let unimarc = export_record(&library.store, instance, RecordFormat::Unimarc, &limits)
        .unwrap()
        .unwrap();
    assert!(!String::from_utf8_lossy(&unimarc).contains("elzevir-import"));
    let hidden = Addressed::new(&library.store, None).without_preserved();
    let hidden = export_record(&hidden, instance, RecordFormat::Marc21, &limits)
        .unwrap()
        .unwrap();
    assert!(preserved_cells(&read(&hidden)).is_empty());
    let public = marc_record(&library.store, instance, &limits)
        .unwrap()
        .unwrap();
    assert!(preserved_cells(&public).is_empty());

    // The staff's RDF writes the lineage the page recorded.
    let base = IriBase::new("https://library.example");
    let turtle = export_rdf(&library.store, instance, RdfFormat::Turtle, &base)
        .unwrap()
        .unwrap();
    for part in [
        "generationProcess",
        "Elzevir import",
        "derivedFrom",
        "tabular.key",
    ] {
        assert!(turtle.contains(part), "{part} in {turtle}");
    }

    // Imported elsewhere, the record keeps its 887 and exports it once again.
    let mut file = Vec::new();
    export_marc21(&library.store, &mut file, &ExportOptions::default()).unwrap();
    let other = tempfile::tempdir().unwrap();
    let elsewhere = ElzevirStore::open(
        &other.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(file.as_slice(), &elsewhere, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 1, "{report:?}");
    let mut again = Vec::new();
    export_marc21(&elsewhere, &mut again, &ExportOptions::default()).unwrap();
    assert_eq!(preserved_cells(&read(&again)), kept);
    assert_eq!(read(&again).fields, read(&file).fields);
    elsewhere.shutdown().unwrap();
}

/// Titles that share an ISBN, next to each other and far apart, with others and one that has
/// none.
const REPEATED: [&str; 9] = [
    "1,Dom Casmurro,9780306406157",
    "2,Iracema,9781234567897",
    "3,Dom Casmurro (2),9780306406157",
    "4,Sem ISBN,",
    "5,Helena,9788535902778",
    "6,Iracema (2),9781234567897",
    "7,Dom Casmurro (3),9780306406157",
    "8,Dom Casmurro (4),9780306406157",
    "9,Sem ISBN,",
];

/// Writes [`REPEATED`] in pages of `size` and returns, for each row, the title of its record.
fn written_in_pages(library: &Library, size: usize, choice: Choice) -> Vec<String> {
    let all = rows(&recipe(), &REPEATED);
    for (page, part) in all.chunks(size).enumerate() {
        let from = page * size;
        let window = checkpoint("repeated", from, from + part.len(), all.len());
        let (review, page) = library
            .review(library.operator, "origin-a", choice, part.to_vec(), window)
            .unwrap();
        assert_eq!(review.counts.refused, 0, "pages of {size}");
        library.write(page).unwrap();
    }
    library
        .db()
        .prepare(
            "SELECT k.external_id || ' ' || i.title FROM import_identities k
             JOIN instances i ON i.id = k.instance_id
             WHERE k.entity = 'instance' ORDER BY k.external_id",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// ADR 0048, item 4: where a page ends changes nothing.
#[test]
fn rows_that_share_an_isbn_give_the_same_catalog_whatever_the_page() {
    let instances = |library: &Library| -> i64 {
        library
            .db()
            .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
            .unwrap()
    };
    let first = |row: &str, title: &str| format!(r#"[["id","{row}"]] {title}"#);
    for size in [1, 4, 9] {
        let library = library();
        assert_eq!(
            written_in_pages(&library, size, keep()),
            [
                first("1", "Dom Casmurro"),
                first("2", "Iracema"),
                first("3", "Dom Casmurro"),
                first("4", "Sem ISBN"),
                first("5", "Helena"),
                first("6", "Iracema"),
                first("7", "Dom Casmurro"),
                first("8", "Dom Casmurro"),
                first("9", "Sem ISBN"),
            ],
            "pages of {size}"
        );
        assert_eq!(instances(&library), 5, "pages of {size}");

        // Undone, the shared records go with the numbers of every row.
        loop {
            let undo = CatalogCommand::Import(ImportCommand::Undo {
                batch: BatchId(1),
                at: jiff::Timestamp::UNIX_EPOCH,
            });
            let answer = library.store.submit(WriteCommand::Catalog(undo)).unwrap();
            match answer.wait().unwrap() {
                WriteOutput::Catalog(CatalogOutput::Import(ImportStep::Undone(slice))) => {
                    assert!(slice.left.is_empty(), "pages of {size}");
                    if slice.finished {
                        break;
                    }
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(instances(&library), 0, "pages of {size}");
    }
}

/// ADR 0048, item 4: asked for a record for each row, repeated identifiers stop nothing.
#[test]
fn a_record_for_each_row_is_not_refused_for_what_the_import_itself_wrote() {
    let create = Choice {
        on_match: OnMatch::Create,
        ..keep()
    };
    for size in [1, 3, 9] {
        let library = library();
        let titles = written_in_pages(&library, size, create);
        let expected: Vec<String> = REPEATED
            .iter()
            .map(|line| {
                let mut cells = line.split(',');
                let id = cells.next().unwrap();
                format!(r#"[["id","{id}"]] {}"#, cells.next().unwrap())
            })
            .collect();
        assert_eq!(titles, expected, "pages of {size}");
    }
}
