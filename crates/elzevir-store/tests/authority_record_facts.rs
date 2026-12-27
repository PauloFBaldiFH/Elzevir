// SPDX-License-Identifier: GPL-3.0-or-later
//! What an authority record says of its heading and of a person, from Koha's records to the
//! forms and the OPAC, on the real store (docs/specs/catalog/authorities.md, items 81 to
//! 89). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::fmt::Write as _;

use elzevir_app::author_facts::{Fact, FactKind};
use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, NewContribution, NewInstance, NewRecord, RecordItems,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::authority::koha::{
    KohaAuthorityBatch, KohaAuthorityRow, koha_authorities,
};
use elzevir_domain::catalog::{AgentId, AgentKind, InstanceId, SubjectId};
use elzevir_domain::heading_use::HeadingUse;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// A field of a record: its tag, first indicator and subfields.
type FieldOf<'a> = (&'a str, char, &'a [(char, &'a str)]);

/// A person of a Koha, with the uses its `008` says and its other fields.
fn person(authid: u64, name: &str, uses: &str, fields: &[FieldOf<'_>]) -> KohaAuthorityRow {
    let mut xml = format!(
        "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">{authid}</controlfield>\
         <controlfield tag=\"008\">200101|| aznnn{uses}           |a aaa     d</controlfield>"
    );
    let heading: FieldOf<'_> = ("100", '1', &[('a', name)]);
    for (tag, indicator, subfields) in [heading].iter().chain(fields) {
        write!(
            xml,
            "<datafield tag=\"{tag}\" ind1=\"{indicator}\" ind2=\" \">"
        )
        .unwrap();
        for (code, value) in *subfields {
            write!(xml, "<subfield code=\"{code}\">{value}</subfield>").unwrap();
        }
        xml += "</datafield>";
    }
    xml += "</record>";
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
    fn new(rows: &[KohaAuthorityRow]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let library = Self { _dir: dir, store };
        let plan = koha_authorities(rows, Some("XX-Lib"));
        assert_eq!(plan.units.len(), rows.len());
        library.submit(WriteCommand::MigrateKohaAuthorities(Box::new(
            KohaAuthorityBatch::Records {
                origin: "koha-dump".to_owned(),
                units: plan.units,
            },
        )));
        library
    }

    fn submit(&self, command: WriteCommand) -> WriteOutput {
        self.store.submit(command).unwrap().wait().unwrap()
    }

    fn id(&self, table: &str, heading: &str) -> i64 {
        self.store
            .readers()
            .read(|c| {
                c.query_row(
                    &format!("SELECT id FROM {table} WHERE heading = ?1 ORDER BY id"),
                    [heading],
                    |row| row.get(0),
                )
            })
            .unwrap()
    }

    /// A book by `authors`: those whose id is given, by their record.
    fn book(&self, authors: &[(&str, Option<AgentId>)]) -> InstanceId {
        let contribution = |(heading, authority): &(&str, Option<AgentId>)| NewContribution {
            kind: AgentKind::Person,
            heading: (*heading).to_owned(),
            role: Some("aut".to_owned()),
            role_term: None,
            primary: false,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: *authority,
        };
        let record = NewRecord {
            work_title: "O farol".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: authors.iter().map(contribution).collect(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "O farol".to_owned(),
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
}

fn fact(kind: FactKind, text: &str) -> Fact {
    Fact {
        kind,
        text: text.to_owned(),
        since: None,
        until: None,
        address: None,
    }
}

#[test]
fn who_wrote_the_book_is_known_by_what_their_record_says() {
    let library = Library::new(&[
        person(
            1,
            "Lagoa, Iara",
            "aaa",
            &[
                (
                    "024",
                    '7',
                    &[
                        ('a', "https://orcid.org/0000-0002-1825-0097"),
                        ('2', "uri"),
                        ('1', "https://orcid.org/0000-0002-1825-0097"),
                    ],
                ),
                (
                    "374",
                    ' ',
                    &[('a', "Escritora"), ('s', "1990"), ('t', "2005")],
                ),
                (
                    "370",
                    ' ',
                    &[('a', "Lagoa Clara"), ('b', "Porto Novo"), ('e', "Serra")],
                ),
            ],
        ),
        person(2, "Serrana, Alba", "aaa", &[]),
    ]);
    let agent = |heading| Some(AgentId(library.id("agents", heading)));
    let book = library.book(&[
        ("Serrana, Alba", agent("Serrana, Alba")),
        ("Lagoa, Iara", agent("Lagoa, Iara")),
        ("Prado, Tomé", None),
    ]);
    let known = library.store.author_facts(book).unwrap();
    assert_eq!(known.len(), 1, "{known:?}");
    assert_eq!(known[0].heading, "Lagoa, Iara");
    let orcid = "https://orcid.org/0000-0002-1825-0097";
    assert_eq!(
        known[0].facts,
        [
            Fact {
                address: Some(orcid.to_owned()),
                ..fact(FactKind::Identifiers, orcid)
            },
            Fact {
                since: Some("1990".to_owned()),
                until: Some("2005".to_owned()),
                ..fact(FactKind::Occupation, "Escritora")
            },
            fact(FactKind::BirthPlace, "Lagoa Clara"),
            fact(FactKind::DeathPlace, "Porto Novo"),
        ]
    );
    assert!(
        library
            .store
            .author_facts(InstanceId(99))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_uses_of_a_heading_are_known_and_keep_the_linking_to_the_right_records() {
    let library = Library::new(&[
        person(1, "Lagoa, Iara", "baa", &[]),
        person(2, "Serrana, Alba", "aba", &[]),
    ]);
    let agent = |heading| LinkedAuthority::Agent(AgentId(library.id("agents", heading)));
    let subject = LinkedAuthority::Subject(SubjectId(library.id("subjects", "Lagoa, Iara")));
    let uses = library
        .store
        .heading_uses(&[agent("Lagoa, Iara"), agent("Serrana, Alba"), subject])
        .unwrap();
    let only_subject = HeadingUse {
        name: false,
        subject: true,
        series: true,
    };
    let only_name = HeadingUse {
        name: true,
        subject: false,
        series: true,
    };
    assert_eq!(
        uses,
        [
            (agent("Lagoa, Iara"), only_subject),
            (agent("Serrana, Alba"), only_name),
            (subject, only_subject),
        ]
    );

    let records = || {
        let input = library.store.link_input().unwrap();
        let named = input.records.into_iter();
        let mut named: Vec<(bool, String)> = named
            .map(|record| {
                let agent = matches!(record.authority, LinkedAuthority::Agent(_));
                (agent, record.heading)
            })
            .collect();
        named.sort();
        named
    };
    assert_eq!(records().len(), 4);
    let choice = ChoiceKey::ConsiderHeadingUse;
    library.submit(WriteCommand::CirculationSettings(
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(true),
            row_version: library.store.rows().unwrap().version(choice),
            reason: None,
        },
    ));
    assert_eq!(
        records(),
        [
            (false, "Lagoa, Iara".to_owned()),
            (true, "Serrana, Alba".to_owned())
        ]
    );
}
