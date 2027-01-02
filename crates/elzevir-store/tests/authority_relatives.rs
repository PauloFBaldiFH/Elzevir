// SPDX-License-Identifier: GPL-3.0-or-later
//! The broader, narrower and related terms of an authority, from Koha's records to the
//! search, on the real store (docs/specs/catalog/authorities.md, items 74 to 80). Every
//! term is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::fmt::Write as _;

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_own_relations::{AuthorityRelating, HeadedAuthority};
use elzevir_app::authority_relatives::Relative;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AgentChange, CatalogCommand, CatalogOutput, CatalogReader, NewInstance, NewRecord, NewSubject,
    RecordItems, SubjectUpdate,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::authority::koha::{
    KohaAuthorityBatch, KohaAuthorityRow, koha_authorities,
};
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{InstanceId, SubjectId, SubjectKind};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// A topic of a Koha, with its `550` fields: their `$w`, their heading and their `$9`.
fn topic(authid: u64, heading: &str, links: &[(&str, &str, &str)]) -> KohaAuthorityRow {
    let field = |tag: &str, subfields: &[(char, &str)]| {
        let mut text = format!("<datafield tag=\"{tag}\" ind1=\" \" ind2=\" \">");
        for (code, value) in subfields.iter().filter(|(_, value)| !value.is_empty()) {
            write!(text, "<subfield code=\"{code}\">{value}</subfield>").unwrap();
        }
        text + "</datafield>"
    };
    let mut fields = field("150", &[('a', heading)]);
    for (control, heading, target) in links {
        fields += &field("550", &[('w', control), ('a', heading), ('9', target)]);
    }
    let xml = format!(
        "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">{authid}</controlfield>{fields}</record>"
    );
    KohaAuthorityRow {
        authid,
        xml: Some(xml.into_bytes()),
    }
}

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    /// Living beings, over animals, over birds, over parrots; birds see also feathers, and
    /// say of parrots what parrots do not say of birds.
    fn new() -> Self {
        Self::of(
            &[
                topic(1, "Seres vivos", &[]),
                topic(2, "Animais", &[("g", "Seres vivos", "1")]),
                topic(
                    3,
                    "Aves",
                    &[
                        ("gnnn", "Animais", "2"),
                        ("", "Penas", "4"),
                        ("h", "Papagaios", "5"),
                        ("a", "Passaros", "6"),
                    ],
                ),
                topic(4, "Penas", &[]),
                topic(5, "Papagaios", &[]),
                topic(6, "Passaros", &[]),
            ],
            // The earlier heading stays in the original.
            (4, 1),
        )
    }

    /// The records of `rows`, with how many links are brought and left.
    fn of(rows: &[KohaAuthorityRow], links: (usize, usize)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let library = Self { _dir: dir, store };
        let plan = koha_authorities(rows, Some("XX-Lib"));
        assert_eq!((plan.see_also.len(), plan.see_also_left), links);
        let origin = "koha-dump".to_owned();
        for batch in [
            KohaAuthorityBatch::Records {
                origin: origin.clone(),
                units: plan.units,
            },
            KohaAuthorityBatch::SeeAlso {
                origin,
                links: plan.see_also,
            },
        ] {
            library.submit(WriteCommand::MigrateKohaAuthorities(Box::new(batch)));
        }
        library
    }

    fn submit(&self, command: WriteCommand) -> WriteOutput {
        self.store.submit(command).unwrap().wait().unwrap()
    }

    fn number(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    fn subject(&self, heading: &str) -> SubjectId {
        SubjectId(self.number(&format!(
            "SELECT id FROM subjects WHERE heading = '{heading}'"
        )))
    }

    /// A book about `heading`.
    fn book(&self, heading: &str) -> InstanceId {
        let title = format!("Livro de {heading}");
        let record = NewRecord {
            work_title: title.clone(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: vec![NewSubject {
                kind: SubjectKind::Topic,
                heading: heading.to_owned(),
                thesaurus: None,
                uncontrolled: false,
                subdivisions: Vec::new(),
                name_parts: Vec::new(),
                identifiers: Vec::new(),
                authority: Some(self.subject(heading)),
            }],
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title,
                ..NewInstance::default()
            },
        };
        match self.submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        )))) {
            WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) => instance,
            other => panic!("{other:?}"),
        }
    }

    fn search_related(&self, on: bool) {
        let choice = ChoiceKey::RelatedTermsInSearch;
        let row_version = self.store.rows().unwrap().version(choice);
        self.submit(WriteCommand::CirculationSettings(
            CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::Boolean(on),
                row_version,
                reason: None,
            },
        ));
    }

    /// How many times the records were queued for the index.
    fn queued(&self) -> i64 {
        self.number("SELECT count(*) FROM effect_outbox WHERE kind = 'catalog.reindex_instance'")
    }

    fn found_by(&self, book: InstanceId) -> Vec<String> {
        self.store.instance(book).unwrap().unwrap().subject_variants
    }
}

fn headings(relatives: &[Relative]) -> Vec<&str> {
    relatives.iter().map(|one| one.heading.as_str()).collect()
}

#[test]
fn an_authority_leads_up_down_and_aside() {
    let library = Library::new();
    let of = |heading| {
        library
            .store
            .relatives(LinkedAuthority::Subject(library.subject(heading)))
            .unwrap()
    };
    let birds = of("Aves");
    assert_eq!(headings(&birds.broader), ["Animais"]);
    assert_eq!(headings(&birds.narrower), ["Papagaios"]);
    assert_eq!(headings(&birds.related), ["Penas"]);
    let ways: Vec<Vec<&str>> = birds.paths.iter().map(|way| headings(way)).collect();
    assert_eq!(ways, [["Seres vivos", "Animais"]]);

    // Said by the other record alone.
    let animals = of("Animais");
    assert_eq!(headings(&animals.narrower), ["Aves"]);
    let parrots = of("Papagaios");
    assert_eq!(headings(&parrots.broader), ["Aves"]);
    assert_eq!(
        headings(&parrots.paths[0]),
        ["Seres vivos", "Animais", "Aves"]
    );
    // A "see also" goes one way.
    assert!(of("Penas").is_empty());
}

#[test]
fn a_circle_of_terms_is_followed_once() {
    let library = Library::of(
        &[
            topic(1, "Ovo", &[("g", "Galinha", "2")]),
            topic(2, "Galinha", &[("g", "Ovo", "1")]),
        ],
        (2, 0),
    );
    let egg = library
        .store
        .relatives(LinkedAuthority::Subject(library.subject("Ovo")))
        .unwrap();
    assert_eq!(headings(&egg.broader), ["Galinha"]);
    assert_eq!(headings(&egg.narrower), ["Galinha"]);
    assert_eq!(egg.paths.len(), 1);
    assert_eq!(headings(&egg.paths[0]), ["Galinha"]);
}

#[test]
fn what_does_not_fit_is_said() {
    let narrower: Vec<String> = (0..=200).map(|n| format!("Termo {n:03}")).collect();
    let rows = |count: usize| {
        let mut rows = vec![topic(1, "Tudo", &[])];
        rows.extend(
            (2..)
                .zip(narrower.iter().take(count))
                .map(|(authid, heading)| topic(authid, heading, &[("g", "Tudo", "1")])),
        );
        rows
    };
    for (count, more) in [(200, false), (201, true)] {
        let library = Library::of(&rows(count), (count, 0));
        let subject = LinkedAuthority::Subject(library.subject("Tudo"));
        let found = library.store.relatives(subject).unwrap();
        assert_eq!((found.narrower.len(), found.more), (200, more));
    }
}

#[test]
fn a_search_finds_by_where_the_subject_leads_only_while_the_library_wants() {
    let library = Library::new();
    let book = library.book("Aves");
    let other = library.book("Penas");
    assert!(library.found_by(book).is_empty());

    let before = library.queued();
    library.search_related(true);
    assert_eq!(library.queued(), before + 1, "only the book that leads");
    assert_eq!(library.found_by(book), ["Animais", "Papagaios", "Penas"]);
    assert!(library.found_by(other).is_empty());

    // The term it leads to has another name: the book is found by that one.
    let animals = library.subject("Animais");
    let version = library.store.subject(animals).unwrap().unwrap().version;
    let before = library.queued();
    library.submit(WriteCommand::Catalog(CatalogCommand::UpdateSubject(
        Box::new(SubjectUpdate {
            subject: animals,
            row_version: version,
            changes: vec![AgentChange::Heading("Bichos".to_owned())],
            works: None,
        }),
    )));
    assert_eq!(library.queued(), before + 1);
    assert_eq!(library.found_by(book), ["Bichos", "Papagaios", "Penas"]);

    library.search_related(false);
    assert!(library.found_by(book).is_empty());
}

/// What the library relates goes with what the records do (items 118 to 123).
#[test]
fn a_relation_written_here_leads_as_those_of_the_records_do() {
    let library = Library::new();
    let book = library.book("Passaros");
    let (birds, little) = (library.subject("Aves"), library.subject("Passaros"));
    let relate = |one: SubjectId, relation, other: SubjectId| {
        let headed = |id: SubjectId| HeadedAuthority {
            authority: LinkedAuthority::Subject(id),
            heading: library.store.subject(id).unwrap().unwrap().heading,
        };
        let relating = AuthorityRelating {
            one: headed(one),
            version: library.store.subject(one).unwrap().unwrap().version,
            relation,
            other: headed(other),
            remove: false,
        };
        library
            .store
            .submit(WriteCommand::Catalog(CatalogCommand::RelateAuthorities(
                Box::new(relating),
            )))
            .unwrap()
            .wait()
    };
    library.search_related(true);
    let before = library.queued();
    relate(little, AuthorityRelation::Broader, birds).unwrap();
    assert!(library.queued() > before);
    assert_eq!(library.found_by(book), ["Aves"]);

    let relatives = |id| {
        let authority = LinkedAuthority::Subject(id);
        library.store.relatives(authority).unwrap()
    };
    let above = relatives(little);
    assert_eq!(headings(&above.broader), ["Aves"]);
    let ways: Vec<_> = above.paths.iter().map(|way| headings(way)).collect();
    assert_eq!(ways, [["Seres vivos", "Animais", "Aves"]]);
    assert_eq!(
        headings(&relatives(birds).narrower),
        ["Papagaios", "Passaros"]
    );
    // The page tells the two apart, and the way through the records closes a circle too.
    let shown = library
        .store
        .authority_relations(LinkedAuthority::Subject(birds))
        .unwrap();
    let own: Vec<&str> = shown
        .iter()
        .filter(|relation| relation.own)
        .map(|relation| relation.other.heading.as_str())
        .collect();
    assert_eq!(own, ["Passaros"]);
    let living = library.subject("Seres vivos");
    assert!(relate(living, AuthorityRelation::Broader, little).is_err());
    assert!(relate(birds, AuthorityRelation::Related, library.subject("Penas")).is_err());
}
