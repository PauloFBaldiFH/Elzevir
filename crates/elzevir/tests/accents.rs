// SPDX-License-Identifier: GPL-3.0-or-later
//! One name is one name, whether its accents came in one character with their letters or
//! apart (docs/specs/marc/character-conversion.md, item 16; search.md, item 2b).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use elzevir_app::drafts::{DraftSummary, FoundRecord};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_sources::{RecordCharset, to_utf8};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, start};

const AUTHOR: &str = "Antônio Gonçalves Araújo";
/// The same in MARC-8, which writes each accent before its letter.
const AUTHOR_MARC8: &[u8] = b"Ant\xe3onio Gon\xf0calves Ara\xe2ujo";
/// The same in UTF-8, each accent after its letter.
const AUTHOR_APART: &str = "Anto\u{302}nio Gonc\u{327}alves Arau\u{301}jo";

fn record(charset: u8, number: &str, author: &[u8], title: &[u8]) -> Record {
    let field = |tag, value: &[u8]| Field::Data {
        tag: Tag::new(tag),
        indicators: *b"1 ",
        subfields: vec![Subfield {
            code: b'a',
            value: value.to_vec(),
        }],
    };
    let mut leader = *b"00000nam a2200000 a 4500";
    leader[9] = charset;
    Record {
        leader,
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"001"),
                value: number.as_bytes().to_vec(),
            },
            field(*b"100", author),
            field(*b"245", title),
        ],
    }
}

fn import(data: &Path, name: &str, content: &[u8]) {
    let file = data.join(name);
    std::fs::write(&file, content).unwrap();
    let done = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "--create-codes", "--data-dir"])
        .arg(data)
        .arg(file)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{name}: {said}");
}

#[test]
fn a_record_is_found_however_its_accents_came() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    std::fs::write(data.join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let open = || {
        ElzevirStore::open(
            &data.join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap()
    };
    open().shutdown().unwrap();
    let mut marc8 = Vec::new();
    record(b' ', "A1", AUTHOR_MARC8, b"Educa\xf0c\xe4ao no sert\xe4ao")
        .write_iso2709(&mut marc8)
        .unwrap();
    import(data, "marc8.mrc", &marc8);
    let mut utf8 = Vec::new();
    record(
        b'a',
        "A2",
        AUTHOR.as_bytes(),
        "Educação na cidade".as_bytes(),
    )
    .write_iso2709(&mut utf8)
    .unwrap();
    import(data, "utf8.mrc", &utf8);
    let mut apart = Vec::new();
    let title = "Educac\u{327}a\u{303}o na aldeia";
    record(b'a', "A3", AUTHOR_APART.as_bytes(), title.as_bytes())
        .write_iso2709(&mut apart)
        .unwrap();
    import(data, "apart.mrc", &apart);

    // One name, one agent, and the titles as they are read on the screen.
    let store = open();
    let texts = |sql: &str| -> Vec<String> {
        store
            .readers()
            .read(|connection| {
                connection
                    .prepare(sql)?
                    .query_map([], |row| row.get(0))?
                    .collect::<Result<_, _>>()
            })
            .map_err(|e: rusqlite::Error| e.to_string())
            .unwrap()
    };
    assert_eq!(texts("SELECT heading FROM agents"), [AUTHOR]);
    let titles = texts("SELECT title FROM instances ORDER BY id");
    let expected = [
        "Educação no sertão",
        "Educação na cidade",
        "Educação na aldeia",
    ];
    assert_eq!(titles, expected);
    store.shutdown().unwrap();

    let (_server, address) = start(data);
    let deadline = Instant::now() + Duration::from_mins(1);
    for typed in [
        "educa%C3%A7%C3%A3o",
        "educacao",
        // Typed with the accents apart, as some keyboards of a Mac do.
        "educac%CC%A7a%CC%83o",
        "ant%C3%B4nio+gon%C3%A7alves",
        "antonio+goncalves",
    ] {
        loop {
            let page = request(address, "GET", &format!("/search?q={typed}"), "", "");
            let missing: Vec<_> = expected.iter().filter(|t| !page.contains(**t)).collect();
            if missing.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "{typed}: {missing:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[test]
fn a_record_copied_from_another_library_brings_the_name_as_it_is_kept() {
    let mut copied = record(b' ', "A1", AUTHOR_MARC8, b"Contos do sert\xe4ao");
    assert!(to_utf8(&mut copied, RecordCharset::Auto));
    let summary = DraftSummary::of(&FoundRecord::Marc(copied)).unwrap();
    assert_eq!(summary.author.as_deref(), Some(AUTHOR));
}
