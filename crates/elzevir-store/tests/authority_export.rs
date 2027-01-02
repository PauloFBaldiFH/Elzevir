// SPDX-License-Identifier: GPL-3.0-or-later
//! The authority file out of one library and into another, on the real store
//! (docs/specs/catalog/authority-export.md). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_app::author_facts::FactKind;
use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_duplicates::groups;
use elzevir_app::authority_export::{
    AuthorityExportOptions, AuthorityExportReport, AuthorityFormat, AuthorityPosition,
    AuthorityRecordSource, AuthoritySelection, DEFAULT_AGENCY, StoredAuthority, export_authorities,
};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_own_relations::{AuthorityRelating, HeadedAuthority};
use elzevir_app::authority_page::{AuthorityDescription, AuthorityNote, AuthorityText};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, AuthorityLink, CatalogCommand, CatalogOutput, NamePart,
    NewContribution, NewInstance, NewRecord, NewSubject, RecordItems, SubjectUpdate,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::authority::koha::{
    KohaAuthorityBatch, KohaAuthorityRow, koha_authorities,
};
use elzevir_app::import::authority::{self, Plan};
use elzevir_app::import::{ImportOptions, import_marcxml};
use elzevir_app::rdf::{IriBase, MADSRDF, Node, Object, RdfFormat, read_turtle};
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, NamePartKind, SubjectId, SubjectKind,
};
use elzevir_marc::{Field, Limits, Record, RecordRef};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

mod authority_export_koha;

const EDITOR: i64 = 2;

/// A library of its own, empty, with one cataloguer.
struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO staff_accounts(id,login,password_hash) VALUES(2,'editor','disabled');
                 INSERT INTO staff_permissions VALUES(2,'cataloguing'),(2,'staff_interface');",
            )
            .unwrap();
        Self { dir, store }
    }

    fn submit(&self, command: WriteCommand) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        self.store.submit_as(EDITOR, command).unwrap().wait()
    }

    fn number(&self, sql: &str) -> i64 {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    fn id(&self, table: &str, heading: &str) -> i64 {
        self.number(&format!(
            "SELECT id FROM {table} WHERE heading = '{heading}'"
        ))
    }

    /// Imports an authority file as the screen does: a review, then its confirmation.
    fn import(&self, origin: &str, reader: &str, bytes: &[u8]) -> Result<(), String> {
        let plan = format!(
            r#"{{"version":1,"source_sha256":"{}",{reader}}}"#,
            authority::digest(bytes)
        );
        let document = authority::document(bytes.to_vec(), Plan::parse(plan.as_bytes())?)?;
        let review = self
            .store
            .readers()
            .review_authorities(EDITOR, origin, &document)?;
        self.submit(WriteCommand::ImportAuthorities(Box::new(
            authority::Command {
                origin: origin.into(),
                document,
                stamp: review.stamp,
            },
        )))
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    fn koha(&self, rows: &[KohaAuthorityRow]) {
        let plan = koha_authorities(rows, Some("XX-Lib"));
        assert!(plan.left.is_empty(), "{:?}", plan.left);
        for batch in [
            KohaAuthorityBatch::Records {
                origin: "koha".into(),
                units: plan.units.clone(),
            },
            KohaAuthorityBatch::SeeAlso {
                origin: "koha".into(),
                links: plan.see_also.clone(),
            },
        ] {
            self.submit(WriteCommand::MigrateKohaAuthorities(Box::new(batch)))
                .unwrap();
        }
    }

    fn add(&self, contributions: Vec<NewContribution>, subjects: Vec<NewSubject>) {
        let record = NewRecord {
            work_title: "Obra".into(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions,
            subjects,
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Obra".into(),
                ..NewInstance::default()
            },
        };
        self.submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap();
    }

    fn rename_agent(&self, old: &str, new: &str) {
        let agent = self.id("agents", old);
        let out = self
            .submit(WriteCommand::Catalog(CatalogCommand::UpdateAgent(
                Box::new(AgentUpdate {
                    agent: AgentId(agent),
                    row_version: self
                        .number(&format!("SELECT row_version FROM agents WHERE id={agent}")),
                    changes: vec![AgentChange::Heading(new.into())],
                    works: None,
                }),
            )))
            .unwrap();
        assert!(matches!(
            out,
            WriteOutput::Catalog(CatalogOutput::AgentUpdated { .. })
        ));
    }

    fn export(&self, format: AuthorityFormat) -> (Vec<u8>, AuthorityExportReport) {
        self.export_with(format, &[], 1024)
    }

    fn export_with(
        &self,
        format: AuthorityFormat,
        kinds: &[SubjectKind],
        batch: usize,
    ) -> (Vec<u8>, AuthorityExportReport) {
        let mut out = Vec::new();
        let options = AuthorityExportOptions {
            selection: AuthoritySelection {
                kinds: kinds.to_vec(),
                agency: DEFAULT_AGENCY.into(),
            },
            only: None,
            format,
            today: date(2026, 12, 21),
            batch: NonZeroUsize::new(batch).unwrap(),
        };
        let report = export_authorities(&self.store, &mut out, &options).unwrap();
        (out, report)
    }

    /// The records of the ISO 2709 export, each as its lines.
    fn records(&self) -> Vec<String> {
        let (bytes, report) = self.export(AuthorityFormat::Iso2709);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        lines(&bytes)
    }

    /// The model's side of the file: form, variants, sources and link targets.
    fn model(&self) -> Vec<StoredAuthority> {
        self.store
            .authorities_after(
                &AuthoritySelection {
                    kinds: Vec::new(),
                    agency: DEFAULT_AGENCY.into(),
                },
                None,
                NonZeroUsize::new(10_000).unwrap(),
            )
            .unwrap()
    }
}

/// Each record of an ISO 2709 file as `TAG ii$aValue` lines, without leader and `008`.
fn lines(bytes: &[u8]) -> Vec<String> {
    let mut rest = bytes;
    let mut records = Vec::new();
    while !rest.is_empty() {
        let end = rest.iter().position(|b| *b == 0x1d).unwrap() + 1;
        let record = Record::from_ref(&RecordRef::parse(&rest[..end], &Limits::default()).unwrap());
        rest = &rest[end..];
        let mut text = Vec::new();
        for field in &record.fields {
            let tag = String::from_utf8_lossy(field.tag().as_bytes()).into_owned();
            match field {
                Field::Control { .. } if tag == "008" => {}
                Field::Control { value, .. } => {
                    text.push(format!("{tag} {}", String::from_utf8_lossy(value)));
                }
                Field::Data { subfields, .. } => {
                    let subfields: Vec<String> = subfields
                        .iter()
                        .map(|s| {
                            let value = String::from_utf8_lossy(&s.value);
                            format!("${} {value}", char::from(s.code))
                        })
                        .collect();
                    text.push(format!("{tag} {}", subfields.join(" ")));
                }
            }
        }
        records.push(text.join("\n"));
    }
    records
}

fn person(heading: &str) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.into(),
        role: Some("aut".into()),
        role_term: None,
        primary: true,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn subject(kind: SubjectKind, heading: &str, thesaurus: Option<&str>) -> NewSubject {
    NewSubject {
        kind,
        heading: heading.into(),
        thesaurus: thesaurus.map(str::to_owned),
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn xml_field(tag: &str, subfields: &[(char, &str)]) -> String {
    let subfields: Vec<String> = subfields
        .iter()
        .map(|(code, value)| format!("<subfield code=\"{code}\">{value}</subfield>"))
        .collect();
    let subfields = subfields.concat();
    let second = if tag.ends_with("30") { '0' } else { ' ' };
    format!("<datafield tag=\"{tag}\" ind1=\"1\" ind2=\"{second}\">{subfields}</datafield>")
}

fn xml_record(number: &str, agency: &str, fields: &[String]) -> String {
    format!(
        "<record><leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">{number}</controlfield>\
         <controlfield tag=\"003\">{agency}</controlfield>{}</record>",
        fields.concat()
    )
}

fn collection(records: &[String]) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <collection xmlns=\"http://www.loc.gov/MARC21/slim\">{}</collection>",
        records.concat()
    )
    .into_bytes()
}

fn koha_row(authid: u64, fields: &[String]) -> KohaAuthorityRow {
    KohaAuthorityRow {
        authid,
        xml: Some(
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <record xmlns=\"http://www.loc.gov/MARC21/slim\">\
                 <leader>00000nz  a2200000n  4500</leader>\
                 <controlfield tag=\"001\">{authid}</controlfield>{}</record>",
                fields.concat()
            )
            .into_bytes(),
        ),
    }
}

/// A library with the three kinds of authority: Koha's records, a file's, and those
/// cataloguing made, some of them renamed and merged since.
fn furnished() -> Library {
    let library = Library::new();
    library.koha(&[
        koha_row(
            4,
            &[
                xml_field("100", &[('a', "Nogueira, Iara,"), ('d', "1950-")]),
                xml_field("400", &[('w', "nne"), ('a', "Nogueira, I.")]),
                xml_field("500", &[('a', "Prado, Tomé"), ('9', "9")]),
                xml_field("510", &[('w', "g"), ('a', "Grêmio"), ('9', "12")]),
                xml_field("550", &[('a', "Sem registro"), ('9', "77")]),
                xml_field("670", &[('a', "Diário fictício, 2020")]),
                xml_field("678", &[('a', "Poeta")]),
            ],
        ),
        koha_row(9, &[xml_field("100", &[('a', "Prado, Tomé")])]),
        koha_row(12, &[xml_field("110", &[('a', "Grêmio")])]),
    ]);
    library
        .import(
            "file",
            r#""reader":"marcxml""#,
            &collection(&[
                xml_record(
                    "t1",
                    "ORG",
                    &[
                        xml_field("040", &[('a', "ORG"), ('f', "lcsh")]),
                        xml_field("150", &[('a', "Leitura"), ('x', "Ensino"), ('z', "Brasil")]),
                        xml_field("450", &[('a', "Ensino da leitura")]),
                        xml_field("551", &[('a', "Brasil"), ('0', "(ORG)t2")]),
                    ],
                ),
                xml_record("t2", "ORG", &[xml_field("151", &[('a', "Brasil")])]),
                xml_record("t3", "ORG", &[xml_field("130", &[('a', "Bíblia")])]),
            ]),
        )
        .unwrap();
    let mut author = person("Sá, Rui, 1960-");
    author.name_parts = vec![NamePart {
        kind: NamePartKind::Date,
        start: 9,
    }];
    author.identifiers = vec![AuthorityLink {
        kind: AuthorityLinkKind::RealWorldObject,
        value: "https://example.org/entity/Q1".into(),
    }];
    let mut about = subject(SubjectKind::Person, "Sá, Rui, 1960-", Some("lcsh"));
    about.name_parts.clone_from(&author.name_parts);
    about.identifiers.clone_from(&author.identifiers);
    let mut geographic = subject(SubjectKind::Topic, "Poesia -- Bahia", None);
    geographic.subdivisions = vec![SubjectKind::Place];
    let mut free = subject(SubjectKind::Topic, "termo livre", None);
    free.uncontrolled = true;
    library.add(
        vec![author, person("Sá, R."), person("Alves, Lia")],
        vec![about, geographic, free],
    );
    library
}

#[test]
fn the_file_goes_into_an_empty_library_and_comes_out_the_same() {
    let first = furnished();
    // Changes made here: a rename of a linked record, and a merge.
    first.rename_agent("Prado, Tomé", "Prado, Tomé do");
    let (from, into) = (
        first.id("agents", "Sá, R."),
        first.id("agents", "Sá, Rui, 1960-"),
    );
    let version = |id| first.number(&format!("SELECT row_version FROM agents WHERE id={id}"));
    first
        .submit(WriteCommand::Catalog(CatalogCommand::MergeAuthorities(
            Box::new(AuthorityMerge {
                pair: MergedPair::Agents {
                    from: AgentId(from),
                    into: AgentId(into),
                },
                from_version: version(from),
                into_version: version(into),
            }),
        )))
        .unwrap();

    for (format, reader) in [
        (AuthorityFormat::Iso2709, r#""reader":"iso""#),
        (AuthorityFormat::MarcXml, r#""reader":"marcxml""#),
    ] {
        let (file, report) = first.export(format.clone());
        assert!(report.failures.is_empty());
        assert_eq!(report.written, 9);
        let second = Library::new();
        second.import("elzevir", reader, &file).unwrap();
        assert_eq!(second.number("SELECT count(*) FROM authority_nodes"), 9);

        // The same authorities, variant forms, sources and links in the model…
        let compared = |authority: &StoredAuthority| {
            let heading = |form: &NewSubject| {
                (
                    form.kind,
                    form.heading.clone(),
                    form.subdivisions.clone(),
                    form.name_parts.clone(),
                )
            };
            (
                authority.key.clone(),
                heading(&authority.form),
                authority.form.thesaurus.clone(),
                authority
                    .variants
                    .iter()
                    .map(|v| (v.kind, v.heading.clone()))
                    .collect::<Vec<_>>(),
                authority
                    .links
                    .iter()
                    .map(|l| (l.target.clone(), heading(&l.form)))
                    .collect::<Vec<_>>(),
                authority.sources.clone(),
            )
        };
        let (before, after) = (first.model(), second.model());
        assert_eq!(
            before.iter().map(compared).collect::<Vec<_>>(),
            after.iter().map(compared).collect::<Vec<_>>()
        );
        // … and, from there, the same file, byte by byte.
        assert_eq!(second.export(format).0, file);
    }
}

/// What the library wrote of an imported person, of one of its own and of a topic.
fn write_notes(library: &Library) {
    let note = |kind, text: &str| AuthorityNote {
        kind,
        text: text.to_owned(),
    };
    let agent = |name| LinkedAuthority::Agent(AgentId(library.id("agents", name)));
    let topic = LinkedAuthority::Subject(SubjectId(library.id("subjects", "Poesia -- Bahia")));
    for (authority, variant, notes) in [
        (
            agent("Nogueira, Iara, 1950-"),
            "Nogueira, Iarinha",
            vec![note(AuthorityNoteKind::Staff, "Conferir a data")],
        ),
        (
            agent("Alves, Lia"),
            "Alves, L.",
            vec![
                note(AuthorityNoteKind::Source, "Capa do livro fictício"),
                note(AuthorityNoteKind::Biography, "Escreveu para crianças."),
                note(AuthorityNoteKind::Fact(FactKind::Occupation), "Escritora"),
                note(
                    AuthorityNoteKind::Fact(FactKind::BirthPlace),
                    "Vila Fictícia",
                ),
            ],
        ),
        (
            topic,
            "Poemas baianos",
            vec![note(AuthorityNoteKind::Scope, "Só os do estado.")],
        ),
    ] {
        let version = library.store.authority_page(authority).unwrap();
        library
            .submit(WriteCommand::Catalog(CatalogCommand::DescribeAuthority(
                Box::new(AuthorityDescription {
                    authority,
                    version: version.unwrap().version,
                    heading: None,
                    text: AuthorityText {
                        variants: vec![variant.to_owned()],
                        notes,
                    },
                }),
            )))
            .unwrap();
    }
}

/// The notes written here go in the file and come back (authorities.md, items 115 and 116),
/// and an imported record keeps what it came with.
#[test]
fn what_the_library_wrote_goes_out_beside_the_record_and_comes_back() {
    let library = furnished();
    let before = library.records();
    write_notes(&library);
    let after = library.records();
    // The record's own fields are all there, as received.
    for line in before[0].lines() {
        assert!(after[0].lines().any(|kept| kept == line), "{line}");
    }
    assert!(
        after[0].contains("400 $a Nogueira, Iarinha"),
        "{}",
        after[0]
    );
    assert!(after[0].contains("667 $a Conferir a data"), "{}", after[0]);
    let lia = after
        .iter()
        .find(|record| record.contains("100 $a Alves, Lia"))
        .unwrap();
    for line in [
        "400 $a Alves, L.",
        "670 $a Capa do livro fictício",
        "678 $a Escreveu para crianças.",
        "374 $a Escritora",
        "370 $a Vila Fictícia",
    ] {
        assert!(lia.contains(line), "{line} in {lia}");
    }

    for (format, reader) in [
        (AuthorityFormat::Iso2709, r#""reader":"iso""#),
        (AuthorityFormat::MarcXml, r#""reader":"marcxml""#),
    ] {
        let (file, report) = library.export(format.clone());
        assert!(report.failures.is_empty());
        let second = Library::new();
        second.import("elzevir", reader, &file).unwrap();
        assert_eq!(second.export(format).0, file);
        // There it is the record that says it.
        let id = second.id("agents", "Alves, Lia");
        let authority = LinkedAuthority::Agent(AgentId(id));
        let page = second.store.authority_page(authority).unwrap();
        let record = page.unwrap().record.unwrap();
        assert_eq!(record.variants, ["Alves, L."]);
        assert_eq!(record.notes.len(), 4, "{:?}", record.notes);
    }
}

/// A relation written here is in the two records, the imported one and the one made here,
/// and comes back (authorities.md, item 124).
#[test]
fn a_relation_written_here_goes_out_in_both_records_and_comes_back() {
    let library = furnished();
    let agent = |name: &str| LinkedAuthority::Agent(AgentId(library.id("agents", name)));
    let topic = LinkedAuthority::Subject(SubjectId(library.id("subjects", "Poesia -- Bahia")));
    let imported = agent("Prado, Tomé");
    let headed = |authority, heading: &str| HeadedAuthority {
        authority,
        heading: heading.to_owned(),
    };
    for (one, relation, other) in [
        (topic, AuthorityRelation::Related, imported),
        (imported, AuthorityRelation::Broader, agent("Alves, Lia")),
    ] {
        let page = library.store.authority_page(one).unwrap();
        library
            .submit(WriteCommand::Catalog(CatalogCommand::RelateAuthorities(
                Box::new(AuthorityRelating {
                    one: headed(one, "um"),
                    version: page.unwrap().version,
                    relation,
                    other: headed(other, "outro"),
                    remove: false,
                }),
            )))
            .unwrap();
    }
    let records = library.records();
    let of = |name: &str| {
        let record = records.iter().find(|record| record.contains(name));
        record.unwrap().clone()
    };
    let prado = of("100 $a Prado, Tomé");
    assert!(
        prado.contains("500 $w g $a Alves, Lia $0 (Elzevir)agent-6"),
        "{prado}"
    );
    assert!(
        prado.contains("550 $a Poesia $z Bahia $0 (Elzevir)subject-8"),
        "{prado}"
    );
    assert!(of("100 $a Alves, Lia").contains("500 $w h $a Prado, Tomé $0 (XX-Lib)9"));
    assert!(of("150 $a Poesia").contains("500 $a Prado, Tomé $0 (XX-Lib)9"));

    let (file, report) = library.export(AuthorityFormat::Iso2709);
    assert!(report.failures.is_empty());
    let second = Library::new();
    second
        .import("elzevir", r#""reader":"iso""#, &file)
        .unwrap();
    assert_eq!(second.export(AuthorityFormat::Iso2709).0, file);
    let lia = LinkedAuthority::Agent(AgentId(second.id("agents", "Alves, Lia")));
    let relations = second.store.authority_relations(lia).unwrap();
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0].relation, AuthorityRelation::Narrower);
    assert!(!relations[0].own, "there the record says it");
}

#[test]
fn what_changed_here_is_rewritten_and_the_rest_goes_out_as_received() {
    let library = furnished();
    library.rename_agent("Prado, Tomé", "Prado, Tomé do");
    let records = library.records();
    assert_eq!(
        records[0],
        "001 4\n003 XX-Lib\n100 $a Nogueira, Iara, $d 1950-\n400 $w nne $a Nogueira, I.\n\
         500 $a Prado, Tomé do $0 (XX-Lib)9\n510 $w g $a Grêmio $0 (XX-Lib)12\n\
         550 $a Sem registro\n670 $a Diário fictício, 2020\n678 $a Poeta"
    );
    // The corrected heading keeps its old form as a variant, so the file says it too.
    assert_eq!(
        records[1],
        "001 9\n003 XX-Lib\n100 $a Prado, Tomé do\n400 $a Prado, Tomé"
    );
    // One record for the author who is also a subject, then the others made here.
    assert_eq!(
        records[6..],
        [
            "001 agent-4\n003 Elzevir\n024 $a https://example.org/entity/Q1 $1 \
             https://example.org/entity/Q1 $2 uri\n\
             040 $a Elzevir $c Elzevir $f lcsh\n100 $a Sá, Rui, $d 1960-",
            "001 agent-5\n003 Elzevir\n040 $a Elzevir $c Elzevir\n100 $a Sá, R.",
            "001 agent-6\n003 Elzevir\n040 $a Elzevir $c Elzevir\n100 $a Alves, Lia",
            "001 subject-8\n003 Elzevir\n040 $a Elzevir $c Elzevir\n150 $a Poesia $z Bahia",
        ]
    );
}

#[test]
fn a_rename_moves_the_dates_of_the_name_in_every_field() {
    let library = furnished();
    library.rename_agent("Nogueira, Iara, 1950-", "Nogueira Lima, Iara, 1950-");
    assert!(library.records()[0].contains("\n100 $a Nogueira Lima, Iara, $d 1950-\n"));
    // From the subject's side, the agent of the same record follows.
    let id = library.id("subjects", "Nogueira Lima, Iara, 1950-");
    let version = library.number(&format!("SELECT row_version FROM subjects WHERE id={id}"));
    library
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateSubject(
            Box::new(SubjectUpdate {
                subject: SubjectId(id),
                row_version: version,
                changes: vec![AgentChange::Heading("Nogueira Lima, Iara".into())],
                works: None,
            }),
        )))
        .unwrap();
    assert!(library.records()[0].contains("\n100 $a Nogueira Lima, Iara\n"));
}

/// Items 18 to 24: every authority is one resource with an IRI of its own, says what the
/// model holds, and its links lead to resources of the same file.
#[test]
fn the_rdf_holds_the_same_authorities_and_its_links_stay_inside() {
    let library = furnished();
    let base = "https://biblioteca.example/bibframe";
    let format = |syntax| AuthorityFormat::Rdf {
        syntax,
        base: IriBase::new(base),
    };
    let (bytes, report) = library.export(format(RdfFormat::Turtle));
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let nodes = read_turtle(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let model = library.model();
    let named: Vec<&Node> = nodes
        .iter()
        .filter(|node| node.iri.as_ref().is_some_and(|iri| iri.starts_with(base)))
        .collect();
    assert_eq!(named.len(), model.len());
    assert_eq!(report.written, u64::try_from(model.len()).unwrap());
    let iris: BTreeSet<&str> = named.iter().filter_map(|n| n.iri.as_deref()).collect();
    assert_eq!(iris.len(), model.len());
    for stored in &model {
        let iri = IriBase::new(base).authority(stored.entity);
        let node = named
            .iter()
            .find(|node| node.iri.as_deref() == Some(iri.as_str()))
            .unwrap();
        let of = |property: &str| {
            let property = format!("{MADSRDF}{property}");
            let values = node.properties.iter().filter(|(name, _)| *name == property);
            values.map(|(_, value)| value).collect::<Vec<_>>()
        };
        let label = |object: &Object| match object {
            Object::Literal { text, .. } => text.clone(),
            other => panic!("not a literal: {other:?}"),
        };
        assert_eq!(label(of("authoritativeLabel")[0]), stored.form.heading);
        let variants: Vec<String> = of("hasVariant")
            .iter()
            .map(|variant| {
                let variant = &variant.nodes()[0];
                let name = format!("{MADSRDF}variantLabel");
                let text = variant.properties.iter().find(|(p, _)| *p == name);
                label(&text.unwrap().1)
            })
            .collect();
        let expected: Vec<String> = stored.variants.iter().map(|v| v.heading.clone()).collect();
        assert_eq!(variants, expected);
        assert_eq!(of("hasSource").len(), stored.sources.len());
        // Each relation goes out by its own name, and only under it.
        for (relation, property) in [
            (AuthorityRelation::Related, "hasRelatedAuthority"),
            (AuthorityRelation::Broader, "hasBroaderAuthority"),
            (AuthorityRelation::Narrower, "hasNarrowerAuthority"),
        ] {
            let links = stored.links.iter().filter(|link| link.relation == relation);
            assert_eq!(of(property).len(), links.count(), "{property}");
            for link in of(property) {
                assert!(matches!(link, Object::Iri(iri) if iris.contains(iri.as_str())));
            }
        }
    }
    // An identifier that only the catalog's headings carry goes out too.
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("madsrdf:identifiesRWO <https://example.org/entity/Q1>"));
    let (xml, _) = library.export(format(RdfFormat::RdfXml));
    let xml = String::from_utf8(xml).unwrap();
    assert!(xml.starts_with("<?xml") && xml.ends_with("</rdf:RDF>\n"));
    assert_eq!(xml.matches("rdf:about=").count(), model.len());
    // A batch of two writes the same file.
    let (small, _) = library.export_with(format(RdfFormat::Turtle), &[], 2);
    assert_eq!(small, text.as_bytes());
}

/// Item 27: the authorities a search names come in its order, each once, as in the whole
/// file, whether it named the agent or the subject of a record or of a pair.
#[test]
fn a_list_of_authorities_reads_each_as_the_whole_file_does() {
    let library = furnished();
    let ids = |table: &str| -> Vec<i64> {
        let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
        let sql = format!("SELECT id FROM {table} ORDER BY id DESC");
        let mut statement = connection.prepare(&sql).unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let agents: Vec<_> = ids("agents")
        .into_iter()
        .map(|id| LinkedAuthority::Agent(AgentId(id)))
        .collect();
    // Every subject, the free term and the agents' subjects included, and one that is gone.
    let mut subjects: Vec<_> = ids("subjects")
        .into_iter()
        .map(|id| LinkedAuthority::Subject(SubjectId(id)))
        .collect();
    subjects.push(LinkedAuthority::Subject(SubjectId(9_999)));
    let selection = AuthoritySelection {
        kinds: vec![SubjectKind::Place],
        agency: DEFAULT_AGENCY.into(),
    };
    let model = library.model();
    let read = |wanted: &[LinkedAuthority]| {
        let found = library.store.authorities_of(&selection, wanted).unwrap();
        for authority in &found {
            let same = |other: &&StoredAuthority| other.position == authority.position;
            assert_eq!(model.iter().find(same), Some(authority));
        }
        found
    };
    let named = read(&agents);
    let entities: Vec<_> = named.iter().map(|found| found.entity).collect();
    assert_eq!(entities, agents);
    // The subjects reach every authority but the agents that are no subject.
    let about = read(&subjects);
    let only_agents = model.iter().filter(|stored| {
        matches!(stored.position, AuthorityPosition::Agent(_))
            && !about.iter().any(|found| found.position == stored.position)
    });
    assert_eq!(about.len() + only_agents.count(), model.len());
    assert!(about.len() < subjects.len() - 1, "the free term stays out");

    // An authority named twice, as an agent and as a subject, goes out once.
    let mut options = AuthorityExportOptions {
        selection,
        only: Some([agents, subjects].concat()),
        format: AuthorityFormat::Iso2709,
        today: date(2026, 12, 21),
        batch: NonZeroUsize::new(3).unwrap(),
    };
    let mut out = Vec::new();
    let report = export_authorities(&library.store, &mut out, &options).unwrap();
    let mut whole = library.records();
    let mut listed = lines(&out);
    assert_eq!(report.written, u64::try_from(model.len()).unwrap());
    whole.sort();
    listed.sort();
    assert_eq!(listed, whole);
    options.only = Some(Vec::new());
    let mut none = Vec::new();
    let report = export_authorities(&library.store, &mut none, &options).unwrap();
    assert_eq!((report.written, none.len()), (0, 0));
}

#[test]
fn small_batches_and_classes_read_the_same_authorities() {
    let library = furnished();
    let whole = library.export(AuthorityFormat::Iso2709).0;
    for batch in [1, 2, 7] {
        let (bytes, _) = library.export_with(AuthorityFormat::Iso2709, &[], batch);
        assert_eq!(bytes, whole, "{batch} at a time");
    }
    let mut by_class = 0;
    for kind in [
        SubjectKind::Topic,
        SubjectKind::Place,
        SubjectKind::Person,
        SubjectKind::Title,
        SubjectKind::GenreForm,
        SubjectKind::Temporal,
        SubjectKind::Organization,
        SubjectKind::Meeting,
        SubjectKind::Family,
    ] {
        let (_, report) = library.export_with(AuthorityFormat::Iso2709, &[kind], 2);
        by_class += report.written;
    }
    assert_eq!(by_class, 10);
    let (places, _) = library.export_with(AuthorityFormat::Iso2709, &[SubjectKind::Place], 1024);
    assert_eq!(lines(&places), ["001 t2\n003 ORG\n151 $a Brasil"]);
    let people = [SubjectKind::Person, SubjectKind::Organization];
    let (_, report) = library.export_with(AuthorityFormat::Iso2709, &people, 1024);
    assert_eq!(report.written, 6);
}

#[test]
fn two_installations_with_one_key_and_a_number_already_taken_stay_apart() {
    let library = Library::new();
    let file = |number: &str, agency: &str, heading: &str, link: &str| {
        collection(&[
            xml_record(
                number,
                agency,
                &[
                    xml_field("150", &[('a', heading)]),
                    xml_field("550", &[('a', "Alvo"), ('0', link)]),
                ],
            ),
            xml_record("9", agency, &[xml_field("150", &[('a', "Alvo")])]),
        ])
    };
    let xml = r#""reader":"marcxml""#;
    library
        .import("one", xml, &file("1", "ORG", "Primeiro", "(ORG)9"))
        .unwrap();
    library
        .import("two", xml, &file("1", "ORG", "Segundo", "(ORG)9"))
        .unwrap();
    // The file of another Elzevir, whose number would be this library's next one.
    library
        .import(
            "three",
            xml,
            &file("agent-1", "Elzevir", "Terceiro", "(Elzevir)9"),
        )
        .unwrap();
    library.add(vec![person("Alves, Lia")], Vec::new());
    assert_eq!(library.id("agents", "Alves, Lia"), 1);
    assert_eq!(
        library.records(),
        [
            "001 1\n003 ORG\n150 $a Primeiro\n550 $a Alvo $0 (ORG)9",
            "001 9\n003 ORG\n150 $a Alvo",
            "001 record-3\n003 Elzevir\n035 $a (ORG)1\n150 $a Segundo\n550 $a Alvo $0 (Elzevir)record-4",
            "001 record-4\n003 Elzevir\n035 $a (ORG)9\n150 $a Alvo",
            "001 agent-1\n003 Elzevir\n150 $a Terceiro\n550 $a Alvo $0 (Elzevir)9",
            "001 9\n003 Elzevir\n150 $a Alvo",
            "001 agent-1-1\n003 Elzevir\n040 $a Elzevir $c Elzevir\n100 $a Alves, Lia",
        ]
    );
    // Every key is once in the file, so it can go in whole.
    let (bytes, _) = library.export(AuthorityFormat::Iso2709);
    Library::new()
        .import("elzevir", r#""reader":"iso""#, &bytes)
        .unwrap();
}

#[test]
fn a_record_from_a_table_is_written_from_the_model() {
    let library = Library::new();
    library
        .import(
            "table",
            r#""reader":"table","encoding":"utf8","delimiter":"comma","columns":["agency",
               "external_id","kind","preferred","variant","record_identifier","related_control"]"#,
            "agency,id,kind,name,variant,record,related\n\
             ORG,1,topic,Leitura,Ler,(DLC)sh1,(ORG)2\n\
             ORG,2,topic,Escrita,,,\n"
                .as_bytes(),
        )
        .unwrap();
    assert_eq!(
        library.records(),
        [
            "001 1\n003 ORG\n035 $a (DLC)sh1\n040 $a ORG $c ORG\n150 $a Leitura\n450 $a Ler\n\
             550 $a Escrita $0 (ORG)2",
            "001 2\n003 ORG\n040 $a ORG $c ORG\n150 $a Escrita",
        ]
    );
}

#[test]
fn an_original_that_cannot_be_read_is_named_and_the_others_go_out() {
    let library = furnished();
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE authority_evidence SET original_length = 9999999
             WHERE node_id = (SELECT id FROM authority_nodes WHERE external_id = 't2')",
        )
        .unwrap();
    let (bytes, report) = library.export(AuthorityFormat::Iso2709);
    assert_eq!(report.written, 9);
    assert_eq!(lines(&bytes).len(), 9);
    let [(key, _)] = report.failures.as_slice() else {
        panic!("{:?}", report.failures);
    };
    assert_eq!((key.agency.as_str(), key.number.as_str()), ("ORG", "t2"));
    // RDF is written from the model, so it does not need the original.
    let (_, report) = library.export(AuthorityFormat::Rdf {
        syntax: RdfFormat::Turtle,
        base: IriBase::new("https://biblioteca.example/bibframe"),
    });
    assert_eq!((report.written, report.failures.len()), (10, 0));
}

/// A field with `ind1` 7, as `024` numbers with a named source have.
fn numbered(value: &str, source: &str) -> String {
    xml_field("024", &[('a', value), ('2', source)]).replace("ind1=\"1\"", "ind1=\"7\"")
}

/// The file of three records of a network: two share a number, and the third has the
/// first one's own number in a field.
fn network() -> Vec<u8> {
    let record = |number: &str, heading: &str, viaf: &str| {
        let name = xml_field("100", &[('a', heading)]);
        xml_record(number, "XX-Net", &[numbered(viaf, "viaf"), name])
    };
    collection(&[
        record("1", "Ribeiro, Lia", "10"),
        record("2", "Ribeyro, Lia", "10"),
        record("3", "Fontes, Caio", "30"),
        xml_record(
            "4",
            "XX-Net",
            &[
                xml_field("035", &[('a', "(XX-Net)3")]),
                xml_field("100", &[('a', "Fontes, C.")]),
            ],
        ),
    ])
}

/// A record of the catalog whose added entries name each address, with the headings
/// typed as `Local N`.
fn catalogued(addresses: &[&str]) -> Vec<u8> {
    let entries: Vec<String> = (1..)
        .zip(addresses)
        .map(|(n, address)| xml_field("700", &[('a', &format!("Local {n}")), ('1', address)]))
        .collect();
    format!(
        "<collection xmlns=\"http://www.loc.gov/MARC21/slim\"><record>\
         <leader>00000nam a2200000 a 4500</leader>\
         <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Obra</subfield></datafield>\
         {}</record></collection>",
        entries.concat()
    )
    .into_bytes()
}

impl Library {
    fn catalogue(&self, origin: &str, bytes: &[u8]) {
        let options = ImportOptions {
            origin: Some(origin.into()),
            ..ImportOptions::default()
        };
        import_marcxml(bytes, &self.store, &options).unwrap();
    }

    /// The headings the Works' contributions name, in order.
    fn contributors(&self) -> Vec<String> {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .prepare(
                "SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 ORDER BY c.work_id, c.position",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

#[test]
fn identifiers_of_a_record_come_in_and_go_out_in_rdf() {
    let library = Library::new();
    let file = collection(&[xml_record(
        "1",
        "XX-Net",
        &[
            numbered("49225309", "viaf"),
            xml_field("035", &[('a', "(DLC)n 1")]),
            xml_field("100", &[('a', "Ribeiro, Lia")]),
        ],
    )]);
    library
        .import("net", r#""reader":"marcxml""#, &file)
        .unwrap();
    let (bytes, _) = library.export(AuthorityFormat::Rdf {
        base: IriBase::new("https://biblioteca.example/bibframe"),
        syntax: RdfFormat::Turtle,
    });
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("http://viaf.org/viaf/49225309"), "{text}");
    assert!(text.contains("n 1"), "{text}");
    // The same file again finds the same record.
    library
        .import("net", r#""reader":"marcxml""#, &file)
        .unwrap();
    assert_eq!(library.number("SELECT count(*) FROM authority_nodes"), 1);
    assert_eq!(
        library.number("SELECT count(*) FROM authority_identifiers"),
        2
    );
}

#[test]
fn an_identifier_two_records_carry_stops_no_import_and_lists_them_as_likely_one() {
    let library = Library::new();
    library
        .import("net", r#""reader":"marcxml""#, &network())
        .unwrap();
    assert_eq!(library.number("SELECT count(*) FROM authority_nodes"), 4);
    let input = library.store.duplicate_input().unwrap();
    let agents: Vec<Vec<String>> = groups(&input)
        .into_iter()
        .filter(|group| matches!(group.members[0].authority, LinkedAuthority::Agent(_)))
        .map(|group| group.members.into_iter().map(|m| m.heading).collect())
        .collect();
    assert_eq!(
        agents,
        [
            ["Ribeiro, Lia", "Ribeyro, Lia"],
            ["Fontes, Caio", "Fontes, C."]
        ]
    );
}

#[test]
fn a_heading_takes_the_authority_its_identifier_names_when_only_one_does() {
    let addresses = ["http://viaf.org/viaf/30", "http://viaf.org/viaf/10"];
    let expected = ["Fontes, Caio", "Local 2"];
    // The authorities first, then the catalog.
    let after = Library::new();
    after
        .import("net", r#""reader":"marcxml""#, &network())
        .unwrap();
    after.catalogue("net", &catalogued(&addresses));
    assert_eq!(after.contributors(), expected);
    // The catalog first, then the authorities.
    let before = Library::new();
    before.catalogue("net", &catalogued(&addresses));
    before
        .import("net", r#""reader":"marcxml""#, &network())
        .unwrap();
    assert_eq!(before.contributors(), expected);
    // Another installation's numbers are its own.
    let other = Library::new();
    other
        .import("net", r#""reader":"marcxml""#, &network())
        .unwrap();
    other.catalogue("elsewhere", &catalogued(&addresses));
    assert_eq!(other.contributors(), ["Local 1", "Local 2"]);
}
