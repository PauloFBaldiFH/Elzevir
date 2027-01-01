// SPDX-License-Identifier: GPL-3.0-or-later
//! A shelf of fictional records and what each search brings first
//! (docs/specs/catalog/search.md, §5): a change that makes one search better and another
//! worse shows here.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogReader;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, start};

/// Key, title, subtitle, author, year, language, place, publisher, subjects, note, summary.
const SHELF: &str = include_str!("data/search-shelf.tsv");
/// A search and the keys of the records it brings first, in order.
const SEARCHES: &str = include_str!("data/search-shelf-searches.tsv");
/// Equal books after the shelf: a search finds them all with one relevance.
const EQUAL: usize = 240;

fn field(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(code, text)| Subfield {
                code: *code,
                value: text.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn record(number: &str, year: &str, language: &str, fields: Vec<Field>) -> Record {
    let fixed = format!("261231s{year}    bl            000 0 {language} d");
    let control = |tag, value: &str| Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    };
    let mut all = vec![control(*b"001", number), control(*b"008", &fixed)];
    all.extend(fields);
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: all,
    }
}

/// The records of [`SHELF`] with their keys, then the equal ones.
fn shelf() -> (Vec<String>, Vec<Record>) {
    let (mut keys, mut records) = (Vec::new(), Vec::new());
    for line in SHELF.lines().skip(1) {
        let values: Vec<&str> = line.split('\t').collect();
        let [
            key,
            title,
            subtitle,
            author,
            year,
            language,
            place,
            publisher,
            subjects,
            note,
            summary,
        ]: [&str; 11] = values.try_into().unwrap();
        let mut fields = vec![
            field(*b"100", *b"1 ", &[(b'a', author)]),
            field(*b"245", *b"10", &[(b'a', title), (b'b', subtitle)]),
            field(
                *b"260",
                *b"  ",
                &[(b'a', place), (b'b', publisher), (b'c', year)],
            ),
        ];
        if !note.is_empty() {
            fields.push(field(*b"500", *b"  ", &[(b'a', note)]));
        }
        if !summary.is_empty() {
            fields.push(field(*b"520", *b"  ", &[(b'a', summary)]));
        }
        for subject in subjects.split('|').filter(|subject| !subject.is_empty()) {
            let (main, rest) = subject.split_once(" -- ").unwrap_or((subject, ""));
            fields.push(field(*b"650", *b" 4", &[(b'a', main), (b'x', rest)]));
        }
        records.push(record(key, year, language, fields));
        keys.push(key.to_owned());
    }
    for number in 1..=EQUAL {
        let key = format!("equal{number}");
        let fields = vec![
            field(*b"100", *b"1 ", &[(b'a', "Souza, Tiê")]),
            field(*b"245", *b"10", &[(b'a', "Caderno de exercícios")]),
            field(*b"650", *b" 4", &[(b'a', "Exercícios")]),
        ];
        records.push(record(&key, "2018", "por", fields));
        keys.push(key);
    }
    (keys, records)
}

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// A library with `records`, each Instance numbered by its place.
fn library(data: &Path, records: &[Record]) {
    std::fs::write(data.join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    open(data).shutdown().unwrap();
    let mut content = Vec::new();
    for record in records {
        record.write_iso2709(&mut content).unwrap();
    }
    let file = data.join("shelf.mrc");
    std::fs::write(&file, &content).unwrap();
    let done = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "--create-codes", "--data-dir"])
        .arg(data)
        .arg(file)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
}

fn index_of(store: &ElzevirStore) -> TantivyIndex {
    let mut index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    index.complete_words(true);
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(8192).unwrap(),
    };
    index_pending(store, store, &index, &options).unwrap();
    index
}

#[test]
fn each_search_brings_its_record_first() {
    let dir = tempfile::tempdir().unwrap();
    let (keys, records) = shelf();
    library(dir.path(), &records);
    let store = open(dir.path());
    let index = index_of(&store);
    // The importer numbers the records in the order of the file.
    let key_of: BTreeMap<i64, &String> = (1..).zip(&keys).collect();
    let first = store
        .instance(elzevir_domain::catalog::InstanceId(4))
        .unwrap();
    assert_eq!(first.unwrap().title, "Dom Casmurro");
    let mut wrong = Vec::new();
    for line in SEARCHES.lines().filter(|line| !line.starts_with('#')) {
        let (typed, wanted) = line.split_once('\t').unwrap();
        let wanted: Vec<&str> = wanted.split(' ').filter(|key| !key.is_empty()).collect();
        let found = index
            .search(
                &SearchQuery::words(typed),
                SearchScope::Public,
                0,
                wanted.len().max(1),
            )
            .unwrap();
        let brought: Vec<&str> = (found.hits.iter())
            .map(|hit| key_of[&hit.instance.0].as_str())
            .collect();
        if brought != wanted {
            wrong.push(format!("{typed}\t{} ({})", brought.join(" "), found.total));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    store.shutdown().unwrap();
}

#[test]
fn a_translation_is_found_by_its_original_title() {
    let originals = [
        (
            *b"130",
            *b"0 ",
            b'a',
            "Beowulf saga original",
            "Beovulfo traduzido",
        ),
        (
            *b"240",
            *b"10",
            b'a',
            "The old man and the sea",
            "O velho e o mar",
        ),
        (
            *b"740",
            *b"02",
            b'a',
            "Mil e uma noites árabes",
            "Contos do oriente",
        ),
        (*b"765", *b"0 ", b't', "Winter in Sokcho", "Inverno coreano"),
        (*b"775", *b"0 ", b't', "Der Zauberberg", "A montanha"),
    ];
    let records: Vec<Record> = (1..)
        .zip(originals)
        .map(|(number, (tag, indicators, code, original, title))| {
            let mut fields = vec![
                field(*b"245", *b"10", &[(b'a', title)]),
                field(tag, indicators, &[(code, original)]),
            ];
            fields.sort_by_key(|field| *field.tag().as_bytes());
            record(&format!("T{number}"), "2020", "por", fields)
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    library(dir.path(), &records);
    let store = open(dir.path());
    let index = index_of(&store);
    for (number, (tag, _, _, original, title)) in (1..).zip(originals) {
        for scope in [SearchScope::Public, SearchScope::Staff] {
            let found = index
                .search(&SearchQuery::words(original), scope, 0, 10)
                .unwrap();
            let numbers: Vec<i64> = found.hits.iter().map(|hit| hit.instance.0).collect();
            assert_eq!(numbers, [number], "{tag:?} {original}");
            assert_eq!(found.hits[0].title, title);
        }
    }
    store.shutdown().unwrap();
}

#[test]
fn a_search_with_a_word_too_many_says_what_it_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let (_, records) = shelf();
    library(dir.path(), &records);
    let (_server, address) = start(dir.path());
    let page = |typed: &str| request(address, "GET", &format!("/search?{typed}"), "", "");
    let deadline = Instant::now() + Duration::from_mins(1);
    while !page("q=iracema").contains("/record/") {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(100));
    }
    for (typed, title, left_out) in [
        ("capit%C3%A3es+de+areia", "Capitães da areia", "de"),
        ("hist%C3%B3ria+da+brasil", "História do Brasil", "da"),
        (
            "mem%C3%B3rias+p%C3%B3stumas+do+br%C3%A1s+cubas",
            "Memórias póstumas de Brás Cubas",
            "do",
        ),
        ("o+iracema", "Iracema", "o"),
        ("livro+iracema", "Iracema", "livro"),
        ("iracema+2001", "Iracema", "2001"),
    ] {
        let html = page(&format!("q={typed}"));
        let said = html.split("fewer-words").nth(1).unwrap_or_default();
        let line = said.split("</p>").next().unwrap();
        assert!(line.ends_with(&format!(": {left_out}.")), "{typed}: {line}");
        let results = said.split("class=\"results").nth(1).unwrap();
        let first = results.split("</li>").next().unwrap();
        assert!(first.contains(title), "{typed}: {first}");
        // The links of the page keep the words that found something.
        assert!(!html.contains(&format!("?q={typed}&amp;page")), "{typed}");
    }
    // All the words found something, or none of the tries did: nothing is said.
    for typed in ["q=capit%C3%A3es+da+areia", "q=xyzzy+de+areia"] {
        assert!(!page(typed).contains("fewer-words"), "{typed}");
    }
    // The public reads works where the staff reads families.
    let panel = page("q=romance&advanced=1");
    assert!(panel.contains("The numbers count works"), "{panel}");
    assert!(panel.contains("role=\"status\">18 works</span>"), "{panel}");
    assert!(panel.contains(">Show 18 works</span>"), "{panel}");
}
