// SPDX-License-Identifier: GPL-3.0-or-later
//! Titles in order without their initial article, as a printed catalog has them
//! (docs/specs/catalog/title-order.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal, HubLink, InstanceChange,
    InstanceUpdate, NewInstance, NewInstanceOfWork, NewRecord, TitleCounts, TitleStart, WorkChange,
    WorkUpdate,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::listing::{FamilyHead, ListingPage, browse, browse_at, sort_key};
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf, read_turtle, records_from};
use elzevir_app::search::document_of;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

/// The schema before migration 243.
const UNDO: &str = "
    DROP INDEX hubs_by_title;
    ALTER TABLE hubs DROP COLUMN title_key;
    ALTER TABLE hubs DROP COLUMN nonsort;
    ALTER TABLE instances DROP COLUMN nonsort;
    ALTER TABLE works DROP COLUMN nonsort;
    UPDATE works SET sort_key = '';
    UPDATE hubs SET sort_key = '';
    PRAGMA user_version = 242;";

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// A title as a source record writes it: the language, the second indicator of `245`, and
/// the uniform title (`240`) with its own.
struct Source {
    language: &'static str,
    count: u8,
    title: &'static str,
    uniform: Option<(u8, &'static str)>,
}

const fn source(language: &'static str, count: u8, title: &'static str) -> Source {
    Source {
        language,
        count,
        title,
        uniform: None,
    }
}

const fn translation(
    language: &'static str,
    title: &'static str,
    count: u8,
    uniform: &'static str,
) -> Source {
    Source {
        language,
        count: b'0',
        title,
        uniform: Some((count, uniform)),
    }
}

fn data(tag: [u8; 3], indicators: [u8; 2], value: &str) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: vec![Subfield {
            code: b'a',
            value: value.as_bytes().to_vec(),
        }],
    }
}

impl Library {
    fn of(sources: &[Source]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let library = Self {
            store: open(&dir),
            dir,
        };
        library.import(sources);
        library
    }

    fn import(&self, sources: &[Source]) {
        let mut file = Vec::new();
        for source in sources {
            let mut fields = vec![data(*b"041", *b"0 ", source.language)];
            if let Some((count, title)) = source.uniform {
                fields.push(data(*b"240", [b'1', count], title));
            }
            fields.push(data(*b"245", [b'0', source.count], source.title));
            Record {
                leader: *b"00000nam a2200000 a 4500",
                fields,
            }
            .write_iso2709(&mut file)
            .unwrap();
        }
        import_marc21(file.as_slice(), &self.store, &ImportOptions::default()).unwrap();
    }

    fn run(&self, command: CatalogCommand) -> CatalogOutput {
        match self
            .store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
        {
            Ok(WriteOutput::Catalog(output)) => output,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn number(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    fn work(&self, title: &str) -> WorkId {
        WorkId(self.number(&format!("SELECT id FROM works WHERE title = '{title}'")))
    }

    fn edit_work(&self, work: WorkId, change: WorkChange) {
        let row_version = self.number(&format!(
            "SELECT row_version FROM works WHERE id = {}",
            work.0
        ));
        self.run(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
            work,
            row_version,
            changes: vec![change],
        })));
    }

    /// The titles of the listing, in its order.
    fn listed(&self) -> Vec<String> {
        titles(browse(&self.store, None).unwrap())
    }

    /// The same library with the schema of before, migrated again.
    fn migrated(self, before: &str) -> Self {
        let Self { dir, store } = self;
        store.shutdown().unwrap();
        rusqlite::Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(&format!("{before}{UNDO}"))
            .unwrap();
        Self {
            store: open(&dir),
            dir,
        }
    }
}

fn titles(page: ListingPage) -> Vec<String> {
    page.rows
        .into_iter()
        .map(|row| {
            row.hub_title
                .unwrap_or_else(|| row.works.first().unwrap().title.clone())
        })
        .collect()
}

/// A shelf in three languages, with every kind of count a source brings.
const SHELF: [Source; 12] = [
    source("por", b'2', "O cortiço"),
    // Nobody counted: the languages decide.
    source("por", b'0', "A moreninha"),
    source("eng", b'0', "The garden"),
    source("spa", b' ', "La casa de Bernarda Alba"),
    source("por", b'0', "Dom Casmurro"),
    // Counts that end inside a word, or past the title.
    source("por", b'3', "Seminário de crédito"),
    source("por", b'9', "Os sertões"),
    // Another language's article is a word.
    source("eng", b'0', "O pioneers!"),
    // No list for the language: the count is all there is.
    source("ita", b'3', "Il nome della rosa"),
    source("ita", b'0', "Il gattopardo"),
    source("por", b'0', "\"Uma\" vida"),
    source("por", b'0', "Aves do Brasil"),
];

/// [`SHELF`] as a printed catalog has it.
const PRINTED: [&str; 12] = [
    "Aves do Brasil",
    "La casa de Bernarda Alba",
    "O cortiço",
    "Dom Casmurro",
    "The garden",
    "Il gattopardo",
    "A moreninha",
    "Il nome della rosa",
    "O pioneers!",
    "Seminário de crédito",
    "Os sertões",
    "\"Uma\" vida",
];

#[test]
fn three_languages_stand_as_in_a_printed_catalog() {
    let library = Library::of(&SHELF);
    assert_eq!(library.listed(), PRINTED);
}

#[test]
fn an_older_library_is_put_in_order_by_the_migration() {
    let library = Library::of(&SHELF).migrated("");
    assert_eq!(library.listed(), PRINTED);
    assert_eq!(
        library.number("SELECT nonsort FROM instances WHERE title = 'Il nome della rosa'"),
        3
    );
    // The count was of the title the record gave, and somebody changed the Work's since.
    let library =
        library.migrated("UPDATE works SET title = 'Il conte' WHERE title = 'Il nome della rosa';");
    assert_eq!(
        library.number("SELECT nonsort IS NULL FROM works WHERE title = 'Il conte'"),
        1
    );
}

#[test]
fn a_hub_keeps_the_count_of_its_uniform_title() {
    let shelf = [
        // The language of a translation says nothing of the original.
        translation("por", "Como gostais", b'0', "As You Like It"),
        translation("por", "O jardim", b'4', "The garden"),
        // The original itself, so its language is the title's.
        translation("por", "O cortiço : romance", b'0', "O cortiço"),
    ];
    let library = Library::of(&shelf);
    let ordered = ["As You Like It", "O cortiço", "The garden"];
    assert_eq!(library.listed(), ordered);
    // Another Work that joins the Hub does not move it.
    library.import(&[translation("eng", "The slum", b'0', "O cortiço")]);
    assert_eq!(library.number("SELECT count(*) FROM hubs"), 3);
    assert_eq!(library.listed(), ordered);
    assert_eq!(library.migrated("").listed(), ordered);
}

#[test]
fn finding_a_hub_still_reads_the_whole_title() {
    let library = Library::of(&[
        translation("por", "O cortiço", b'2', "O cortiço"),
        translation("por", "Cortiço", b'0', "Cortiço"),
        translation("spa", "El conventillo", b'0', "O Cortiço."),
    ]);
    assert_eq!(library.number("SELECT count(*) FROM hubs"), 2);
    assert_eq!(library.listed(), ["O cortiço", "Cortiço"]);
}

#[test]
fn an_edit_puts_the_title_in_order_again() {
    let library = Library::of(&[
        source("ita", b'3', "Il nome della rosa"),
        source("por", b'0', "Memorial"),
        source("por", b'0', "The garden"),
    ]);
    assert_eq!(
        library.listed(),
        ["Memorial", "Il nome della rosa", "The garden"]
    );
    // The count was of the old title.
    let rose = library.work("Il nome della rosa");
    library.edit_work(rose, WorkChange::Title("Il conte".to_owned()));
    assert_eq!(library.listed(), ["Il conte", "Memorial", "The garden"]);
    // The language was wrong, and with it the article.
    let garden = library.work("The garden");
    library.edit_work(garden, WorkChange::Languages(vec!["eng".to_owned()]));
    assert_eq!(library.listed(), ["The garden", "Il conte", "Memorial"]);
}

#[test]
fn the_title_of_an_instance_forgets_its_count_when_it_changes() {
    let library = Library::of(&[source("ita", b'3', "Il nome della rosa")]);
    let count = "SELECT coalesce(nonsort, -1) FROM instances";
    assert_eq!(library.number(count), 3);
    let instance = InstanceId(library.number("SELECT id FROM instances"));
    library.run(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
        instance,
        row_version: library.number("SELECT row_version FROM instances"),
        changes: vec![InstanceChange::Title("Il conte".to_owned())],
    })));
    assert_eq!(library.number(count), -1);
}

#[test]
fn the_listing_starts_at_a_family_by_its_number() {
    let library = Library::of(&SHELF);
    let from = |head| titles(browse_at(&library.store, head).unwrap());
    assert_eq!(
        from(FamilyHead::Work(library.work("Il nome della rosa"))),
        PRINTED[7..]
    );
    // It is not there any more: the listing from the start.
    assert_eq!(from(FamilyHead::Work(WorkId(999))), PRINTED);
    assert_eq!(from(FamilyHead::Hub(HubId(1))), PRINTED);
}

/// The `bf:Title` counts of the Work and of the Instance, in that order, and the second
/// indicator of the `245`.
fn exported(library: &Library, title: &str) -> (Vec<Option<u8>>, char) {
    let instance = InstanceId(library.number(&format!(
        "SELECT i.id FROM instances i JOIN works w ON w.id = i.work_id WHERE w.title = '{title}'"
    )));
    let base = IriBase::new("https://biblioteca.example/bibframe");
    let text = export_rdf(&library.store, instance, RdfFormat::Turtle, &base)
        .unwrap()
        .unwrap();
    let read = records_from(&read_turtle(&text).unwrap(), &base);
    let counts = read.first().unwrap().record.instance.nonsort;
    let marc = export_record(
        &library.store,
        instance,
        RecordFormat::Marc21,
        &Limits::default(),
    )
    .unwrap()
    .unwrap();
    let marc = Record::from_ref(&RecordRef::parse(&marc, &Limits::default()).unwrap());
    let indicator = marc
        .fields
        .iter()
        .find_map(|field| match field {
            Field::Data {
                tag, indicators, ..
            } if tag.as_bytes() == b"245" => Some(char::from(indicators[1])),
            _ => None,
        })
        .unwrap();
    (vec![counts.work, counts.instance], indicator)
}

#[test]
fn the_export_says_how_many_characters_a_list_ignores() {
    let library = Library::of(&SHELF);
    let given = |count| vec![count, count];
    // The record of the source goes out as it came in; RDF says what the lists do.
    assert_eq!(exported(&library, "O cortiço"), (given(Some(2)), '2'));
    assert_eq!(exported(&library, "The garden"), (given(Some(4)), '0'));
    assert_eq!(
        exported(&library, "Seminário de crédito"),
        (given(None), '3')
    );
    assert_eq!(exported(&library, "Dom Casmurro"), (given(None), '0'));
    // An edited title is counted again, by the articles of its language.
    let edit = |from: &str, to: &str| {
        let instance = library.number(&format!("SELECT id FROM instances WHERE title = '{from}'"));
        library.run(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: InstanceId(instance),
            row_version: library.number(&format!(
                "SELECT row_version FROM instances WHERE id = {instance}"
            )),
            changes: vec![InstanceChange::Title(to.to_owned())],
        })));
    };
    edit("Dom Casmurro", "Um dom");
    assert_eq!(
        exported(&library, "Dom Casmurro"),
        (vec![None, Some(3)], '3')
    );
    edit("O cortiço", "Cortiço");
    assert_eq!(exported(&library, "O cortiço"), (vec![Some(2), None], '0'));
}

#[test]
fn the_index_takes_the_key_of_the_store() {
    let library = Library::of(&SHELF);
    let key = |title: &str| {
        let instance = library.number(&format!("SELECT id FROM instances WHERE title = '{title}'"));
        let view = library
            .store
            .instance(InstanceId(instance))
            .unwrap()
            .unwrap();
        document_of(&view, &[]).title_key
    };
    assert_eq!(key("O cortiço"), "cortico");
    assert_eq!(key("Il nome della rosa"), "nome della rosa");
    assert_eq!(key("O pioneers!"), sort_key("O pioneers!"));
}

#[test]
fn a_cataloguer_says_the_word_the_title_is_put_in_order_by() {
    let library = Library::of(&[
        source("spa", b'0', "Los Angeles"),
        source("spa", b'0', "Buenos Aires"),
        source("spa", b'0', "Montevideo"),
    ]);
    assert_eq!(
        library.listed(),
        ["Los Angeles", "Buenos Aires", "Montevideo"]
    );
    let city = library.work("Los Angeles");
    library.edit_work(city, WorkChange::TitleOrder(TitleStart::After(0)));
    assert_eq!(
        library.listed(),
        ["Buenos Aires", "Los Angeles", "Montevideo"]
    );
    // The Instance has the same title, so both exports say it of the two.
    let zero = (vec![Some(0), Some(0)], '0');
    assert_eq!(exported(&library, "Los Angeles"), zero);
    library.edit_work(city, WorkChange::TitleOrder(TitleStart::Automatic));
    assert_eq!(
        library.listed(),
        ["Los Angeles", "Buenos Aires", "Montevideo"]
    );
    assert_eq!(
        exported(&library, "Los Angeles").0,
        [Some(4), Some(4)],
        "the articles of the language again"
    );
    // A count the source did not have is written in the `245`.
    let other = library.work("Buenos Aires");
    library.edit_work(other, WorkChange::TitleOrder(TitleStart::After(7)));
    assert_eq!(exported(&library, "Buenos Aires").1, '7');
    assert_eq!(library.listed()[0], "Buenos Aires");
}

/// A record without a MARC21 source says its counts itself: a copied form, an RDF document
/// and a table whose titles mark the article bring them so.
#[test]
fn a_record_without_a_source_keeps_the_counts_it_brings() {
    let record = |title: &str, count| NewRecord {
        work_title: title.to_owned(),
        hub: Some(HubLink::Titled(title.to_owned())),
        instance: NewInstance {
            title: title.to_owned(),
            nonsort: TitleCounts {
                work: count,
                hub: count,
                instance: count,
            },
            ..NewInstance::default()
        },
        ..NewRecord::default()
    };
    let library = Library::of(&[source("por", b'0', "Navios")]);
    for (title, count) in [("O mito", Some(2)), ("O zelador", None)] {
        library.run(CatalogCommand::AddRecord(Box::new(record(title, count))));
    }
    assert_eq!(library.listed(), ["O mito", "Navios", "O zelador"]);
    let said = |table: &str| {
        library.number(&format!(
            "SELECT coalesce(nonsort, -1) FROM {table} WHERE title = 'O mito'"
        ))
    };
    assert_eq!(["works", "hubs", "instances"].map(said), [2, 2, 2]);

    // Another edition of a stored Work, too.
    library.run(CatalogCommand::AddInstance(Box::new(NewInstanceOfWork {
        work: library.work("O zelador"),
        instance: record("O mito", Some(2)).instance,
        source: None,
    })));
    let editions = "SELECT count(*) FROM instances WHERE title = 'O mito' AND nonsort = 2";
    assert_eq!(library.number(editions), 2);
}

#[test]
fn a_family_moves_with_the_word_chosen_for_a_work_of_the_same_title() {
    let library = Library::of(&[translation("por", "A de Aurora", b'0', "A de Aurora")]);
    let work = library.work("A de Aurora");
    let key = "SELECT count(*) FROM hubs WHERE sort_key LIKE 'a de%'";
    assert_eq!(library.number(key), 0);
    library.edit_work(work, WorkChange::TitleOrder(TitleStart::After(0)));
    assert_eq!(library.number(key), 1);
    library.edit_work(work, WorkChange::TitleOrder(TitleStart::Automatic));
    assert_eq!(library.number(key), 0);
}

#[test]
fn a_word_the_title_does_not_have_is_refused_and_nothing_is_stored() {
    let library = Library::of(&[source("por", b'0', "O cortiço")]);
    let work = library.work("O cortiço");
    let command = CatalogCommand::UpdateWork(Box::new(WorkUpdate {
        work,
        row_version: library.number("SELECT row_version FROM works"),
        changes: vec![
            WorkChange::Title("Pomar".to_owned()),
            WorkChange::TitleOrder(TitleStart::After(2)),
        ],
    }));
    let refused = library
        .store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait();
    assert!(
        matches!(
            refused,
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(
                CatalogRefusal::NotAWordOfTheTitle(2)
            )))
        ),
        "{refused:?}"
    );
    assert_eq!(library.listed(), ["O cortiço"]);
}
