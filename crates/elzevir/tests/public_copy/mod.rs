// SPDX-License-Identifier: GPL-3.0-or-later
//! One record with something of the staff's in each of its parts, through every public way
//! out of the running server (docs/specs/catalog/opac-visibility.md, item 11b): the staff's
//! is in none, and what describes the resource is still there.

use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
use elzevir_marc::{Field, Limits, Record, Subfield, Tag};

use super::*;

const TITLE: &str = "Tratado das mares ficticias";

/// What only the staff reads, by the field or the note that has it.
const KEPT: [&str; 17] = [
    "Preco do exemplar 54,32",
    "Fornecedora Imaginaria",
    "Doadora Imaginaria",
    "Travessa Imaginaria",
    "Herdeira Imaginaria",
    "Antiga Dona Imaginaria",
    "Encadernadora Imaginaria",
    "Parecer Imaginario",
    "Recado imaginario",
    "Recado em outra escrita",
    "Homenageada Imaginaria",
    "Chave imaginaria",
    "Coluna imaginaria",
    "Sistema imaginario",
    "Enigmatica nota da obra",
    "Sigilosa nota da edicao",
    "Reservada nota do exemplar",
];
/// What describes the resource, which every reader may have.
const SENT: [&str; 10] = [
    TITLE,
    "Autora Ficticia",
    "9788570414564",
    "869.3 T776",
    "Nota geral para todos",
    "Nota local para todos",
    "Nota em outra escrita para todos",
    "Acao que todos podem ler",
    "Oceanografia ficticia",
    "https://obra.example/tratado",
];

fn field(tag: &str, indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag.as_bytes().try_into().unwrap()),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// The record as another system left it.
fn received() -> Record {
    Record {
        leader: *b"00000nam a2200000 i 4500",
        fields: vec![
            field(
                "020",
                *b"  ",
                &[(b'a', "9788570414564"), (b'c', "Preco do exemplar 54,32")],
            ),
            field("037", *b"  ", &[(b'b', "Fornecedora Imaginaria")]),
            field("090", *b"  ", &[(b'a', "869.3 T776")]),
            field("100", *b"1 ", &[(b'a', "Autora Ficticia")]),
            field("245", *b"10", &[(b'a', TITLE)]),
            field(
                "500",
                *b"  ",
                &[(b'6', "880-01"), (b'a', "Nota geral para todos")],
            ),
            field(
                "541",
                *b"1 ",
                &[(b'a', "Doadora Imaginaria"), (b'b', "Travessa Imaginaria")],
            ),
            field("542", *b"  ", &[(b'd', "Herdeira Imaginaria")]),
            field("561", *b"1 ", &[(b'a', "Antiga Dona Imaginaria")]),
            field("583", *b"  ", &[(b'k', "Encadernadora Imaginaria")]),
            field(
                "583",
                *b"1 ",
                &[
                    (b'a', "Acao que todos podem ler"),
                    (b'x', "Parecer Imaginario"),
                ],
            ),
            field("590", *b"  ", &[(b'a', "Nota local para todos")]),
            field(
                "590",
                *b"  ",
                &[(b'6', "880-02"), (b'a', "Recado imaginario")],
            ),
            field("650", *b" 4", &[(b'a', "Oceanografia ficticia")]),
            field("790", *b"1 ", &[(b'a', "Homenageada Imaginaria")]),
            field(
                "856",
                *b"40",
                &[
                    (b'u', "https://obra.example/tratado"),
                    (b'x', "Chave imaginaria"),
                ],
            ),
            field(
                "880",
                *b"  ",
                &[
                    (b'6', "500-01/$1"),
                    (b'a', "Nota em outra escrita para todos"),
                ],
            ),
            field(
                "880",
                *b"  ",
                &[(b'6', "590-02/$1"), (b'a', "Recado em outra escrita")],
            ),
            field("887", *b"  ", &[(b'a', "Coluna imaginaria")]),
            field("949", *b"  ", &[(b'a', "Sistema imaginario")]),
        ],
    }
}

fn internal(text: &str) -> Statement {
    Statement {
        property: "note".to_owned(),
        value: Value::Resource(Resource {
            class: "Note".to_owned(),
            label: Some(text.to_owned()),
            statements: vec![Statement {
                property: "noteType".to_owned(),
                value: Value::Literal {
                    text: "internal".to_owned(),
                    language: None,
                },
            }],
        }),
    }
}

/// Adds the record, with a copy, to the library, and a published list that has it.
fn add(store: &ElzevirStore) -> InstanceId {
    let received = received();
    let mut bytes = Vec::new();
    received.write_iso2709(&mut bytes).unwrap();
    let mut record = marc_to_bibframe(&received, Some(bytes)).unwrap();
    for note in &mut record.instance.notes {
        if note.text == "Nota local para todos" {
            note.visibility = Some(NoteVisibility::Public);
        }
    }
    let work = internal("Enigmatica nota da obra");
    record.work_description.statements.push(work);
    let edition = internal("Sigilosa nota da edicao");
    record.instance.description.statements.push(edition);
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) else {
        panic!("no record");
    };
    let mut item = ItemData::new("Central", "Livros");
    item.barcode = Some("MARES-1".to_owned());
    item.notes.staff = Some("Reservada nota do exemplar".to_owned());
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item,
        }))),
    );
    let at = Timestamp::from_second(1_800_000_000).unwrap();
    let list = |change| {
        submit(
            store,
            WriteCommand::LibraryLists(LibraryListCommand { change, at }),
        )
    };
    let WriteOutput::LibraryLists(LibraryListOutput::Saved(id)) = list(LibraryListChange::Create {
        name: ListName::parse("Mares").unwrap(),
        sort: ListSort::Title,
        instances: vec![instance],
    }) else {
        panic!("no list");
    };
    list(LibraryListChange::Publish {
        list: id,
        published: true,
    });
    instance
}

/// Every public address that can name the record, asked in every form.
fn asked(id: InstanceId) -> BTreeSet<String> {
    let id = id.0;
    let mut asked: BTreeSet<String> = public_requests()
        .into_iter()
        .flat_map(|path| {
            let named = path
                .replace("/2", &format!("/{id}"))
                .replace(":2", &format!(":{id}"));
            [path, named]
        })
        .collect();
    asked.extend(["ttl", "rdf", "jsonld"].map(|form| format!("/record/{id}.{form}")));
    for format in ["oai_dc", "marc21", "marcxml", "bibframe"] {
        asked.insert(format!("/oai?verb=ListRecords&metadataPrefix={format}"));
    }
    for schema in ["marcxml", "dc"] {
        asked.insert(format!(
            "/sru?version=1.1&operation=searchRetrieve&query=tratado&recordSchema={schema}"
        ));
    }
    for words in ["tratado", "enigmatica", "sigilosa", "imaginaria"] {
        asked.insert(format!("/search?q={words}"));
        asked.insert(format!("/api/v1/search?q={words}"));
    }
    asked
}

#[test]
fn every_public_copy_has_what_describes_the_resource_and_nothing_of_the_staffs() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    let instance = add(&store);
    // What the staff takes out has everything: the walk below looks for what is there.
    let limits = Limits::default();
    let whole = [
        export_record(&store, instance, RecordFormat::MarcXml, &limits)
            .unwrap()
            .map(|bytes| String::from_utf8(bytes).unwrap()),
        export_rdf(
            &store,
            instance,
            RdfFormat::Turtle,
            &IriBase::new("https://biblioteca.example/bibframe"),
        )
        .unwrap(),
    ]
    .map(Option::unwrap)
    .concat();
    for text in KEPT.iter().chain(&SENT) {
        assert!(whole.contains(text), "{text}: {whole}");
    }
    store.shutdown().unwrap();
    choose_to_send_the_items(data.path());

    let asked = asked(instance);
    let (_server, address) = start(data.path());
    indexed(address, "MARES-1");
    assert_eq!(said(address, "", &asked, &KEPT), BTreeMap::new());

    let answer = |path: &str| {
        let answer = request(address, "GET", path, "", "");
        assert!(answer.starts_with("HTTP/1.0 200 "), "{path}: {answer}");
        answer
    };
    let id = instance.0;
    for path in [
        "/oai?verb=ListRecords&metadataPrefix=marcxml",
        "/oai?verb=ListRecords&metadataPrefix=marc21",
        "/sru?version=1.1&operation=searchRetrieve&query=tratado&recordSchema=marcxml",
    ] {
        let answer = answer(path);
        for text in SENT {
            assert!(answer.contains(text), "{path}, {text}: {answer}");
        }
    }
    for path in [
        format!("/record/{id}"),
        format!("/record/{id}.ttl"),
        format!("/record/{id}.rdf"),
        format!("/record/{id}/export?format=mods"),
        "/oai?verb=ListRecords&metadataPrefix=bibframe".to_owned(),
    ] {
        let answer = answer(&path);
        for text in [TITLE, "Nota geral para todos", "Nota local para todos"] {
            // MODS has no place for a local note, as in Koha.
            let sent = !path.ends_with("mods") || text != "Nota local para todos";
            assert_eq!(answer.contains(text), sent, "{path}, {text}: {answer}");
        }
    }
    // The public's search does not tell that such a note exists either.
    assert_eq!(found(address, "tratado"), 1);
    for word in ["enigmatica", "sigilosa", "reservada", "recado"] {
        assert_eq!(found(address, word), 0, "{word}");
    }
}

/// The library sends its Items to who harvests (docs/specs/opac/oai-pmh.md, item 15a).
fn choose_to_send_the_items(data: &Path) {
    use elzevir_app::catalog_settings::{
        CatalogChoice, CatalogSettingsCommand, CatalogSettingsStore as _,
    };
    let store = open(data);
    let row_version = store.catalog_settings().unwrap().row_version;
    submit(
        &store,
        WriteCommand::CatalogSettings(CatalogSettingsCommand::Choose {
            choice: CatalogChoice::HarvestItems(true),
            row_version,
        }),
    );
    store.shutdown().unwrap();
}
